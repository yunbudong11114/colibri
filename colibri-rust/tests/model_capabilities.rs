use colibri_rust::config::{AgentConfig, ModelConfig};
use colibri_rust::model_capabilities::resolve;

fn model(base: &str, name: &str) -> ModelConfig {
    let mut config = AgentConfig::default().model;
    config.provider = "openai_compatible".into();
    config.base_url = base.into();
    config.model = name.into();
    config
}

#[test]
fn official_models_resolve_and_change_without_a_window_setting() {
    let mut config = model("https://api.deepseek.com/v1", "deepseek-flash");
    assert_eq!(resolve(&config).context_window, 1_048_576);
    assert_eq!(resolve(&config).source, "catalog");
    config.base_url = "https://api.openai.com/v1".into();
    config.model = "gpt-4o".into();
    assert_eq!(resolve(&config).context_window, 128_000);
    config.model = "gpt-4.1".into();
    assert_eq!(resolve(&config).context_window, 1_047_576);
    config.model = "gpt-5.5".into();
    assert_eq!(resolve(&config).context_window, 1_050_000);
}

#[test]
fn custom_and_lookalike_origins_have_conservative_defaults() {
    for base in [
        "https://api.deepseek.com.example/v1",
        "http://localhost:8000/v1",
    ] {
        let limits = resolve(&model(base, "deepseek-flash"));
        assert_eq!(limits.context_window, 65_536);
        assert_eq!(limits.source, "fallback");
    }
    assert_eq!(
        resolve(&model("https://api.deepseek.com", "custom")).source,
        "fallback"
    );
}

#[test]
fn editable_catalog_overrides_only_the_exact_endpoint_and_model() {
    let home = std::env::temp_dir().join(format!("colibri-catalog-test-{}", std::process::id()));
    std::fs::create_dir_all(&home).unwrap();
    let mut config = model("http://localhost:8000/v1", "local");
    config.catalog_path = home.join("models.json");
    colibri_rust::model_catalog::set_window(&config, 8192).unwrap();
    assert_eq!(resolve(&config).context_window, 8192);
    assert_eq!(resolve(&config).source, "model_config");
    config.base_url = "http://localhost:8000/v2".into();
    assert_eq!(resolve(&config).source, "fallback");
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn pressure_reserves_actual_output_and_remains_within_window() {
    let mut config = model("https://api.openai.com/v1", "gpt-4o");
    config.max_output_tokens = 100_000;
    let caps = resolve(&config);
    assert_eq!(caps.max_output_tokens, 16_384);
    assert!(caps.compaction_threshold() <= caps.context_window * 4 / 5);
    assert!(caps.compaction_threshold() + caps.max_output_tokens < caps.context_window);
}

#[test]
fn qwen_and_glm_official_presets_have_endpoint_specific_capacities() {
    for (base, name, window) in [
        (
            "https://dashscope.aliyuncs.com/compatible-mode/v1",
            "qwen-plus",
            1_000_000,
        ),
        ("https://open.bigmodel.cn/api/paas/v4", "glm-4.7", 200_000),
        (
            "https://open.bigmodel.cn/api/coding/paas/v4",
            "glm-4.7",
            200_000,
        ),
    ] {
        let caps = resolve(&model(base, name));
        assert_eq!(caps.context_window, window);
        assert_eq!(caps.source, "catalog");
        assert!(caps.compaction_threshold() < window);
    }
}

#[test]
fn mimo_capacities_follow_api_or_plan_endpoint_and_auto_keeps_fallback() {
    for base in [
        "https://api.xiaomimimo.com/v1",
        "https://token-plan-cn.xiaomimimo.com/v1",
        "https://token-plan-sgp.xiaomimimo.com/v1",
        "https://token-plan-ams.xiaomimimo.com/v1",
    ] {
        for name in ["mimo-v2.6-pro", "mimo-v2.6-flash"] {
            assert_eq!(resolve(&model(base, name)).context_window, 1_000_000);
            assert_eq!(resolve(&model(base, name)).source, "catalog");
        }
    }
    let caps = resolve(&model(
        "https://token-plan.cn-beijing.maas.aliyuncs.com/compatible-mode/v1",
        "auto",
    ));
    assert_eq!(caps.source, "fallback");
    assert_eq!(caps.context_window, 65_536);
}
