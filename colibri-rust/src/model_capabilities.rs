use crate::config::ModelConfig;

#[derive(Clone, Copy, Debug)]
pub struct ModelCapabilities {
    pub context_window: usize,
    pub max_output_tokens: usize,
    pub source: &'static str,
}

impl ModelCapabilities {
    pub fn compaction_threshold(self) -> usize {
        let remaining = self.context_window.saturating_sub(self.max_output_tokens);
        let headroom = (self.context_window / 20).clamp(1, 8192);
        (self.context_window.saturating_mul(4) / 5)
            .min(remaining.saturating_sub(headroom))
            .max(1)
    }
}

pub fn resolve(config: &ModelConfig) -> ModelCapabilities {
    let custom = crate::model_catalog::configured(config);
    let source = if custom.is_some() {
        "model_config"
    } else {
        "catalog"
    };
    let known = custom.or_else(|| crate::model_catalog::bundled(config));
    let source = if known.is_some() { source } else { "fallback" };
    apply(
        config,
        known.map(|e| (Some(e.context_window), e.max_output_tokens)),
        source,
    )
}

pub(crate) fn apply(
    config: &ModelConfig,
    advertised: Option<(Option<usize>, Option<usize>)>,
    source: &'static str,
) -> ModelCapabilities {
    let known_window = advertised.and_then(|(window, _)| window);
    let context_window = known_window.unwrap_or(crate::model_catalog::DEFAULT_CONTEXT_TOKENS);
    let output_limit = advertised.and_then(|(_, output)| output).unwrap_or(16_384);
    ModelCapabilities {
        context_window,
        max_output_tokens: config
            .max_output_tokens
            .min(output_limit)
            .min((context_window / 2).max(1))
            .max(1),
        source,
    }
}
