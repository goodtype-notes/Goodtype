//! Sequential, bounded, session-local render/compile jobs. Blocking work keeps
//! its semaphore until completion; cancellation prevents subsequent items/output.
use super::*;
use rmcp::model::ContentBlock;
use serde_json::{Value, json};

pub(super) struct Job {
    run_id: Option<String>,
    generation: u64,
    request: Option<Arc<CapturedRequestGrant>>,
    state: Arc<Mutex<JobState>>,
}
struct JobState {
    cancelled: bool,
    done: bool,
    total: usize,
    results: Vec<Result<(Vec<ContentBlock>, HandedOver), String>>,
}
impl bridge::Bridge {
    #[allow(clippy::too_many_arguments)]
    pub(super) async fn job_tool(
        &self,
        tool: &str,
        args: Value,
        generation: u64,
        request: Option<Arc<CapturedRequestGrant>>,
        max_text: usize,
        hand: &mut HandedOver,
    ) -> Result<Vec<ContentBlock>, String> {
        if tool == "job_start" {
            let items = args["items"]
                .as_array()
                .filter(|v| !v.is_empty() && v.len() <= 8)
                .ok_or("invalid job items: expected 1 to 8")?
                .clone();
            if serde_json::to_vec(&items).map_err(|e| e.to_string())?.len() > max_text {
                return Err("limit_reached: job arguments".into());
            }
            for item in &items {
                if !matches!(item["tool"].as_str(), Some("render" | "typst_compile"))
                    || !item["arguments"].is_object()
                {
                    return Err("invalid job item".into());
                }
            }
            let run_id = request
                .as_ref()
                .and_then(|r| self.helper.codex.active_run(&r.conversation_id));
            let total = items.len();
            let id = random_hex(16)?;
            let state = Arc::new(Mutex::new(JobState {
                cancelled: false,
                done: false,
                total,
                results: Vec::new(),
            }));
            {
                let mut inner = self.helper.inner.lock().unwrap_or_else(|e| e.into_inner());
                if !inner.grant_current(&self.id, generation, request.as_deref()) {
                    return Err("changed: grants revoked during work".into());
                }
                let session = inner.sessions.get_mut(&self.id).ok_or("session ended")?;
                if session.jobs.len() >= 4 {
                    return Err("limit_reached: collect existing jobs".into());
                }
                if session
                    .jobs
                    .values()
                    .filter(|j| {
                        let s = j.state.lock().unwrap_or_else(|e| e.into_inner());
                        !s.done
                    })
                    .count()
                    >= 2
                {
                    return Err("busy".into());
                }
                session.jobs.insert(
                    id.clone(),
                    Job {
                        run_id: run_id.clone(),
                        generation,
                        request: request.clone(),
                        state: state.clone(),
                    },
                );
            }
            emit(
                self.app.as_ref(),
                &id,
                run_id.as_deref(),
                &state.lock().unwrap_or_else(|e| e.into_inner()),
            );
            let job_id = id.clone();
            let bridge = self.clone();
            tauri::async_runtime::spawn_blocking(move || {
                let mut retained = 0;
                for item in items {
                    let current = bridge
                        .helper
                        .inner
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .grant_current(&bridge.id, generation, request.as_deref());
                    if !current || state.lock().unwrap_or_else(|e| e.into_inner()).cancelled {
                        break;
                    }
                    let mut handed = HandedOver::default();
                    let mut grant = String::new();
                    let mut approval = None;
                    let mut result = tauri::async_runtime::block_on(bridge.run_inner(
                        item["tool"].as_str().unwrap(),
                        item["arguments"].clone(),
                        &mut handed,
                        &mut grant,
                        generation,
                        request.as_deref(),
                        &mut approval,
                    ))
                    .map(|content| (content, handed));
                    if let Ok((content, _)) = &result {
                        let bytes = serde_json::to_vec(content).map_or(usize::MAX, |v| v.len());
                        if bytes > 15 * 1024 * 1024usize - retained {
                            result = Err("limit_reached: retained job output".into());
                        } else {
                            retained += bytes;
                        }
                    }
                    let mut s = state.lock().unwrap_or_else(|e| e.into_inner());
                    if s.cancelled {
                        break;
                    }
                    s.results.push(result);
                    emit(bridge.app.as_ref(), &job_id, run_id.as_deref(), &s);
                }
                let mut s = state.lock().unwrap_or_else(|e| e.into_inner());
                s.done = true;
                emit(bridge.app.as_ref(), &job_id, run_id.as_deref(), &s);
            });
            return super::bridge::text_result(
                json!({"id":id,"status":"running","completed":0,"total":total}),
                max_text,
                hand,
            );
        }
        let id = args["id"].as_str().ok_or("missing job id")?;
        let mut inner = self.helper.inner.lock().unwrap_or_else(|e| e.into_inner());
        let session = inner.sessions.get(&self.id).ok_or("session ended")?;
        let job = session.jobs.get(id).ok_or("unknown job")?;
        if !inner.grant_current(&self.id, job.generation, job.request.as_deref()) {
            inner.sessions.get_mut(&self.id).unwrap().jobs.remove(id);
            return Err("changed: job grants revoked".into());
        }
        let run_id = job.run_id.clone();
        let state = job.state.clone();
        let mut state = state.lock().unwrap_or_else(|e| e.into_inner());
        if tool == "job_cancel" {
            state.cancelled = true;
            emit(self.app.as_ref(), id, run_id.as_deref(), &state);
        }
        let status = if state.cancelled {
            "cancelled"
        } else if state.done {
            "completed"
        } else {
            "running"
        };
        let mut metadata =
            json!({"id":id,"status":status,"completed":state.results.len(),"total":state.total});
        if tool == "job_result" {
            metadata["items"] = json!(
                state
                    .results
                    .iter()
                    .enumerate()
                    .map(|(index, result)| match result {
                        Ok(_) => json!({"index":index,"status":"completed"}),
                        Err(error) => json!({"index":index,"error":error}),
                    })
                    .collect::<Vec<_>>()
            );
            let mut out = super::bridge::text_result(metadata, max_text, hand)?;
            for (content, handed) in state.results.iter().flatten() {
                out.extend(content.clone());
                hand.source_bytes += handed.source_bytes;
                hand.strokes += handed.strokes;
                hand.images.extend(handed.images.clone());
            }
            if state.done {
                inner.sessions.get_mut(&self.id).unwrap().jobs.remove(id);
            }
            return Ok(out);
        }
        super::bridge::text_result(metadata, max_text, hand)
    }
}

fn emit(app: Option<&tauri::AppHandle>, id: &str, run: Option<&str>, state: &JobState) {
    if let (Some(app), Some(run)) = (app, run) {
        let status = if state.cancelled {
            "cancelled"
        } else if !state.done {
            "running"
        } else if state.results.iter().any(Result::is_err) {
            "failed"
        } else {
            "completed"
        };
        let _ = app.emit_to(
            "main",
            "helper://job",
            json!({"id":id,"runId":run,
            "completed":state.results.len(),"total":state.total,"status":status}),
        );
    }
}

pub(super) fn cancel_job(
    app: tauri::AppHandle,
    helper: tauri::State<'_, Helper>,
    run_id: String,
    id: String,
) -> Result<(), String> {
    let (session_id, conversation, generation, request, state) = {
        let inner = helper.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner
            .sessions
            .iter()
            .find_map(|(sid, session)| {
                let job = session.jobs.get(&id)?;
                if job.run_id.as_deref() != Some(&run_id) {
                    return None;
                }
                Some((
                    sid.clone(),
                    session.conversation.clone()?,
                    job.generation,
                    job.request.clone(),
                    job.state.clone(),
                ))
            })
            .ok_or("unknown job for run")?
    };
    if helper.codex.active_run(&conversation).as_deref() != Some(&run_id) {
        return Err("run ended".into());
    }
    let inner = helper.inner.lock().unwrap_or_else(|e| e.into_inner());
    if !inner.grant_current(&session_id, generation, request.as_deref()) {
        return Err("changed: job grants revoked".into());
    }
    let mut state = state.lock().unwrap_or_else(|e| e.into_inner());
    state.cancelled = true;
    emit(Some(&app), &id, Some(&run_id), &state);
    Ok(())
}
