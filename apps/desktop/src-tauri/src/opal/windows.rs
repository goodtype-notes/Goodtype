use super::*;
use tauri::{Emitter, Manager};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::windows::named_pipe::{ClientOptions, ServerOptions},
};
use windows_sys::Win32::{
    System::Com::CoTaskMemFree,
    System::Registry::*,
    UI::Shell::{FOLDERID_Downloads, SHGetKnownFolderPath},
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
            return Err("opal.foreign".into());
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
        if status != 0 || !is_ours(&text) {
            return Err("opal.foreign".into());
        }
    } else if key(base, false).is_ok() {
        return Err("opal.foreign".into());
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
fn folder(settings: &crate::settings::AppSettings) -> Result<PathBuf, String> {
    if let Some(folder) = &settings.opal_folder {
        return Ok(PathBuf::from(folder));
    }
    unsafe {
        let mut path = std::ptr::null_mut();
        if SHGetKnownFolderPath(&FOLDERID_Downloads, 0, std::ptr::null_mut(), &mut path) < 0 {
            return Err("opal.missing".into());
        }
        let mut len = 0;
        while *path.add(len) != 0 {
            len += 1;
        }
        let folder = PathBuf::from(String::from_utf16_lossy(std::slice::from_raw_parts(
            path, len,
        )))
        .join("Goodtype");
        CoTaskMemFree(path.cast());
        Ok(folder)
    }
}
fn pipe_name() -> String {
    use sha2::{Digest, Sha256};
    let user = std::env::var("USERPROFILE").unwrap_or_default();
    format!(
        r"\\.\pipe\goodtype-opal-{:x}",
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
pub fn apply(
    app: &tauri::AppHandle,
    settings: &crate::settings::AppSettings,
) -> Result<(), String> {
    let mut task = SERVER.lock().unwrap_or_else(|e| e.into_inner());
    if !settings.opal_enabled {
        if let Some(task) = task.take() {
            task.abort();
        }
        app.state::<Intake>()
            .0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        app.state::<Intake>()
            .1
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
    }
    if let Err(error) = registration(settings.opal_enabled) {
        report(app, &error);
        return Err(error);
    }
    if !settings.opal_enabled {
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
    tauri::async_runtime::spawn(async move {
        let Ok(_permit) = WAITERS.try_acquire() else {
            report(&app, "opal.busy");
            return;
        };
        let Ok(settings) = crate::settings::load_app_settings(app.clone()) else {
            return;
        };
        if !settings.opal_enabled {
            return;
        }
        let link = match parse(&raw) {
            Ok(link) => link,
            Err(error) => {
                report(&app, &error);
                return;
            }
        };
        let folder = match folder(&settings) {
            Ok(f) => f,
            Err(e) => {
                report(&app, &e);
                return;
            }
        };
        let mut random = [0u8; 16];
        if getrandom::fill(&mut random).is_err() {
            return;
        }
        let id: String = random.iter().map(|b| format!("{b:02x}")).collect();
        let cleanup = app.clone();
        let cleanup_id = id.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(Duration::from_secs(360)).await;
            cleanup
                .state::<Intake>()
                .0
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&cleanup_id);
            cleanup
                .state::<Intake>()
                .1
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&cleanup_id);
        });
        let mut display = Display {
            id: id.clone(),
            link: link.clone(),
            status: "waiting".into(),
            folder: folder.to_string_lossy().into(),
        };
        publish(&app, &display);
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.show();
            let _ = window.set_focus();
        }
        let started = Instant::now();
        let mut previous = None;
        let mut found = false;
        loop {
            if !app
                .state::<Intake>()
                .1
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .contains_key(&id)
            {
                return;
            }
            if !crate::settings::load_app_settings(app.clone()).is_ok_and(|s| s.opal_enabled) {
                return;
            }
            let path = contained(&folder, &link.file);
            if let Ok(path) = path {
                found = true;
                let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
                if size > goodtype_core::storage::MAX_PDF_BYTES as u64 {
                    report(&app, "opal.large");
                    return;
                }
                if finished(
                    size,
                    previous,
                    folder.join(format!("{}.crdownload", link.file)).exists(),
                    folder.join(format!("{}.part", link.file)).exists(),
                ) {
                    let result =
                        crate::store::read_bounded(&path, goodtype_core::storage::MAX_PDF_BYTES);
                    match result {
                        Ok(bytes) if bytes.starts_with(b"%PDF-") => {
                            let state = app.state::<Intake>();
                            let mut proposals = state.0.lock().unwrap_or_else(|e| e.into_inner());
                            proposals.retain(|_, p| !expired(p.created, Instant::now()));
                            if proposals.len() >= 4 {
                                report(&app, "opal.busy");
                                return;
                            }
                            proposals.insert(
                                id,
                                Proposal {
                                    created: Instant::now(),
                                    bytes,
                                    link,
                                },
                            );
                            display.status = "ready".into();
                            publish(&app, &display);
                            return;
                        }
                        _ => {
                            report(&app, "opal.pdf");
                            return;
                        }
                    }
                }
                previous = Some(size);
            } else {
                previous = None;
            }
            if started.elapsed() >= Duration::from_secs(60) {
                report(
                    &app,
                    &format!(
                        "{}|{}",
                        if found {
                            "opal.timeout"
                        } else {
                            "opal.missing"
                        },
                        folder.display()
                    ),
                );
                return;
            }
            tokio::time::sleep(Duration::from_millis(550)).await;
        }
    });
}

fn report(app: &tauri::AppHandle, error: &str) {
    *app.state::<Intake>()
        .2
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = Some(error.to_owned());
    let _ = app.emit("opal-error", error);
}
fn publish(app: &tauri::AppHandle, display: &Display) {
    app.state::<Intake>()
        .1
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(display.id.clone(), (Instant::now(), display.clone()));
    let _ = app.emit("opal-proposal", display);
}
