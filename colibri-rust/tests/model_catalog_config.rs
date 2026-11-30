use colibri_rust::{
    config::AgentConfig,
    model_capabilities, model_catalog,
    tools::{run_tool, ToolContext},
};
use serde_json::{json, Value};
use std::{fs, path::PathBuf, sync::Arc};
struct Home(PathBuf);
impl Home {
    fn new() -> Self {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let p = std::env::temp_dir().join(format!(
            "colibri-model-config-{}-{}",
            std::process::id(),
            N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        fs::create_dir_all(&p).unwrap();
        Self(p)
    }
}
impl Drop for Home {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn tool(c: &ToolContext, name: &str, args: Value) -> colibri_rust::messages::ToolResult {
    run_tool(name, &args.to_string(), c).unwrap()
}
#[test]
fn config_tools_edit_both_layers_without_changing_secrets_or_comments() {
    let home = Home::new();
    let path = home.0.join("config.toml");
    fs::write(&path,"# keep me\n[model]\nprovider='fake'\nbase_url='https://example.invalid/v1'\nmodel='new-model'\napi_key='private-config-token'\n").unwrap();
    let c = ToolContext::new(
        Arc::new(AgentConfig::load(Some(&path)).unwrap()),
        home.0.clone(),
    )
    .with_runtime_home(home.0.clone());
    assert!(
        tool(
            &c,
            "config.set",
            json!({"section":"context","document":{"input_context_tokens":65536}})
        )
        .ok
    );
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("# keep me"));
    assert!(text.contains("private-config-token"));
    assert_eq!(
        AgentConfig::load(Some(&path))
            .unwrap()
            .session
            .input_context_tokens,
        65536
    );
    let models = json!({"models":[{"base_url":"https://example.invalid/v1/","model":"new-model","context_window":100000,"max_output_tokens":10000}]});
    assert!(
        tool(
            &c,
            "config.validate",
            json!({"section":"models","document":models})
        )
        .ok
    );
    assert!(!home.0.join("models.json").exists());
    assert!(
        tool(
            &c,
            "config.set",
            json!({"section":"models","document":models})
        )
        .ok
    );
    let config = AgentConfig::load(Some(&path)).unwrap();
    assert_eq!(config.session.input_context_tokens, 65536);
    assert_eq!(
        model_capabilities::resolve(&config.model).context_window,
        100000
    );
    assert!(
        tool(
            &c,
            "config.set",
            json!({"section":"context","document":{"input_context_tokens":0}})
        )
        .ok
    );
    assert_eq!(
        AgentConfig::load(Some(&path))
            .unwrap()
            .session
            .input_context_tokens,
        0
    );
    assert_eq!(
        model_catalog::read(&home.0.join("models.json"))
            .unwrap()
            .unwrap()
            .models
            .len(),
        1
    );
    let description = tool(&c, "config.describe", json!({"section":"context"}));
    assert!(description.ok);
    assert!(!description.text.contains("private-config-token"));
    let before = fs::read(&path).unwrap();
    assert!(
        !tool(
            &c,
            "config.set",
            json!({"section":"context","document":{"input_context_tokens":-1}})
        )
        .ok
    );
    assert_eq!(fs::read(&path).unwrap(), before);
}
#[test]
fn invalid_catalogs_are_rejected_without_disclosing_payloads_or_writing() {
    let home = Home::new();
    let path = home.0.join("config.toml");
    fs::write(&path, "[model]\nprovider='fake'\n").unwrap();
    let c = ToolContext::new(
        Arc::new(AgentConfig::load(Some(&path)).unwrap()),
        home.0.clone(),
    );
    for doc in [
        json!({"models":[{"base_url":"https://example.invalid/v1?key=private-payload-token","model":"m","context_window":100}]}),
        json!({"models":[{"base_url":"https://example.invalid/v1","model":"m","context_window":0}]}),
        json!({"models":[{"base_url":"https://example.invalid/v1","model":"m","context_window":100,"api_key":"private-payload-token"}]}),
        json!({"models":[{"base_url":"https://example.invalid/v1","model":"m","context_window":100},{"base_url":"https://example.invalid/v1/","model":"m","context_window":200}]}),
    ] {
        let r = tool(&c, "config.set", json!({"section":"models","document":doc}));
        assert!(!r.ok);
        assert!(!r.text.contains("private-payload-token"));
        assert!(!home.0.join("models.json").exists());
    }
}
#[test]
fn editable_catalog_hot_updates_and_reset_preserve_other_models() {
    let home = Home::new();
    let path = home.0.join("config.toml");
    fs::write(
        &path,
        "[model]\nprovider='fake'\nbase_url='https://example.invalid/v1'\nmodel='m1'\n",
    )
    .unwrap();
    let config = AgentConfig::load(Some(&path)).unwrap();
    model_catalog::set_window(&config.model, 123456).unwrap();
    assert_eq!(
        model_capabilities::resolve(&config.model).context_window,
        123456
    );
    let mut other = config.model.clone();
    other.model = "m2".into();
    model_catalog::set_window(&other, 234567).unwrap();
    model_catalog::set_window(&config.model, 345678).unwrap();
    assert_eq!(
        model_capabilities::resolve(&config.model).context_window,
        345678
    );
    assert_eq!(model_capabilities::resolve(&other).context_window, 234567);
    model_catalog::set_window(&config.model, 0).unwrap();
    assert_eq!(
        model_capabilities::resolve(&config.model).source,
        "fallback"
    );
    assert_eq!(model_capabilities::resolve(&other).context_window, 234567);
    fs::write(&config.model.catalog_path, "{bad").unwrap();
    assert!(AgentConfig::load(Some(&path)).is_err());
}
