use super::*;
use std::path::PathBuf;
use tauri::{Emitter, Manager};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::windows::named_pipe::{ClientOptions, ServerOptions},
};
use windows_sys::Win32::{
    System::Com::CoTaskMemFree,
    System::Registry::*,
    UI::Shell::{FOLDERID_Downloads, KF_FLAG_DONT_VERIFY, SHGetKnownFolderPath},
};
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}
struct Key(HKEY);
impl Drop for Key {
    fn drop(&mut self) {
        unsafe {
            RegCloseKey(self.0);
        }
    }
}
fn key(path: &str, create: bool) -> Result<Key, String> {
    let mut handle = std::ptr::null_mut();
    let status = unsafe {
        if create {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                wide(path).as_ptr(),
                0,
                std::ptr::null(),
                0,
                KEY_READ | KEY_WRITE,
                std::ptr::null(),
                &mut handle,
                std::ptr::null_mut(),
            )
        } else {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                wide(path).as_ptr(),
                0,
                KEY_READ,
                &mut handle,
            )
        }
    };
    if status != 0 {
        return Err(format!("registry: {status}"));
    }
    Ok(Key(handle))
}
fn set(key: &Key, name: &str, value: &str) -> Result<(), String> {
    let value = wide(value);
    let status = unsafe {
        RegSetValueExW(
            key.0,
            wide(name).as_ptr(),
            0,
            REG_SZ,
            value.as_ptr().cast(),
            (value.len() * 2) as u32,
        )
    };
    if status == 0 {
        Ok(())
    } else {
        Err(format!("registry: {status}"))
    }
}
fn registration(enabled: bool) -> Result<(), String> {
    let base = r"Software\Classes\goodtype";
    let command_path = format!(r"{base}\shell\open\command");
    if let Ok(existing) = key(&command_path, false) {
        let mut bytes = 0;
        let mut kind = 0;
        let status = unsafe {
            RegQueryValueExW(
                existing.0,
                std::ptr::null(),
                std::ptr::null(),
                &mut kind,
                std::ptr::null_mut(),
                &mut bytes,
            )
        };
        if status != 0 || kind != REG_SZ || bytes > 32768 {
            return if enabled {
                Err("handoff.foreign".into())
            } else {
                Ok(())
            };
        }
        let mut buffer = vec![0u16; (bytes as usize).div_ceil(2)];
        let status = unsafe {
            RegQueryValueExW(
                existing.0,
                std::ptr::null(),
                std::ptr::null(),
                &mut kind,
                buffer.as_mut_ptr().cast(),
                &mut bytes,
            )
        };
        let text = String::from_utf16_lossy(&buffer)
            .trim_end_matches('\0')
            .to_owned();
        if status == 0
            && enabled
            && text
                == command(
                    &std::env::current_exe()
                        .map_err(|e| e.to_string())?
                        .to_string_lossy(),
                )
        {
            return Ok(());
        }
        if status != 0 || !is_ours(&text) {
            return if enabled {
                Err("handoff.foreign".into())
            } else {
                Ok(())
            };
        }
    } else if key(base, false).is_ok() {
        return if enabled {
            Err("handoff.foreign".into())
        } else {
            Ok(())
        };
    }
    if !enabled && key(base, false).is_err() {
        return Ok(());
    }
    if enabled {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        set(&key(base, true)?, "", "URL:Goodtype")?;
        set(&key(base, true)?, "URL Protocol", "")?;
        set(
            &key(&command_path, true)?,
            "",
            &command(&exe.to_string_lossy()),
        )
    } else {
        let status = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, wide(base).as_ptr()) };
        if status == 0 || status == 2 {
            Ok(())
        } else {
            Err(format!("registry: {status}"))
        }
    }
}
fn folder(subfolder: &str, override_folder: Option<String>) -> Result<PathBuf, String> {
    if let Some(folder) = override_folder {
        return Ok(PathBuf::from(folder));
    }
    unsafe {
        let mut path = std::ptr::null_mut();
        if SHGetKnownFolderPath(
            &FOLDERID_Downloads,
            KF_FLAG_DONT_VERIFY as u32,
            std::ptr::null_mut(),
            &mut path,
        ) < 0
        {
            return Err("handoff.missing".into());
        }
        let mut len = 0;
        while *path.add(len) != 0 {
            len += 1;
        }
        let folder = PathBuf::from(String::from_utf16_lossy(std::slice::from_raw_parts(
            path, len,
        )))
        .join(subfolder);
        CoTaskMemFree(path.cast());
        Ok(folder)
    }
}
fn pipe_name() -> String {
    use sha2::{Digest, Sha256};
    let user = std::env::var("USERPROFILE").unwrap_or_default();
    format!(
        r"\\.\pipe\goodtype-handoff-{:x}",
        Sha256::digest(user.as_bytes())
    )
}
pub fn forward(link: Option<&str>) -> bool {
    let Some(link) = link else {
        return false;
    };
    if link.len() > 4096 {
        return false;
    }
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        tokio::time::timeout(Duration::from_millis(500), async {
            loop {
                if let Ok(mut client) = ClientOptions::new().open(pipe_name()) {
                    client.write_u32_le(link.len() as u32).await.ok()?;
                    client.write_all(link.as_bytes()).await.ok()?;
                    return (client.read_u8().await.ok()? == 1).then_some(());
                }
                tokio::time::sleep(Duration::from_millis(30)).await;
            }
        })
        .await
        .ok()
        .flatten()
        .is_some()
    })
}
static SERVER: std::sync::Mutex<Option<tauri::async_runtime::JoinHandle<()>>> =
    std::sync::Mutex::new(None);
pub fn apply(app: &tauri::AppHandle, enabled: bool) -> Result<(), String> {
    let mut task = SERVER.lock().unwrap_or_else(|e| e.into_inner());
    if !enabled {
        if let Some(task) = task.take() {
            task.abort();
        }
        let state = app.state::<Intake>();
        let mut proposals = state.0.lock().unwrap_or_else(|e| e.into_inner());
        let mut displays = state.1.lock().unwrap_or_else(|e| e.into_inner());
        proposals.clear();
        displays.clear();
    }
    let registration = registration(enabled);
    *app.state::<Intake>()
        .3
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = registration.as_ref().err().cloned();
    if let Err(error) = registration {
        report(app, &error);
        return Ok(());
    }
    if !enabled {
        return Ok(());
    }
    if task.is_some() {
        return Ok(());
    }
    let app = app.clone();
    *task = Some(tauri::async_runtime::spawn(async move {
        loop {
            let server = {
                let security = match crate::helper::security::UserSecurity::new() {
                    Ok(s) => s,
                    Err(_) => return,
                };
                let mut attributes = security.attributes();
                unsafe {
                    ServerOptions::new()
                        .reject_remote_clients(true)
                        .create_with_security_attributes_raw(
                            pipe_name(),
                            (&mut attributes
                                as *mut windows_sys::Win32::Security::SECURITY_ATTRIBUTES)
                                .cast(),
                        )
                }
            };
            let Ok(mut server) = server else {
                return;
            };
            if server.connect().await.is_err() {
                continue;
            }
            let received = tokio::time::timeout(Duration::from_secs(2), async {
                let len = server.read_u32_le().await.ok()? as usize;
                if len > 4096 {
                    return None;
                }
                let mut bytes = vec![0; len];
                server.read_exact(&mut bytes).await.ok()?;
                let link = String::from_utf8(bytes).ok()?;
                receive(app.clone(), link);
                server.write_u8(1).await.ok()?;
                Some(())
            })
            .await;
            let _ = received;
        }
    }));
    Ok(())
}
static WAITERS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(4);
pub fn receive(app: tauri::AppHandle, raw: String) {
    receive_with_start(app, raw, Intake::take_start_folder);
}
pub(super) fn receive_with_start(
    app: tauri::AppHandle,
    raw: String,
    start: impl FnOnce(&Intake) -> Option<StartFolder> + Send + 'static,
) {
    tauri::async_runtime::spawn(async move {
        let Ok(_permit) = WAITERS.try_acquire() else {
            report(&app, "handoff.busy");
            return;
        };
        // A timed-out blocking read may still be in flight. Keep its slot until the
        // worker actually returns, so repeated slow links cannot accumulate threads.
        let permit = std::sync::Arc::new(_permit);
        #[cfg(debug_assertions)]
        eprintln!("handoff link received: {raw}");
        let requested_route = match route(&raw) {
            Ok(route) => route.to_owned(),
            Err(error) => {
                report(&app, &error);
                return;
            }
        };
        let deadline = tokio::time::Instant::now() + Duration::from_secs(60);
        let config_app = app.clone();
        let worker_permit = permit.clone();
        let resolved = tokio::time::timeout_at(deadline, async move {
            tauri::async_runtime::spawn_blocking(move || {
                let _permit = worker_permit;
                let source = crate::addons::handoffs::owners(&config_app)?
                    .into_iter()
                    .find(|s| s.declaration.route == requested_route)
                    .ok_or("handoff.noOwner")?;
                let state = crate::addons::handoffs::state(&config_app, &source.addon_id)?;
                let folder = folder(&source.declaration.folder, state.folder)?;
                Ok::<_, String>((source, folder))
            })
            .await
            .map_err(|_| "handoff.invalid".to_owned())?
        })
        .await;
        let (source, folder) = match resolved {
            Ok(Ok(value)) => value,
            error => {
                report(
                    &app,
                    &match error {
                        Ok(Err(error)) => error,
                        _ => "handoff.timeout".into(),
                    },
                );
                return;
            }
        };
        let link = match parse(&raw, &source.declaration) {
            Ok(link) => link,
            Err(error) => {
                report(&app, &error);
                return;
            }
        };
        let mut random = [0u8; 16];
        if getrandom::fill(&mut random).is_err() {
            return;
        }
        let id: String = random.iter().map(|b| format!("{b:02x}")).collect();
        let mut display = Display {
            raw: raw.clone(),
            id: id.clone(),
            source: source.clone(),
            link: link.clone(),
            status: "waiting".into(),
            folder: folder.to_string_lossy().into(),
            error: None,
            start_folder: start(&app.state::<Intake>()),
        };
        publish(&app, &display);
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.show();
            let _ = window.set_focus();
        }
        let mut found = false;
        let result = tokio::time::timeout_at(deadline, async {
            let mut previous = None;
            loop {
                let state = app.state::<Intake>();
                state.sweep();
                if !state
                    .1
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .contains_key(&id)
                {
                    return Err("handoff.expired".to_owned());
                }
                let folder = folder.clone();
                let filename = link.file.clone();
                let worker_permit = permit.clone();
                let observation = tauri::async_runtime::spawn_blocking(move || {
                    let _permit = worker_permit;
                    inspect(&folder, &filename, previous)
                })
                .await
                .map_err(|_| "handoff.pdf".to_owned())??;
                match observation {
                    Observation::Waiting(size) => {
                        found |= size.is_some();
                        previous = size;
                    }
                    Observation::Ready(bytes) => {
                        let mut proposals = state.0.lock().unwrap_or_else(|e| e.into_inner());
                        if !state
                            .1
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .contains_key(&id)
                        {
                            return Err("handoff.expired".into());
                        }
                        if proposals.len() >= 4 {
                            return Err("handoff.busy".to_owned());
                        }
                        proposals.insert(
                            id.clone(),
                            Proposal {
                                confirmation: None,
                                created: Instant::now(),
                                addon_id: source.addon_id.clone(),
                                bytes,
                                file: link.file.clone(),
                            },
                        );
                        return Ok(());
                    }
                }
                tokio::time::sleep(Duration::from_millis(550)).await;
            }
        })
        .await;
        match result {
            Ok(Ok(())) => display.status = "ready".into(),
            result => {
                display.status = "failed".into();
                display.error = Some(match result {
                    Ok(Err(error)) => error,
                    _ => format!(
                        "{}|{}",
                        if found {
                            "handoff.timeout"
                        } else {
                            "handoff.missing"
                        },
                        folder.display()
                    ),
                });
            }
        }
        if app
            .state::<Intake>()
            .1
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains_key(&id)
        {
            publish(&app, &display);
        }
    });
}

fn report(app: &tauri::AppHandle, error: &str) {
    *app.state::<Intake>()
        .2
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = Some(error.to_owned());
    let _ = app.emit("handoff-error", error);
}
fn publish(app: &tauri::AppHandle, display: &Display) {
    app.state::<Intake>().sweep();
    app.state::<Intake>()
        .1
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(display.id.clone(), (Instant::now(), display.clone()));
    app.state::<Intake>().sweep();
    let _ = app.emit("handoff-proposal", display);
}

enum Observation {
    Waiting(Option<u64>),
    Ready(Vec<u8>),
}
fn inspect(folder: &Path, filename: &str, previous: Option<u64>) -> Result<Observation, String> {
    use std::{fs::File, io::Read};
    if !valid_filename(filename) {
        return Err("handoff.invalid".into());
    }
    let base = match folder.canonicalize() {
        Ok(p) => p,
        Err(_) => return Ok(Observation::Waiting(None)),
    };
    // Open exactly once. All validation and reads below use this handle, not its pathname.
    let mut file = match File::open(folder.join(filename)) {
        Ok(f) => f,
        Err(_) => return Ok(Observation::Waiting(None)),
    };
    validate_handle(&file, &base)?;
    let size = file.metadata().map_err(|_| "handoff.pdf")?.len();
    let limit = goodtype_core::storage::MAX_PDF_BYTES;
    if size > limit as u64 {
        return Err("handoff.large".into());
    }
    if !finished(
        size,
        previous,
        folder.join(format!("{filename}.crdownload")).exists(),
        folder.join(format!("{filename}.part")).exists(),
    ) {
        return Ok(Observation::Waiting(Some(size)));
    }
    let mut bytes = Vec::new();
    (&mut file)
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "handoff.pdf")?;
    if bytes.len() > limit {
        return Err("handoff.large".into());
    }
    if !bytes.starts_with(b"%PDF-") {
        return Err("handoff.pdf".into());
    }
    Ok(Observation::Ready(bytes))
}
fn validate_handle(file: &std::fs::File, base: &Path) -> Result<(), String> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_NAME_NORMALIZED, GetFinalPathNameByHandleW, VOLUME_NAME_DOS,
    };
    let mut path = vec![0u16; 32768];
    let len = unsafe {
        GetFinalPathNameByHandleW(
            file.as_raw_handle().cast(),
            path.as_mut_ptr(),
            path.len() as u32,
            FILE_NAME_NORMALIZED | VOLUME_NAME_DOS,
        )
    } as usize;
    if len == 0 || len >= path.len() {
        return Err("handoff.invalid".into());
    }
    let actual = PathBuf::from(String::from_utf16_lossy(&path[..len]));
    if !actual.starts_with(base) {
        return Err("handoff.invalid".into());
    }
    Ok(())
}

pub(super) fn open_source(url: &str) -> Result<(), String> {
    let url = tauri::Url::parse(url).map_err(|_| "handoff.openSourceFailed")?;
    let url: Vec<u16> = url.as_str().encode_utf16().chain(Some(0)).collect();
    let verb: Vec<u16> = "open".encode_utf16().chain(Some(0)).collect();
    let result = unsafe {
        windows_sys::Win32::UI::Shell::ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            url.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            1,
        )
    };
    if result as isize > 32 {
        Ok(())
    } else {
        Err("handoff.openSourceFailed".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn junction_escape_is_rejected() {
        let folder = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let junction = folder.path().join("junction");
        let status = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&junction)
            .arg(outside.path())
            .status();
        if !status.is_ok_and(|s| s.success()) {
            eprintln!("junction creation unavailable; skipping");
            return;
        }
        std::fs::write(outside.path().join("0123456789abcdef.pdf"), b"%PDF-test").unwrap();
        let file = std::fs::File::open(junction.join("0123456789abcdef.pdf")).unwrap();
        assert!(validate_handle(&file, &folder.path().canonicalize().unwrap()).is_err());
        drop(file);
        // Filename validation also prevents an intermediate path component.
        assert!(inspect(folder.path(), "junction/0123456789abcdef.pdf", None).is_err());
        std::fs::remove_dir(junction).unwrap();
    }
}
