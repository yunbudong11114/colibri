//! Measured context usage for frontends; never estimates newly appended content.
use crate::{
    config::{AgentConfig, ModelConfig},
    model_capabilities::ModelCapabilities,
    model_history::ContextUsage,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
pub(crate) fn model_key(config: &ModelConfig) -> String {
    format!(
        "{:x}",
        Sha256::digest(
            format!(
                "{}\n{}\n{}",
                config.provider,
                config.base_url.trim_end_matches('/'),
                config.model
            )
            .as_bytes()
        )
    )
}
pub(crate) fn snapshot(
    config: &AgentConfig,
    caps: ModelCapabilities,
    usage: Option<&ContextUsage>,
) -> Value {
    let key = model_key(&config.model);
    let budget = if config.session.input_context_tokens > 0 {
        config.session.input_context_tokens
    } else {
        caps.context_window
    };
    let budget = if caps.source == "fallback" {
        budget
    } else {
        budget.min(caps.context_window)
    };
    let used = usage.filter(|u| u.model_key == key).map(|u| u.total_tokens);
    json!({"model_key":key,"used_tokens":used,"budget_tokens":budget,"measured":used.is_some()})
}
