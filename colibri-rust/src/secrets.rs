use crate::config::AgentConfig;
use serde_json::Value;

const MASK: &str = "<redacted>";

fn collect(value: &Value, secrets: &mut Vec<String>, sensitive: bool) {
    match value {
        Value::Object(entries) => {
            for (key, value) in entries {
                let field = key.rsplit('.').next().unwrap_or(key).to_ascii_lowercase();
                let hidden = matches!(
                    field.as_str(),
                    "headers"
                        | "authorization"
                        | "token"
                        | "api_key"
                        | "password"
                        | "secret"
                        | "access_token"
                        | "refresh_token"
                ) || field.ends_with("_key")
                    || field.ends_with("_token")
                    || field.ends_with("_secret");
                collect(value, secrets, sensitive || hidden);
            }
        }
        Value::Array(values) => {
            for item in values {
                collect(item, secrets, sensitive);
            }
        }
        Value::String(value) if sensitive && !value.trim().is_empty() => {
            secrets.push(value.clone());
            if let Some((scheme, secret)) = value.split_once(' ') {
                if scheme.eq_ignore_ascii_case("bearer") || scheme.eq_ignore_ascii_case("basic") {
                    if !secret.is_empty() {
                        secrets.push(secret.to_owned());
                    }
                }
            }
        }
        _ => {}
    }
}

fn replace(text: &mut String, mut secrets: Vec<String>) {
    let escaped: Vec<_> = secrets
        .iter()
        .filter_map(|secret| {
            let encoded = serde_json::to_string(secret).ok()?;
            let value = &encoded[1..encoded.len() - 1];
            (value != secret).then(|| value.to_owned())
        })
        .collect();
    secrets.extend(escaped);
    secrets.sort_unstable_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
    secrets.dedup();
    for secret in secrets {
        if secret != MASK && !secret.trim().is_empty() && text.contains(&secret) {
            *text = text.replace(&secret, MASK);
        }
    }
}

pub(crate) fn values(config: &AgentConfig) -> Vec<String> {
    let mut secrets: Vec<String> = [
        &config.model.api_key,
        &config.vision.api_key,
        &config.channels_weixin.token,
    ]
    .into_iter()
    .cloned()
    .collect();
    if let Ok(key) = std::env::var("COLIBRI_API_KEY") {
        secrets.push(key);
    }
    collect(&config.mcp_servers, &mut secrets, false);
    secrets.retain(|v| !v.is_empty());
    secrets.sort_by_key(|v| std::cmp::Reverse(v.len()));
    secrets.dedup();
    secrets
}

pub(crate) fn redact_tool_output(config: &AgentConfig, text: &mut String) {
    replace(text, values(config));
}

pub(crate) fn redact_config_content(text: &mut String) {
    let value: Option<Value> = serde_json::from_str(text).ok().or_else(|| {
        text.parse::<toml::Value>()
            .ok()
            .and_then(|table| serde_json::to_value(table).ok())
    });
    let Some(value) = value else {
        return;
    };
    let mut secrets = Vec::new();
    collect(&value, &mut secrets, false);
    replace(text, secrets);
}

/// Shared pipe/file redactor. Matches span arbitrary read boundaries.
pub(crate) struct StreamRedactor {
    secrets: Vec<Vec<u8>>,
    pending: Vec<u8>,
}
impl StreamRedactor {
    pub(crate) fn new(mut values: Vec<String>) -> Self {
        for v in values.clone() {
            if let Ok(s) = serde_json::to_string(&v) {
                values.push(s[1..s.len() - 1].to_string());
            }
        }
        values.retain(|v| !v.is_empty() && v != MASK);
        values.sort_by_key(|v| std::cmp::Reverse(v.len()));
        values.dedup();
        Self {
            secrets: values.into_iter().map(String::into_bytes).collect(),
            pending: Vec::new(),
        }
    }
    pub(crate) fn feed(&mut self, bytes: &[u8], eof: bool) -> Vec<u8> {
        self.pending.extend_from_slice(bytes);
        let guard = self.secrets.iter().map(Vec::len).max().unwrap_or(1);
        let mut safe = Vec::new();
        let mut pos = 0;
        while pos < self.pending.len() && (eof || self.pending.len() - pos >= guard) {
            if let Some(secret) = self
                .secrets
                .iter()
                .find(|s| self.pending[pos..].starts_with(s))
            {
                safe.extend_from_slice(MASK.as_bytes());
                pos += secret.len();
            } else {
                safe.push(self.pending[pos]);
                pos += 1;
            }
        }
        self.pending.drain(..pos);
        safe
    }
}
