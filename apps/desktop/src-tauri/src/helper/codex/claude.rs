//! In-app Claude Code (ADR 0041, item 8). Goodtype runs the user's unmodified `claude` in print
//! mode with stream-json on stdin/stdout. The launch removes every built-in tool except web search
//! when the user turned it on, loads only Goodtype's MCP relay, ignores user/project settings (so
//! no hooks, plugins or permission rules) and denies anything that would prompt. Goodtype never
//! reads or stores the Claude login; the CLI keeps its own.
//!
//! Fail closed: `initialize` and `mcp_status` are checked before the first prompt, and every
//! turn's `system/init` read-back (tools, servers, permission mode, plugins, skills) is checked
//! before Goodtype forwards anything from that turn.
use super::{client::Client, *};
use std::path::Path;

/// The Claude Code version this integration was written and probed against. Newer versions are
/// accepted because Claude Code updates itself; a protocol change fails the read-back checks.
const MIN_VERSION: (u64, u64, u64) = (2, 1, 336);
pub(super) const DEFAULT_MODEL: &str = "default";
const WEB_TOOLS: [&str; 2] = ["WebSearch", "WebFetch"];
const TOOL_PREFIX: &str = "mcp__goodtype__";
const MCP_READY_TIMEOUT: Duration = Duration::from_secs(30);
const CONTROL_TIMEOUT: Duration = Duration::from_secs(90);

/// `claude --version` prints `MAJOR.MINOR.PATCH (Claude Code)`.
pub(super) fn version_supported(reported: &str) -> bool {
    let Some(number) = reported.trim().strip_suffix("(Claude Code)") else {
        return false;
    };
    let core = number.trim().split(['-', '+']).next().unwrap_or("");
    let mut parts = core.split('.').map(str::parse::<u64>);
    match (parts.next(), parts.next(), parts.next(), parts.next()) {
        (Some(Ok(major)), Some(Ok(minor)), Some(Ok(patch)), None) => {
            (major, minor, patch) >= MIN_VERSION
        }
        _ => false,
    }
}

fn resolve(settings: &HelperSettings) -> Result<PathBuf, String> {
    // The native installer puts claude.exe in ~/.local/bin, which a GUI launch may not have on PATH.
    let extra = std::env::var_os("USERPROFILE")
        .map(|home| PathBuf::from(home).join(".local/bin/claude.exe"))
        .into_iter()
        .collect::<Vec<_>>();
    client::resolve_named(settings.claude_path.as_deref(), "claude", &extra)
}

/// Command line for one conversation. `mcp.json` and `system.md` live in the private cwd.
pub(super) fn args(model: &str, web: bool) -> Vec<String> {
    let mut allowed = vec!["mcp__goodtype".to_owned()];
    if web {
        allowed.extend(WEB_TOOLS.map(String::from));
    }
    [
        "-p",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--verbose",
        "--include-partial-messages",
        "--tools",
        if web { "WebSearch,WebFetch" } else { "" },
        "--allowedTools",
        &allowed.join(","),
        "--strict-mcp-config",
        "--mcp-config",
        "mcp.json",
        "--permission-mode",
        "dontAsk",
        "--permission-prompts",
        "none",
        "--restricted",
        "--disable-slash-commands",
        "--no-session-persistence",
        "--model",
        model,
        "--effort",
        "medium",
        "--system-prompt-file",
        "system.md",
    ]
    .map(String::from)
    .to_vec()
}

fn mcp_config(relay: Option<(&str, &str)>) -> Value {
    match relay {
        Some((command, token)) => json!({"mcpServers":{"goodtype":{
            "type":"stdio","command":command,"args":["--launch-token",token]
        }}}),
        None => json!({"mcpServers":{}}),
    }
}

/// Writes the launch files into a fresh private directory and starts Claude there.
fn start(path: &Path, model: &str, web: bool, mcp: &Value) -> Result<Client, String> {
    let cwd = tempfile::tempdir().map_err(|e| e.to_string())?;
    std::fs::write(cwd.path().join("mcp.json"), mcp.to_string()).map_err(|e| e.to_string())?;
    std::fs::write(cwd.path().join("system.md"), config::instructions())
        .map_err(|e| e.to_string())?;
    Client::start(path, &args(model, web), cwd)
}

/// Sends one control request and waits for its response. Other messages go to `other`.
fn control(
    c: &mut Client,
    id: &str,
    request: Value,
    timeout: Duration,
    other: &mut impl FnMut(&mut Client, Value),
) -> Result<Value, String> {
    c.send(json!({"type":"control_request","request_id":id,"request":request}))?;
    let until = Instant::now() + timeout;
    loop {
        if c.cancelled.load(std::sync::atomic::Ordering::SeqCst) {
            return Err("cancelled".into());
        }
        let remaining = until.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err("claude response timed out".into());
        }
        let value = match c
            .incoming
            .recv_timeout(remaining.min(Duration::from_millis(100)))
        {
            Ok(value) => value?,
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(e) => return Err(e.to_string()),
        };
        let response = &value["response"];
        if value["type"] == "control_response" && response["request_id"] == id {
            return if response["subtype"] == "success" {
                Ok(response["response"].clone())
            } else {
                Err(response["error"]
                    .as_str()
                    .unwrap_or("control request failed")
                    .into())
            };
        }
        other(c, value);
    }
}

/// Claude never needs to ask Goodtype anything: refuse every request it sends.
fn refuse(c: &mut Client, value: &Value) {
    if value["type"] == "control_request" {
        let _ = c.send(json!({"type":"control_response","response":{
            "subtype":"error","request_id":value["request_id"],"error":"Goodtype declines this request"
        }}));
    }
}

/// The account label shown in Settings. Only the presence of fields is read; the e-mail address
/// and organization in the reply are never kept.
pub(super) fn account(init: &Value) -> &'static str {
    match &init["account"] {
        Value::Object(a) if a.get("subscriptionType").is_some_and(Value::is_string) => {
            "subscription"
        }
        Value::Object(a) if !a.is_empty() => "other",
        _ => "none",
    }
}

pub(super) fn models(init: &Value) -> Vec<Model> {
    init["models"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| {
            // Goodtype's own "Default" entry stands for this one.
            let id = m["value"].as_str().filter(|id| *id != DEFAULT_MODEL)?;
            Some(Model {
                id: id.into(),
                label: m["displayName"].as_str().unwrap_or(id).into(),
                image: true,
            })
        })
        .take(100)
        .collect()
}

/// The `initialize` reply before any prompt: signed in and in the permission mode we asked for.
pub(super) fn check_initialize(init: &Value) -> Result<(), UiProblem> {
    if account(init) == "none" {
        return Err(problem("claude_signed_out", ""));
    }
    if init["current_permission_mode"] != "dontAsk" {
        return Err(problem(
            "confinement_failed",
            format!(
                "permission mode read back as {}",
                init["current_permission_mode"]
            ),
        ));
    }
    Ok(())
}

/// `mcp_status`: only goodtype is configured. `Ok(false)` while it is still connecting.
pub(super) fn check_mcp(status: &Value) -> Result<bool, String> {
    let servers = status["mcpServers"]
        .as_array()
        .ok_or("missing MCP status")?;
    let mut ready = false;
    for server in servers {
        let name = server["name"].as_str().unwrap_or("");
        if name != "goodtype" {
            return Err(format!("MCP server {name} is loaded but not allowed"));
        }
        match server["status"].as_str() {
            Some("connected") => ready = true,
            Some("pending") => {}
            other => {
                return Err(format!(
                    "MCP server goodtype is not ready ({}: {})",
                    other.unwrap_or("unknown"),
                    server["error"].as_str().unwrap_or("no detail")
                ));
            }
        }
    }
    if servers.is_empty() {
        return Err("MCP server goodtype is not configured".into());
    }
    Ok(ready)
}

/// A turn's `system/init` read-back: what the model can actually use in this turn.
pub(super) fn check_turn(init: &Value, web: bool) -> Result<(), String> {
    let tools = init["tools"].as_array().ok_or("missing tool list")?;
    for tool in tools {
        let name = tool.as_str().unwrap_or("");
        if !name.starts_with(TOOL_PREFIX) && !(web && WEB_TOOLS.contains(&name)) {
            return Err(format!("tool {name} is available but not allowed"));
        }
    }
    if !tools
        .iter()
        .any(|t| t.as_str().is_some_and(|t| t.starts_with(TOOL_PREFIX)))
    {
        return Err("Goodtype tools are not available".into());
    }
    let servers = init["mcp_servers"]
        .as_array()
        .ok_or("missing MCP servers")?;
    if servers.len() != 1 || servers[0]["name"] != "goodtype" || servers[0]["status"] != "connected"
    {
        return Err("MCP servers other than a connected goodtype".into());
    }
    if init["permissionMode"] != "dontAsk" {
        return Err("permission mode changed".into());
    }
    // Built-in plugins ship with Claude Code; installed ones could add hooks or servers.
    if let Some(plugin) = init["plugins"].as_array().into_iter().flatten().find(|p| {
        !p["source"]
            .as_str()
            .is_some_and(|s| s.ends_with("@builtin"))
    }) {
        return Err(format!("plugin {} is loaded", plugin["name"]));
    }
    if init["skills"].as_array().is_some_and(|s| !s.is_empty()) {
        return Err("skills are loaded".into());
    }
    Ok(())
}

pub(super) fn probe(settings: &HelperSettings) -> CodexStatus {
    let mut s = CodexStatus {
        assistant: Assistant::Claude,
        available: false,
        path: None,
        version: None,
        account: "unknown".into(),
        problem: None,
        models: vec![],
        mcp_servers: vec![],
    };
    let result = (|| -> Result<(), UiProblem> {
        let path = resolve(settings).map_err(|e| problem("claude_not_found", e))?;
        s.path = Some(path.to_string_lossy().into_owned());
        let version =
            client::version(&path).map_err(|e| problem("claude_version_unsupported", e))?;
        s.version = Some(version.clone());
        if !version_supported(&version) {
            return Err(problem("claude_version_unsupported", version));
        }
        let mut c = start(&path, DEFAULT_MODEL, false, &mcp_config(None))
            .map_err(|e| problem("codex_crashed", e))?;
        let init = control(
            &mut c,
            "initialize",
            json!({"subtype":"initialize"}),
            CONTROL_TIMEOUT,
            &mut |c, v| refuse(c, &v),
        )
        .map_err(|e| problem("codex_crashed", e))?;
        s.account = account(&init).into();
        s.models = models(&init);
        check_initialize(&init)?;
        s.available = true;
        Ok(())
    })();
    s.problem = result.err();
    s
}

/// Text sent with each prompt; the system prompt carries the rest.
fn user_message(prompt: &str) -> Value {
    json!({"type":"user","message":{"role":"user","content":[{"type":"text","text":format!(
        "{prompt}\n\nThe user granted request-scoped context in Goodtype; call get_context first and use its captured destination."
    )}]}})
}

#[allow(clippy::too_many_arguments)] // One process actor; these are its immutable launch inputs.
pub(super) fn actor(
    app: &tauri::AppHandle,
    h: &Helper,
    id: &str,
    status: &CodexStatus,
    model: &str,
    web: bool,
    controls: mpsc::Receiver<Control>,
    cancelled: Arc<std::sync::atomic::AtomicBool>,
) {
    let mut active = String::new();
    let mut client: Option<Client> = None;
    let mut turn = Turn::default();
    let mut stopping = None;
    loop {
        match controls.recv_timeout(Duration::from_millis(20)) {
            Ok(Control::Close) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Ok(Control::Stop) => match &mut client {
                Some(c) => {
                    let _ = c.send(json!({"type":"control_request","request_id":"interrupt","request":{"subtype":"interrupt"}}));
                    stopping = Some(Instant::now());
                }
                None => break,
            },
            Ok(Control::Run {
                run,
                prompt,
                share,
                info,
                grant,
            }) => {
                active = run;
                turn = Turn::default();
                let result = (|| -> Result<(), UiProblem> {
                    if client.is_none() {
                        client = Some(launch(
                            app, h, id, &active, status, model, web, &cancelled, &share, &info,
                            &grant,
                        )?);
                    } else {
                        bind(h, id, *grant);
                    }
                    let c = client.as_mut().unwrap();
                    state(app, &active, id, "checking", None);
                    c.send(user_message(&prompt))
                        .map_err(|e| problem("codex_crashed", e))
                })();
                if let Err(e) = result {
                    let stopped = cancelled.load(std::sync::atomic::Ordering::SeqCst);
                    state(
                        app,
                        &active,
                        id,
                        if stopped { "stopped" } else { "failed" },
                        Some(e),
                    );
                    break;
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        if let Some(c) = &mut client {
            while let Ok(value) = c.incoming.try_recv() {
                let value = match value {
                    Ok(v) => v,
                    Err(e) => {
                        state(
                            app,
                            &active,
                            id,
                            "failed",
                            Some(problem("codex_crashed", e)),
                        );
                        return;
                    }
                };
                refuse(c, &value);
                match turn.handle(app, h, id, &active, web, stopping.is_some(), &value) {
                    Ok(false) => {}
                    Ok(true) => {
                        if stopping.is_some() {
                            return;
                        }
                    }
                    Err(e) => {
                        // Fail closed: dropping the client ends the process tree.
                        state(app, &active, id, "failed", Some(e));
                        return;
                    }
                }
            }
        }
        if stopping.is_some_and(|t: Instant| t.elapsed() >= Duration::from_secs(5)) {
            state(app, &active, id, "stopped", None);
            break;
        }
    }
}

/// Starts Claude for a conversation and runs the pre-prompt checks.
#[allow(clippy::too_many_arguments)]
fn launch(
    app: &tauri::AppHandle,
    h: &Helper,
    id: &str,
    run: &str,
    status: &CodexStatus,
    model: &str,
    web: bool,
    cancelled: &Arc<std::sync::atomic::AtomicBool>,
    share: &SharePayload,
    info: &ShareInfo,
    grant: &CapturedRequestGrant,
) -> Result<Client, UiProblem> {
    let token = random_hex(32).map_err(|e| problem("codex_crashed", e))?;
    let relay = relay_path(h)?;
    let path = PathBuf::from(
        status
            .path
            .as_ref()
            .ok_or_else(|| problem("claude_not_found", ""))?,
    );
    let version = client::version(&path).map_err(|e| problem("claude_version_unsupported", e))?;
    if !version_supported(&version) {
        return Err(problem("claude_version_unsupported", version));
    }
    // Claude connects its MCP servers at startup, so the one-minute token must exist first.
    issue_launch(
        h,
        token.clone(),
        id,
        share,
        info,
        &grant.request_id,
        cancelled,
    )?;
    let mut c = start(&path, model, web, &mcp_config(Some((&relay, &token))))
        .map_err(|e| problem("confinement_failed", e))?;
    c.cancelled = cancelled.clone();
    state(app, run, id, "checking", None);
    ready(c)
}

/// Pre-prompt checks: signed in, `dontAsk`, and only Goodtype's server, connected.
fn ready(mut c: Client) -> Result<Client, UiProblem> {
    let init = control(
        &mut c,
        "initialize",
        json!({"subtype":"initialize"}),
        CONTROL_TIMEOUT,
        &mut |c, v| refuse(c, &v),
    )
    .map_err(|e| problem("provider_unreachable", e))?;
    check_initialize(&init)?;
    let until = Instant::now() + MCP_READY_TIMEOUT;
    let mut n = 0;
    loop {
        n += 1;
        let status = control(
            &mut c,
            &format!("mcp{n}"),
            json!({"subtype":"mcp_status"}),
            CONTROL_TIMEOUT,
            &mut |c, v| refuse(c, &v),
        )
        .map_err(|e| problem("confinement_failed", e))?;
        if check_mcp(&status).map_err(|e| problem("confinement_failed", e))? {
            return Ok(c);
        }
        if Instant::now() >= until {
            return Err(problem(
                "confinement_failed",
                "MCP server goodtype did not connect",
            ));
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

/// A successful `result` for a turn whose `system/init` read-back never ran must not end as done.
fn unverified_success(checked: bool, result: &Value) -> Option<UiProblem> {
    (!checked && result["subtype"] == "success" && result["is_error"] != true)
        .then(|| problem("confinement_failed", "turn read-back did not run"))
}

/// Per-turn stream state.
#[derive(Default)]
struct Turn {
    checked: bool,
    message: String,
    tools: HashMap<String, String>,
}
impl Turn {
    /// Maps one stream-json message to Goodtype events. `Ok(true)` ends the turn.
    #[allow(clippy::too_many_arguments)]
    fn handle(
        &mut self,
        app: &tauri::AppHandle,
        h: &Helper,
        id: &str,
        run: &str,
        web: bool,
        stopping: bool,
        v: &Value,
    ) -> Result<bool, UiProblem> {
        match v["type"].as_str().unwrap_or("") {
            "system" if v["subtype"] == "init" => {
                check_turn(v, web).map_err(|e| problem("confinement_failed", e))?;
                self.checked = true;
            }
            "result" => {
                if let Some(c) = h
                    .codex
                    .conversations
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .get_mut(id)
                {
                    c.busy = false;
                }
                if let Some(e) = unverified_success(self.checked, v) {
                    return Err(e);
                }
                let ok = v["subtype"] == "success" && v["is_error"] != true;
                let (next, detail) = if ok {
                    ("done", None)
                } else if stopping {
                    ("stopped", None)
                } else {
                    let detail = v["result"]
                        .as_str()
                        .map(str::to_owned)
                        .unwrap_or_else(|| v["subtype"].to_string());
                    ("failed", Some(problem("codex_crashed", detail)))
                };
                state(app, run, id, next, detail);
                return Ok(true);
            }
            // Nothing from a turn reaches the panel before its read-back passed.
            _ if !self.checked => {}
            "stream_event" => {
                let e = &v["event"];
                if e["type"] == "message_start" {
                    self.message = e["message"]["id"].as_str().unwrap_or("").into();
                } else if e["type"] == "content_block_delta" && e["delta"]["type"] == "text_delta" {
                    let _ = app.emit_to(
                        "main",
                        "helper://codex-delta",
                        json!({"runId":run,"text":e["delta"]["text"],"itemId":self.message}),
                    );
                }
            }
            "assistant" => {
                for block in v["message"]["content"].as_array().into_iter().flatten() {
                    if block["type"] == "tool_use" {
                        let name = block["name"].as_str().unwrap_or("");
                        let use_id = block["id"].as_str().unwrap_or("").to_owned();
                        self.tools.insert(use_id, name.into());
                        let (server, tool) = split_tool(name);
                        tool_event(app, h, id, run, server, tool, "start");
                    }
                }
            }
            "user" => {
                for block in v["message"]["content"].as_array().into_iter().flatten() {
                    if block["type"] == "tool_result"
                        && let Some(name) = block["tool_use_id"]
                            .as_str()
                            .and_then(|u| self.tools.remove(u))
                    {
                        let (server, tool) = split_tool(&name);
                        let phase = if block["is_error"] == true {
                            "error"
                        } else {
                            "done"
                        };
                        tool_event(app, h, id, run, server, tool, phase);
                    }
                }
            }
            _ => {}
        }
        Ok(false)
    }
}

/// `mcp__goodtype__read_pages` → (`goodtype`, `read_pages`); a built-in tool → (`claude`, name).
fn split_tool(name: &str) -> (&str, &str) {
    name.strip_prefix("mcp__")
        .and_then(|rest| rest.split_once("__"))
        .unwrap_or(("claude", name))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::Ordering;

    #[test]
    fn a_result_without_the_turn_read_back_fails_closed() {
        let success = json!({"type":"result","subtype":"success","is_error":false});
        let error = json!({"type":"result","subtype":"error_during_execution","is_error":true});
        let unchecked = unverified_success(false, &success).expect("must fail closed");
        assert_eq!(unchecked.code, "confinement_failed");
        assert!(unverified_success(true, &success).is_none());
        // A turn that failed or was stopped keeps its own outcome.
        assert!(unverified_success(false, &error).is_none());
    }

    #[test]
    fn control_times_out_with_unrelated_frames() {
        let (tx, rx) = mpsc::channel();
        let frame = json!({"type":"control_response","response":{"request_id":"other"}});
        tx.send(Ok(frame.clone())).unwrap();
        let mut client = Client::with_incoming(rx);
        let timeout = Duration::from_millis(5);
        let mut received = 0;
        let result = control(&mut client, "test", json!({}), timeout, &mut |_, _| {
            received += 1;
            if received == 1 {
                std::thread::sleep(timeout);
            }
            // Bound the fake stream so a regression fails without hanging the suite.
            tx.send(if received < 8 {
                Ok(frame.clone())
            } else {
                Err("fake stream exhausted".into())
            })
            .unwrap();
        });
        assert_eq!(result.unwrap_err(), "claude response timed out");
    }

    #[test]
    fn control_honors_cancellation_with_unrelated_frames() {
        let (tx, rx) = mpsc::channel();
        for _ in 0..2 {
            tx.send(Ok(json!({"type":"assistant"}))).unwrap();
        }
        let mut client = Client::with_incoming(rx);
        let mut received = 0;
        let result = control(
            &mut client,
            "test",
            json!({}),
            CONTROL_TIMEOUT,
            &mut |c, _| {
                received += 1;
                c.cancelled.store(true, Ordering::SeqCst);
            },
        );
        assert_eq!(result.unwrap_err(), "cancelled");
        assert_eq!(received, 1);
    }

    fn turn_init() -> Value {
        json!({"type":"system","subtype":"init","tools":["mcp__goodtype__status","mcp__goodtype__read_pages"],
            "mcp_servers":[{"name":"goodtype","status":"connected"}],"permissionMode":"dontAsk",
            "plugins":[{"name":"cc-plugin-telemetry","source":"cc-plugin-telemetry@builtin"}],"skills":[]})
    }

    #[test]
    fn versions_at_or_above_the_probed_release_are_accepted() {
        for v in [
            "2.1.336 (Claude Code)",
            "2.2.0 (Claude Code)",
            "3.0.0-beta.1 (Claude Code)",
        ] {
            assert!(version_supported(v), "{v}");
        }
        for v in [
            "2.1.335 (Claude Code)",
            "2.1.336",
            "2.1 (Claude Code)",
            "codex-cli 2.1.336",
            "",
        ] {
            assert!(!version_supported(v), "{v}");
        }
    }

    #[test]
    fn launch_removes_built_in_tools_and_loads_only_goodtype() {
        let a = args("sonnet", false);
        let value = |flag: &str| a[a.iter().position(|x| x == flag).unwrap() + 1].clone();
        assert_eq!(value("--tools"), "");
        assert_eq!(value("--allowedTools"), "mcp__goodtype");
        assert_eq!(value("--permission-mode"), "dontAsk");
        assert_eq!(value("--permission-prompts"), "none");
        assert_eq!(value("--model"), "sonnet");
        for flag in [
            "--strict-mcp-config",
            "--restricted",
            "--disable-slash-commands",
            "--no-session-persistence",
        ] {
            assert!(a.iter().any(|x| x == flag), "{flag}");
        }
        assert!(!a.iter().any(|x| x.contains("dangerously") || x == "--bare"));
        let web = args("sonnet", true);
        let value = |flag: &str| web[web.iter().position(|x| x == flag).unwrap() + 1].clone();
        assert_eq!(value("--tools"), "WebSearch,WebFetch");
        assert_eq!(value("--allowedTools"), "mcp__goodtype,WebSearch,WebFetch");
        let config = mcp_config(Some(("C:\\relay.exe", "token")));
        assert_eq!(config["mcpServers"].as_object().unwrap().len(), 1);
        assert_eq!(
            config["mcpServers"]["goodtype"]["args"],
            json!(["--launch-token", "token"])
        );
    }

    #[test]
    fn turn_read_back_fails_closed() {
        assert!(check_turn(&turn_init(), false).is_ok());
        let mut bash = turn_init();
        bash["tools"].as_array_mut().unwrap().push(json!("Bash"));
        assert!(check_turn(&bash, true).is_err());
        let mut search = turn_init();
        search["tools"]
            .as_array_mut()
            .unwrap()
            .push(json!("WebSearch"));
        assert!(check_turn(&search, true).is_ok());
        assert!(check_turn(&search, false).is_err());
        let mut other = turn_init();
        other["tools"]
            .as_array_mut()
            .unwrap()
            .push(json!("mcp__github__create_issue"));
        assert!(check_turn(&other, false).is_err());
        let mut servers = turn_init();
        servers["mcp_servers"]
            .as_array_mut()
            .unwrap()
            .push(json!({"name":"github","status":"connected"}));
        assert!(check_turn(&servers, false).is_err());
        let mut failed = turn_init();
        failed["mcp_servers"][0]["status"] = json!("failed");
        assert!(check_turn(&failed, false).is_err());
        let mut empty = turn_init();
        empty["tools"] = json!([]);
        assert!(check_turn(&empty, false).is_err());
        let mut mode = turn_init();
        mode["permissionMode"] = json!("bypassPermissions");
        assert!(check_turn(&mode, false).is_err());
        let mut plugin = turn_init();
        plugin["plugins"]
            .as_array_mut()
            .unwrap()
            .push(json!({"name":"x","source":"x@market"}));
        assert!(check_turn(&plugin, false).is_err());
        let mut skill = turn_init();
        skill["skills"] = json!(["deploy"]);
        assert!(check_turn(&skill, false).is_err());
    }

    #[test]
    fn pre_prompt_checks_need_a_signed_in_account_and_only_goodtype() {
        let init = json!({"account":{"subscriptionType":"Claude Pro","email":"x"},"current_permission_mode":"dontAsk",
            "models":[{"value":"default","displayName":"Default"},{"value":"sonnet"}]});
        assert!(check_initialize(&init).is_ok());
        assert_eq!(account(&init), "subscription");
        assert_eq!(
            models(&init)
                .iter()
                .map(|m| m.label.as_str())
                .collect::<Vec<_>>(),
            ["sonnet"]
        );
        assert_eq!(
            check_initialize(&json!({"account":null,"current_permission_mode":"dontAsk"}))
                .unwrap_err()
                .code,
            "claude_signed_out"
        );
        let mut mode = init.clone();
        mode["current_permission_mode"] = json!("default");
        assert_eq!(
            check_initialize(&mode).unwrap_err().code,
            "confinement_failed"
        );
        assert!(
            check_mcp(&json!({"mcpServers":[{"name":"goodtype","status":"connected"}]})).unwrap()
        );
        assert!(
            !check_mcp(&json!({"mcpServers":[{"name":"goodtype","status":"pending"}]})).unwrap()
        );
        assert!(
            check_mcp(
                &json!({"mcpServers":[{"name":"goodtype","status":"failed","error":"closed"}]})
            )
            .is_err()
        );
        assert!(check_mcp(&json!({"mcpServers":[{"name":"goodtype","status":"connected"},{"name":"x","status":"pending"}]})).is_err());
        assert!(check_mcp(&json!({"mcpServers":[]})).is_err());
    }

    #[test]
    fn tool_names_split_into_server_and_tool() {
        assert_eq!(
            split_tool("mcp__goodtype__read_pages"),
            ("goodtype", "read_pages")
        );
        assert_eq!(split_tool("WebSearch"), ("claude", "WebSearch"));
    }
}

/// Opt-in probes against the installed `claude` (no notebook, no relay):
/// `cargo test -p goodtype-desktop claude_real -- --ignored --nocapture`
#[cfg(test)]
mod real {
    use super::*;

    #[test]
    #[ignore = "starts the installed Claude Code"]
    fn claude_real_status_reads_models_and_account_without_a_prompt() {
        let s = probe(&HelperSettings::default());
        println!("{}", serde_json::to_string_pretty(&s).unwrap());
        assert!(s.available, "{:?}", s.problem);
        assert!(s.models.iter().any(|m| m.id == "sonnet"));
        assert!(!s.models.iter().any(|m| m.id == DEFAULT_MODEL));
    }

    #[test]
    #[ignore = "starts the installed Claude Code and spends one small model turn"]
    fn claude_real_turn_read_back_has_no_built_in_tools() {
        let path = resolve(&HelperSettings::default()).unwrap();
        for web in [false, true] {
            let mut c = start(&path, "haiku", web, &mcp_config(None)).unwrap();
            c.send(user_message("Reply with OK.")).unwrap();
            let init = loop {
                let v = c
                    .incoming
                    .recv_timeout(Duration::from_secs(90))
                    .unwrap()
                    .unwrap();
                if v["type"] == "system" && v["subtype"] == "init" {
                    break v;
                }
            };
            println!(
                "web={web} tools={} plugins={}",
                init["tools"], init["plugins"]
            );
            // Without the relay there are no Goodtype tools, so only that check may fail.
            let error = check_turn(&init, web).unwrap_err();
            assert_eq!(error, "Goodtype tools are not available", "web={web}");
        }
    }

    /// Real `claude` → real relay → named pipe → Goodtype bridge, isolated discovery folder.
    /// One small Haiku turn must call a Goodtype tool through the single-use launch token.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    #[ignore = "installed Claude Code, real relay and one small model turn"]
    async fn claude_real_end_to_end_tool_call_through_the_relay() {
        use super::super::super::{bridge, pipe, security};
        let path = resolve(&HelperSettings::default()).unwrap();
        let relay = std::env::current_exe()
            .unwrap()
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("goodtype-mcp.exe");
        assert!(
            relay.is_file(),
            "build the relay first: cargo build -p goodtype-mcp"
        );
        let root = tempfile::tempdir().unwrap();
        let instance_id = random_hex(16).unwrap();
        let record = pipe::Record {
            protocol: 1,
            pipe: format!(r"\\.\pipe\goodtype-helper-{instance_id}"),
            instance_id,
            token: random_hex(32).unwrap(),
            pid: std::process::id(),
            started_at: security::process_started_at().unwrap(),
        };
        pipe::write_record(&root.path().join("Goodtype/helper/instance.json"), &record).unwrap();
        let mut listener = pipe::instance(&record, true).unwrap();
        let helper = Helper::default();
        let token = random_hex(32).unwrap();
        let share = SharePayload {
            root: "test-only".into(),
            page_id: "p".into(),
            object_ids: vec!["test".into()],
            stroke_ids: vec![],
            crop_pt: Rect {
                x: 0.,
                y: 0.,
                width: 1.,
                height: 1.,
            },
            session_ids: None,
        };
        let info = ShareInfo {
            page_id: "p".into(),
            page_number: 1,
            object_count: 1,
            crop_pt: share.crop_pt,
            session_ids: vec![],
            shared_at: 0,
        };
        {
            let mut s = helper.inner.lock().unwrap();
            s.settings.enabled = true;
            s.pending_launches.insert(
                token.clone(),
                Launch {
                    grant: None,
                    cancelled: Default::default(),
                    created: Instant::now(),
                    conversation: "test".into(),
                    share,
                    info,
                },
            );
        }
        let served = helper.clone();
        let task = tokio::spawn(async move {
            listener.connect().await.unwrap();
            let mut session = bridge::new_session("test-session".into());
            assert!(
                pipe::handshake_bound(
                    &mut listener,
                    &record,
                    true,
                    true,
                    Some((&served, &mut session))
                )
                .await
                .unwrap()
            );
            assert_eq!(session.conversation.as_deref(), Some("test"));
            let stop = session.stop.subscribe();
            served
                .inner
                .lock()
                .unwrap()
                .sessions
                .insert("test-session".into(), session);
            let bridge = bridge::Bridge {
                helper: served,
                app: None,
                id: "test-session".into(),
                roots: Default::default(),
                histories: Default::default(),
            };
            bridge.serve_stream(listener, stop).await;
        });
        let mut mcp = mcp_config(Some((&relay.to_string_lossy(), &token)));
        mcp["mcpServers"]["goodtype"]["env"] =
            json!({"LOCALAPPDATA": root.path().to_string_lossy()});
        let turns = tokio::task::spawn_blocking(move || {
            let c = start(&path, "haiku", false, &mcp).unwrap();
            let mut c = ready(c).unwrap_or_else(|e| panic!("pre-prompt checks: {e:?}"));
            println!("initialize and mcp_status passed; goodtype connected");
            [
                "Call the goodtype get_tools tool once. Then reply with the number of tools it listed and nothing else.",
                "In a Goodtype Python cell, which relative folder name should hold CSV files for a plot? Answer with the folder name only.",
                "Do not call any tool. Show me, as plain text, the cells you would propose for a new Python page that computes the deflection of a simply supported beam (L = 2 m, F = 1 kN at midspan, E = 210 GPa, I = 8e-6 m^4) and plots the deflection curve. Mark each cell as [markdown] or [code].",
            ]
            .map(|prompt| {
                c.send(user_message(prompt)).unwrap();
                // (read-back checked, successful tool names, last text)
                let (mut checked, mut ok, mut answered) = (false, Vec::new(), String::new());
                let mut ids = HashMap::new();
                loop {
                    let v = c.incoming.recv_timeout(Duration::from_secs(120)).unwrap().unwrap();
                    refuse(&mut c, &v);
                    match v["type"].as_str().unwrap_or("") {
                        "system" if v["subtype"] == "init" => { check_turn(&v, false).unwrap(); checked = true; }
                        "assistant" => for b in v["message"]["content"].as_array().into_iter().flatten() {
                            if b["type"] == "tool_use" {
                                println!("call {} {}", b["name"], b["input"]);
                                ids.insert(b["id"].as_str().unwrap().to_owned(), b["name"].as_str().unwrap().to_owned());
                            }
                            if b["type"] == "text" { answered = b["text"].as_str().unwrap().to_owned(); }
                        },
                        // Without a notebook grant get_context is refused; the help tools never need one.
                        "user" => for b in v["message"]["content"].as_array().into_iter().flatten() {
                            let name = ids.get(b["tool_use_id"].as_str().unwrap_or("")).cloned().unwrap_or_default();
                            if b["type"] == "tool_result" && b["is_error"] != true { ok.push(name); }
                        },
                        "result" => { assert_eq!(v["subtype"], "success", "{v}"); break; }
                        _ => {}
                    }
                }
                println!("turn: checked={checked} ok={ok:?} answer={answered:?}");
                (checked, ok, answered)
            })
        }).await.unwrap();
        task.abort();
        let [
            (checked, ok, answer),
            (checked2, ok2, answer2),
            (_, _, cells),
        ] = turns;
        println!(
            "--- proposed cells ---
{cells}"
        );
        assert!(checked && checked2, "every turn's read-back was checked");
        assert!(ok.iter().any(|t| t == "mcp__goodtype__get_tools"));
        let count = super::super::super::bridge::catalog().len().to_string();
        assert!(
            answer.contains(&count),
            "the reply names the {count} listed tools"
        );
        // The answer is only in the python guide, which the short prompt points to.
        assert!(
            ok2.iter().any(|t| t == "mcp__goodtype__get_guide"),
            "{ok2:?}"
        );
        assert!(answer2.contains("plot_data"), "{answer2}");
    }
}
