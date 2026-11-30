//! Responsive device protocol; execution semantics stay in AgentSession.
use super::*;

// The presentation cache avoids replaying model history on every App launch.
static METER_ENABLED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static METER_REVISION: Mutex<u64> = Mutex::new(0);
fn meter_path(home: &std::path::Path) -> PathBuf {
    home.join("run/app-context-meter.json")
}
fn transcript_signature(home: &std::path::Path) -> String {
    use sha2::{Digest, Sha256};
    let mut files = fs::read_dir(home.join("transcripts"))
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "jsonl"))
        .collect::<Vec<_>>();
    files.sort();
    let mut hash = Sha256::new();
    for path in files {
        if let Ok(m) = fs::metadata(&path) {
            hash.update(path.file_name().unwrap_or_default().as_encoded_bytes());
            hash.update(m.len().to_le_bytes());
            let time = m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0, |t| t.as_nanos());
            hash.update(time.to_le_bytes());
        }
    }
    format!("{:x}", hash.finalize())
}
pub(super) fn publish_context_meter(home: &std::path::Path, value: Value, expected: Option<u64>) {
    let mut revision = METER_REVISION.lock().unwrap_or_else(|e| e.into_inner());
    if expected.is_some_and(|n| n != *revision) {
        return;
    }
    *revision = revision.wrapping_add(1);
    let mut cached = value.clone();
    cached["transcript_signature"] = json!(transcript_signature(home));
    if let Ok(bytes) = serde_json::to_vec(&cached) {
        let _ = fs::create_dir_all(home.join("run"));
        let _ = crate::config_io::atomic_write(&meter_path(home), &bytes);
    }
    if METER_ENABLED.load(std::sync::atomic::Ordering::SeqCst) {
        let _ = send(&event("context_meter", value));
    }
}
fn cached_usage(home: &std::path::Path) -> Option<Option<crate::model_history::ContextUsage>> {
    let path = meter_path(home);
    let metadata = fs::metadata(&path).ok()?;
    if metadata.len() > 16384 {
        return None;
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(16385)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() > 16384 {
        return None;
    }
    let row: Value = serde_json::from_slice(&bytes).ok()?;
    if row["transcript_signature"].as_str() != Some(transcript_signature(home).as_str()) {
        return None;
    }
    let key = row["model_key"].as_str()?.to_owned();
    if row["used_tokens"].is_null() {
        return Some(None);
    }
    let total_tokens = usize::try_from(row["used_tokens"].as_u64()?).ok()?;
    Some(Some(crate::model_history::ContextUsage {
        total_tokens,
        model_key: key,
    }))
}
fn restored_meter(home: &std::path::Path, config: &crate::config::AgentConfig) -> Value {
    if !config.session.transcript || !config.session.restore_transcript {
        return crate::context_meter::snapshot(
            config,
            crate::model_metadata::peek(&config.model, home),
            None,
        );
    }
    let usage = cached_usage(home).unwrap_or_else(|| {
        TranscriptHistoryLoader::for_home(home.to_path_buf())
            .load_model("local")
            .last_usage
    });
    let live = Settings {
        home: home.to_path_buf(),
    }
    .config()
    .unwrap_or_else(|_| config.clone());
    let usage = if live.session.transcript && live.session.restore_transcript {
        usage
    } else {
        None
    };
    let caps = crate::model_metadata::peek(&live.model, home);
    crate::context_meter::snapshot(&live, caps, usage.as_ref())
}

pub(super) fn pipe(home: PathBuf) -> Result<(), String> {
    use std::sync::{
        atomic::{AtomicU64, Ordering},
        mpsc,
    };
    let notice: Notice = Arc::new(|text| {
        let _ = send(&event("status", json!({"text":text})));
    });
    let history_home = home.clone();
    let mut meter_reader: Option<std::thread::JoinHandle<()>> = None;
    let mut history_reader: Option<std::thread::JoinHandle<()>> = None;
    let mut app = App::new(home.clone(), Arc::clone(&notice));
    if let Err(error) = app
        .settings
        .config()
        .and_then(|c| crate::memory::initialize(&c))
    {
        send(&event("error", json!({"text":error,"startup":true}))).map_err(|e| e.to_string())?;
    }
    let slot = Arc::new(Mutex::new(None::<crate::steering::SteerHandle>));
    let epoch = Arc::new(AtomicU64::new(0));
    let stop_pending = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let actor_stop = Arc::clone(&stop_pending);
    let (tx, rx) = mpsc::sync_channel::<(u64, String)>(4);
    let actor_slot = Arc::clone(&slot);
    let actor_epoch = Arc::clone(&epoch);
    let actor = std::thread::spawn(move || {
        let mut agent = App::new(home, notice);
        agent.control = Some(actor_slot);
        agent.activity = Some(Arc::new(|stage| {
            let text = crate::session::activity::label(stage);
            let _ = send(&event("activity", json!({"text":text})));
        }));
        loop {
            if actor_stop.swap(false, Ordering::SeqCst) {
                let value = match agent.ask("/stop") {
                    Ok(text) => event("reply", json!({"text":text})),
                    Err(error) => event("error", json!({"text":error,"agent":true})),
                };
                let _ = send(&value);
            }
            let (generation, text) = match rx.recv_timeout(std::time::Duration::from_millis(30)) {
                Ok(value) => value,
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(_) => break,
            };
            if generation != actor_epoch.load(Ordering::SeqCst) && text != "/stop" {
                continue;
            }
            agent.execution_epoch = Some((Arc::clone(&actor_epoch), generation));
            let reply = match agent.ask(&text) {
                Ok(text) => event("reply", json!({"text":text})),
                Err(error) => event(
                    "error",
                    json!({"text":app_model_guidance(error),"agent":true}),
                ),
            };
            let _ = send(&reply);
        }
        agent
    });
    let mut voice_install: Option<std::thread::JoinHandle<()>> = None;
    let mut voice_install_cancel: Option<crate::cancellation::Cancellation> = None;
    let mut transcription = None;
    let mut transcription_cancel: Option<crate::cancellation::Cancellation> = None;
    let mut mcp_query: Option<std::thread::JoinHandle<()>> = None;
    let mut shutdown = false;
    for line in io::stdin().lock().lines() {
        let line = line.map_err(|e| e.to_string())?;
        let request = match serde_json::from_str::<Value>(&line) {
            Ok(v) => v,
            Err(_) => {
                let _ = send(&event("error", json!({"text":"请求格式错误"})));
                continue;
            }
        };
        let kind = request["type"].as_str().unwrap_or("");
        if kind == "context_status" {
            METER_ENABLED.store(true, std::sync::atomic::Ordering::SeqCst);
            if !meter_reader.as_ref().is_some_and(|t| !t.is_finished()) {
                if let Some(old) = meter_reader.take() {
                    let _ = old.join();
                }
                if let Ok(config) = app.settings.config() {
                    let home = app.settings.home.clone();
                    let revision = *METER_REVISION.lock().unwrap_or_else(|e| e.into_inner());
                    meter_reader = Some(std::thread::spawn(move || {
                        let value = restored_meter(&home, &config);
                        publish_context_meter(&home, value, Some(revision));
                    }));
                }
            }
            continue;
        }
        if kind == "history_page" {
            let id = request["request_id"].as_u64().unwrap_or(0);
            if history_reader.as_ref().is_some_and(|t| !t.is_finished()) {
                let _ = send(&event(
                    "history_page",
                    json!({"request_id":id,"error":"历史正在加载，请稍后重试"}),
                ));
                continue;
            }
            if let Some(old) = history_reader.take() {
                let _ = old.join();
            }
            let home = history_home.clone();
            let direction = request["direction"].as_str().unwrap_or("last").to_owned();
            let start = request["start"].as_u64().unwrap_or(0) as usize;
            history_reader = Some(std::thread::spawn(move || {
                let app = App::new(home, Arc::new(|_| {}));
                let result = app.history_page(&direction, start);
                let mut payload = result.unwrap_or_else(|e| json!({"error":e}));
                payload["request_id"] = json!(id);
                let _ = send(&event("history_page", payload));
            }));
            continue;
        }
        if kind == "submit" {
            if let Some(command) = crate::slash::parse(request["text"].as_str().unwrap_or("")) {
                if command == crate::slash::Command::Time || command == crate::slash::Command::Clear
                {
                    let request = json!({"type":if command == crate::slash::Command::Time {"time"} else {"clear_chat"}});
                    match handle(&mut app, request) {
                        Ok(Some(value)) => {
                            let _ = send(&value);
                        }
                        Err(error) => {
                            let _ = send(&event("local_reply", json!({"text":error})));
                        }
                        _ => (),
                    }
                    continue;
                }
                if command != crate::slash::Command::Voice(crate::slash::Voice::Record) {
                    if let Some(text) = crate::slash::chat_notice(&command) {
                        let _ = send(&event("local_reply", json!({"text":text})));
                        continue;
                    }
                }
            }
        }
        if kind == "submit" && crate::mcp::is_command(request["text"].as_str().unwrap_or("")) {
            if mcp_query.as_ref().is_some_and(|t| !t.is_finished()) {
                let _ = send(&event(
                    "local_reply",
                    json!({"text":"MCP 查询正在进行，请稍后重试。"}),
                ));
                continue;
            }
            if let Some(thread) = mcp_query.take() {
                let _ = thread.join();
            }
            let text = request["text"].as_str().unwrap_or("").to_owned();
            let config = app.settings.config().map(|c| c.mcp_servers);
            mcp_query = Some(std::thread::spawn(move || {
                let text = config
                    .and_then(|config| crate::mcp::command(&config, &text).unwrap())
                    .unwrap_or_else(|error| error);
                let _ = send(&event("local_reply", json!({"text":text})));
            }));
            continue;
        }
        if kind == "voice_asset_cancel" {
            if let Some(cancel) = &voice_install_cancel {
                cancel.cancel();
            }
            continue;
        }
        let voice_action = if kind == "voice_assets" {
            Some(request["action"].as_str().unwrap_or("status"))
        } else if kind == "submit" {
            crate::voice_assets::command(request["text"].as_str().unwrap_or(""))
        } else {
            None
        };
        if let Some(action) = voice_action {
            let running = voice_install
                .as_ref()
                .is_some_and(|thread| !thread.is_finished());
            if running && action != "status" {
                let _ = send(&event(
                    "local_reply",
                    json!({"text":"模型正在安装，输入 /stop 可取消。"}),
                ));
                continue;
            }
            if action == "record"
                && transcription
                    .as_ref()
                    .is_some_and(|t: &std::thread::JoinHandle<()>| !t.is_finished())
            {
                let _ = send(&event(
                    "local_reply",
                    json!({"text":"正在转写上一段录音，请稍后重试。"}),
                ));
                continue;
            }
            if action == "record" {
                match handle(&mut app, json!({"type":"voice_start"})) {
                    Ok(Some(value)) => {
                        let _ = send(&value);
                    }
                    Err(error) => {
                        let _ = send(&event("error", json!({"text":error,"voice":true})));
                    }
                    _ => (),
                }
            } else if action == "install" {
                if let Some(old) = voice_install.take() {
                    let _ = old.join();
                }
                let cancel = crate::cancellation::Cancellation::default();
                voice_install_cancel = Some(cancel.clone());
                let home = app.settings.home.clone();
                voice_install = Some(std::thread::spawn(move || {
                    let _scope = crate::cancellation::Scope::enter(cancel);
                    let result = crate::voice_assets::run(&home, "install", |text| {
                        let _ = send(&event("voice_asset_progress", json!({"text":text})));
                    });
                    let (text, ok) = match result {
                        Ok(text) => (text, true),
                        Err(text) => (text, false),
                    };
                    let _ = send(&event("voice_asset_result", json!({"text":text,"ok":ok})));
                }));
            } else {
                let text = crate::voice_assets::run(&app.settings.home, action, |_| {})
                    .unwrap_or_else(|error| error);
                let _ = send(&event("local_reply", json!({"text":text})));
            }
            continue;
        }
        if kind == "submit" || kind == "stop" {
            let text = if kind == "stop" {
                "/stop"
            } else {
                request["text"].as_str().unwrap_or("")
            };
            let handle = slot.lock().map_err(|_| "control lock poisoned")?.clone();
            if text.trim() == "/stop" {
                epoch.fetch_add(1, Ordering::SeqCst);
                if handle.as_ref().is_some_and(|h| h.stop()) {
                    let _ = send(&event(
                        "steering_received",
                        json!({"text":crate::steering::format_received("/stop")}),
                    ));
                    continue;
                }
                stop_pending.store(true, Ordering::SeqCst);
                let _ = send(&event(
                    "steering_received",
                    json!({"text":crate::steering::format_received("/stop")}),
                ));
                continue;
            } else if crate::slash::parse(text).is_none()
                && handle.as_ref().is_some_and(|h| h.steer(text))
            {
                let _ = send(&event(
                    "steering_received",
                    json!({"text":crate::steering::format_received(text)}),
                ));
                continue;
            }
            match tx.try_send((epoch.load(Ordering::SeqCst), text.to_string())) {
                Ok(()) => {}
                Err(_) => {
                    let _ = send(&event(
                        "error",
                        json!({"text":"待处理消息已满，请稍后发送"}),
                    ));
                }
            }
            continue;
        }
        if kind == "shutdown" {
            shutdown = true;
            if let Some(cancel) = &voice_install_cancel {
                cancel.cancel();
            }
            if let Some(token) = &transcription_cancel {
                token.cancel();
            }
            epoch.fetch_add(1, Ordering::SeqCst);
            if let Some(h) = slot.lock().map_err(|_| "control lock poisoned")?.as_ref() {
                h.stop_with_reason(crate::steering::StopReason::AppExit);
            }
            break;
        }
        if kind == "quit" {
            break;
        }
        if kind == "voice_start"
            && transcription
                .as_ref()
                .is_some_and(|t: &std::thread::JoinHandle<()>| !t.is_finished())
        {
            let _ = send(&event(
                "error",
                json!({"text":"正在转写上一段录音，请稍后重试。","voice":true}),
            ));
            continue;
        }
        if kind == "voice_stop" {
            if transcription
                .as_ref()
                .is_some_and(|t: &std::thread::JoinHandle<()>| !t.is_finished())
            {
                let _ = send(&event("error", json!({"text":"正在转写上一段录音"})));
                continue;
            }
            if let Some(old) = transcription.take() {
                let _ = old.join();
            }
            let recording = app.recording.take();
            let cancel = crate::cancellation::Cancellation::default();
            transcription_cancel = Some(cancel.clone());
            transcription = Some(std::thread::spawn(move || {
                let _scope = crate::cancellation::Scope::enter(cancel);
                let result = recording.map_or(Ok(String::new()), |r| r.finish(false));
                let value = match result {
                    Ok(text) if !text.is_empty() => event("draft", json!({"text":text})),
                    Ok(_) => event(
                        "error",
                        json!({"text":"未识别到语音，请靠近麦克风重试。","voice":true}),
                    ),
                    Err(error) => event("error", json!({"text":error,"voice":true})),
                };
                let _ = send(&value);
            }));
            continue;
        }
        match handle(&mut app, request) {
            Ok(Some(value)) => {
                let _ = send(&value);
            }
            Ok(None) => break,
            Err(error) => {
                let _ = send(&event("error", json!({"text":app_model_guidance(error)})));
            }
        }
    }
    if let Some(cancel) = &voice_install_cancel {
        cancel.cancel();
    }
    if let Some(thread) = voice_install {
        let _ = thread.join();
    }
    if let Some(thread) = mcp_query {
        let _ = thread.join();
    }
    drop(tx);
    let mut agent = actor.join().map_err(|_| "Agent worker panicked")?;
    if shutdown {
        if let Some(session) = &mut agent.session {
            if let Some(response) = session.stop_execution(crate::steering::StopReason::AppExit) {
                let text = response.text;
                let _ = send(&event("reply", json!({"text":text})));
            }
        }
        app.finish_voice(true).ok();
    }
    if let Some(t) = transcription {
        let _ = t.join();
    }
    if let Some(reader) = meter_reader {
        let _ = reader.join();
    }
    if let Some(reader) = history_reader {
        let _ = reader.join();
    }
    if shutdown {
        let _ = send(&event("shutdown", json!({})));
    }
    Ok(())
}
