#![cfg(unix)]
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Write,
    path::PathBuf,
    process::{Command, Stdio},
};
struct Home(PathBuf);
impl Home {
    fn new() -> Self {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let p = std::env::temp_dir().join(format!(
            "colibri-meter-{}-{}",
            std::process::id(),
            N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        fs::create_dir_all(p.join("transcripts")).unwrap();
        fs::write(p.join("config.toml"),"[model]\nprovider='fake'\nbase_url='http://127.0.0.1:9/v1'\nmodel='fixture'\n[memory]\nenabled=false\n[session]\ninput_context_tokens=100\n").unwrap();
        Self(p)
    }
}
impl Drop for Home {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn read_meter(home: &Home) -> Value {
    let mut child = Command::new(env!("CARGO_BIN_EXE_colibri-worker"))
        .arg("--home")
        .arg(&home.0)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"{\"type\":\"context_status\"}\n{\"type\":\"quit\"}\n")
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .find(|r| r["type"] == "context_meter")
        .unwrap()
}
#[test]
fn app_recovers_local_usage_without_a_model_request_or_chat_messages() {
    let h = Home::new();
    let key = format!(
        "{:x}",
        Sha256::digest(b"fake\nhttp://127.0.0.1:9/v1\nfixture")
    );
    let rows = [
        json!({"type":"model_seed","payload":{"model_stream":"local-test","history":{"messages":[{"role":"user","content":"hello","tool_calls":[]}],"summary":"","context_updates":[]}}}),
        json!({"type":"context_usage","payload":{"model_stream":"local-test","usage":{"total_tokens":35,"model_key":key}}}),
        json!({"type":"context_usage","payload":{"model_stream":"weixin-test","session_key":"weixin:user","usage":{"total_tokens":90,"model_key":key}}}),
    ];
    let text = rows.iter().map(|r| format!("{r}\n")).collect::<String>();
    let log = h.0.join("transcripts/2026-11-29.jsonl");
    fs::write(&log, &text).unwrap();
    let value = read_meter(&h);
    assert_eq!(value["used_tokens"], 35);
    assert_eq!(value["budget_tokens"], 100);
    assert_eq!(value["measured"], true);
    assert_eq!(fs::read_to_string(&log).unwrap(), text);
    assert!(h.0.join("run/app-context-meter.json").is_file());
    // A budget-only configuration edit changes the denominator, preserving the measurement.
    let path = h.0.join("config.toml");
    fs::write(
        &path,
        fs::read_to_string(&path)
            .unwrap()
            .replace("input_context_tokens=100", "input_context_tokens=200"),
    )
    .unwrap();
    let value = read_meter(&h);
    assert_eq!(value["used_tokens"], 35);
    assert_eq!(value["budget_tokens"], 200);
    let extra = json!({"type":"context_usage","payload":{"model_stream":"local-test","usage":{"total_tokens":37,"model_key":key}}});
    fs::write(&log, format!("{text}{extra}\n")).unwrap();
    assert_eq!(read_meter(&h)["used_tokens"], 37);
    // Another model must never inherit the previous model's measurement.
    fs::write(
        &path,
        fs::read_to_string(&path)
            .unwrap()
            .replace("model='fixture'", "model='other'"),
    )
    .unwrap();
    let value = read_meter(&h);
    assert_eq!(value["measured"], false);
    assert!(value["used_tokens"].is_null());
}
#[test]
fn app_without_any_measurement_has_a_budget_and_an_empty_ring_state() {
    let h = Home::new();
    let value = read_meter(&h);
    assert_eq!(value["budget_tokens"], 100);
    assert_eq!(value["measured"], false);
    assert!(value["used_tokens"].is_null());
}
