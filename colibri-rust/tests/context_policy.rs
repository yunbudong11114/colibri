use colibri_rust::{
    config::AgentConfig,
    messages::{Message, ModelLimits, ModelResponse, ModelUsage, ToolCall},
    model::{FakeModel, ModelClient},
    session::AgentSession,
};
use std::sync::{Arc, Mutex};
fn session() -> AgentSession {
    let mut config = AgentConfig::default();
    config.session.transcript = false;
    config.memory.enabled = false;
    AgentSession::new(config, Box::new(FakeModel::new()))
}
struct Metered {
    input: usize,
    output: usize,
    cache: usize,
}
impl ModelClient for Metered {
    fn complete(
        &mut self,
        _: &[Message],
        _: &[serde_json::Value],
        _: &str,
        _: &ModelLimits,
    ) -> Result<ModelResponse, String> {
        Ok(ModelResponse {
            text: "done".into(),
            usage: Some(ModelUsage {
                input_tokens: self.input,
                output_tokens: self.output,
                cache_read_tokens: self.cache,
                total_tokens: self.input + self.output + self.cache,
                ..Default::default()
            }),
            ..Default::default()
        })
    }
}
fn metered(budget: usize, input: usize, output: usize, cache: usize) -> AgentSession {
    let mut config = AgentConfig::default();
    config.memory.enabled = false;
    config.session.transcript = false;
    config.tools.enabled.clear();
    config.skills.max_catalog = 0;
    config.session.input_context_tokens = budget;
    AgentSession::new(
        config,
        Box::new(Metered {
            input,
            output,
            cache,
        }),
    )
}
#[test]
fn reported_input_plus_output_at_eighty_percent_compacts_before_next_request() {
    let mut app = metered(100, 70, 10, 0);
    app.submit("one").unwrap();
    assert!(app.summary.is_empty());
    app.submit("two").unwrap();
    assert!(!app.summary.is_empty());
}
#[test]
fn cache_tokens_count_once_and_large_new_content_is_not_estimated() {
    let mut below = metered(100, 10, 10, 59);
    below.submit("one").unwrap();
    below.submit(&"x".repeat(100_000)).unwrap();
    assert!(below.summary.is_empty());
    let mut at = metered(100, 10, 10, 60);
    at.submit("one").unwrap();
    at.submit("two").unwrap();
    assert!(!at.summary.is_empty());
}
#[test]
fn no_usage_does_not_invent_a_context_size() {
    let mut app = session();
    Arc::make_mut(&mut app.config).session.input_context_tokens = 10;
    app.submit(&"x".repeat(100_000)).unwrap();
    app.submit("next").unwrap();
    assert!(app.summary.is_empty());
}
#[test]
fn manual_compaction_invalidates_old_reported_usage() {
    let mut app = metered(1000, 70, 10, 0);
    app.submit("one").unwrap();
    app.submit("two").unwrap();
    app.submit("/compact").unwrap();
    Arc::make_mut(&mut app.config).session.input_context_tokens = 100;
    let old = app.summary.clone();
    app.submit("three").unwrap();
    assert_eq!(app.summary, old);
}
#[test]
fn token_budget_validation_and_obsolete_fields() {
    let home = std::env::temp_dir().join(format!("colibri-context-config-{}", std::process::id()));
    std::fs::create_dir_all(&home).unwrap();
    let path = home.join("config.toml");
    for value in ["0", "65536", "-1", "'text'", "1.5"] {
        std::fs::write(&path, format!("[session]\ninput_context_tokens={value}\n")).unwrap();
        let result = AgentConfig::load(Some(&path));
        if value == "0" || value == "65536" {
            assert_eq!(
                result.unwrap().session.input_context_tokens,
                value.parse::<usize>().unwrap()
            );
        } else {
            assert!(result.is_err());
        }
    }
    for text in [
        "[model]\ninput_context_tokens=65536",
        "[session]\nmax_context_memory_mib=10",
        "[session]\nauto_compact_tokens=65536",
    ] {
        std::fs::write(&path, text).unwrap();
        assert!(AgentConfig::load(Some(&path)).is_err());
    }
    std::fs::remove_dir_all(home).unwrap();
}
#[test]
fn model_change_invalidates_usage_but_budget_change_preserves_it() {
    let mut app = metered(1000, 70, 10, 0);
    app.submit("one").unwrap();
    let mut config = (*app.config).clone();
    config.session.input_context_tokens = 100;
    app.adopt_runtime(
        Arc::new(config.clone()),
        Arc::new(Mutex::new(Box::new(Metered {
            input: 70,
            output: 10,
            cache: 0,
        }))),
    );
    app.submit("two").unwrap();
    assert!(!app.summary.is_empty());
    let mut app = metered(100, 70, 10, 0);
    app.submit("one").unwrap();
    config.model.model = "other".into();
    app.adopt_runtime(
        Arc::new(config),
        Arc::new(Mutex::new(Box::new(Metered {
            input: 70,
            output: 10,
            cache: 0,
        }))),
    );
    app.submit("two").unwrap();
    assert!(app.summary.is_empty());
}
#[test]
fn recovery_preserves_last_actual_usage_and_compaction_emits_activity() {
    use colibri_rust::{session_history::TranscriptHistoryLoader, transcript::TranscriptWriter};
    use std::collections::BTreeMap;
    let home =
        std::env::temp_dir().join(format!("colibri-context-recovery-{}", std::process::id()));
    std::fs::create_dir_all(home.join("transcripts")).unwrap();
    let path = home.join("transcripts/2026-11-29.jsonl");
    let writer = TranscriptWriter::new(path, BTreeMap::new(), 0, 0).unwrap();
    let mut config = AgentConfig::default();
    config.memory.enabled = false;
    config.tools.enabled.clear();
    config.session.input_context_tokens = 100;
    let mut app = AgentSession::from_shared(
        Arc::new(config.clone()),
        Arc::new(Mutex::new(Box::new(Metered {
            input: 70,
            output: 10,
            cache: 0,
        }))),
        Some(Arc::new(Mutex::new(writer))),
        BTreeMap::new(),
    )
    .with_runtime_home(home.clone());
    app.submit("one").unwrap();
    drop(app);
    config.session.transcript = false;
    let loader = TranscriptHistoryLoader::for_home(home.clone());
    let stages = Arc::new(Mutex::new(Vec::new()));
    let output = Arc::clone(&stages);
    let mut restored = AgentSession::new(
        config,
        Box::new(Metered {
            input: 70,
            output: 10,
            cache: 0,
        }),
    )
    .with_runtime_home(home.clone())
    .with_model_history_loader(Box::new(move || loader.load_model("local")))
    .with_activity_callback(Arc::new(move |s| output.lock().unwrap().push(s.to_owned())));
    restored.submit("two").unwrap();
    assert!(!restored.summary.is_empty());
    assert!(stages.lock().unwrap().iter().any(|s| s == "compacting"));
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn manual_compaction_preserves_current_tool_round_and_evidence() {
    let mut app = session();
    app.messages.push(Message::new("user", "Diagnose gateway"));
    app.messages
        .push(Message::new("tool", "PID 68903 state Z RSS 0"));
    app.messages
        .push(Message::new("assistant", "Gateway is a zombie"));
    app.messages.push(Message::new("user", "Repair it"));
    let mut call = Message::new("assistant", "");
    call.tool_calls.push(ToolCall {
        id: "repair".into(),
        name: "shell.run".into(),
        arguments: Default::default(),
    });
    app.messages.push(call);
    let mut result = Message::new("tool", "running");
    result.tool_call_id = Some("repair".into());
    app.messages.push(result);
    let latest = app.messages[3..].to_vec();
    let response = app.submit("/compact").unwrap();
    assert!(response.text.contains("已压缩"));
    assert_eq!(app.messages, latest);
    assert!(app.summary.contains("state Z RSS 0"));
    assert!(!app.summary.contains("Repair it"));
    assert_eq!(app.submit("/compact").unwrap().error_type, None);
    assert_eq!(app.messages, latest);
}

#[test]
fn context_meter_uses_actual_usage_and_clears_after_compaction() {
    let events = Arc::new(Mutex::new(Vec::new()));
    let output = Arc::clone(&events);
    let mut app = metered(1000, 70, 10, 0)
        .with_context_meter_callback(Arc::new(move |row| output.lock().unwrap().push(row)));
    assert_eq!(app.context_meter_status()["measured"], false);
    app.submit("one").unwrap();
    let status = app.context_meter_status();
    assert_eq!(status["used_tokens"], 80);
    assert_eq!(status["budget_tokens"], 1000);
    app.submit("two").unwrap();
    app.submit("/compact").unwrap();
    let status = app.context_meter_status();
    assert_eq!(status["measured"], false);
    assert!(status["used_tokens"].is_null());
    let events = events.lock().unwrap();
    assert!(events.iter().any(|e| e["used_tokens"] == 80));
    assert_eq!(events.last().unwrap()["measured"], false);
    assert!(!app
        .messages
        .iter()
        .any(|m| m.content.contains("context_meter")));
}

#[test]
fn local_slash_commands_keep_measured_usage_until_a_real_compaction() {
    let mut app = metered(1000, 70, 10, 0);
    app.submit("one").unwrap();
    app.submit("two").unwrap();
    for command in [
        "/clear",
        "/help",
        "/time",
        "/mcp",
        "/voice status",
        "/voice help",
        "/stop",
    ] {
        app.submit(command).unwrap();
        assert_eq!(app.context_meter_status()["used_tokens"], 80, "{command}");
        assert_eq!(
            app.context_meter_status()["budget_tokens"],
            1000,
            "{command}"
        );
    }
    app.submit("/compact").unwrap();
    assert_eq!(app.context_meter_status()["measured"], false);
}
