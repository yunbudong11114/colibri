use std::collections::{BTreeMap, BTreeSet};
use std::thread;
use std::time::Duration;

use crate::config::ModelConfig;
use crate::http::request_json;
use crate::messages::{Message, ModelLimits, ModelResponse, ModelUsage, ToolCall};
use crate::time_context::user_text_without_time_context;

const API_TOOL_NAME_MAX_LENGTH: usize = 64;

pub trait ModelClient: Send {
    fn invalidate_capabilities(&mut self, _home: &std::path::Path) {}

    fn capabilities(
        &mut self,
        _home: &std::path::Path,
    ) -> Option<crate::model_capabilities::ModelCapabilities> {
        None
    }

    fn complete(
        &mut self,
        messages: &[Message],
        tools: &[serde_json::Value],
        system: &str,
        limits: &ModelLimits,
    ) -> Result<ModelResponse, String>;

    fn complete_image(
        &mut self,
        prompt: &str,
        image_data_url: &str,
        limits: &ModelLimits,
    ) -> Result<ModelResponse, String> {
        let _ = (prompt, image_data_url, limits);
        Err("Vision model is unavailable".to_string())
    }
}

pub struct FakeModel;

impl FakeModel {
    pub fn new() -> Self {
        Self
    }
}

impl ModelClient for FakeModel {
    fn complete(
        &mut self,
        messages: &[Message],
        _tools: &[serde_json::Value],
        _system: &str,
        _limits: &ModelLimits,
    ) -> Result<ModelResponse, String> {
        // Runtime snapshots are context, not a new task. Scripted responses only
        // consume tool results belonging to the current actual user turn.
        let user_index = messages.iter().rposition(|message| {
            message.role == "user"
                && !message
                    .content
                    .starts_with("<system-reminder>\nCurrent runtime context.")
        });
        let turn = user_index
            .map(|index| &messages[index..])
            .unwrap_or(messages);
        if let Some(tool_message) = turn.iter().rev().find(|message| message.role == "tool") {
            return Ok(ModelResponse {
                text: format!("final: {}", tool_message.content),
                tool_calls: Vec::new(),
                ..ModelResponse::default()
            });
        }
        let user_text = user_index
            .map(|index| messages[index].content.as_str())
            .unwrap_or("");
        let user_text = user_text_without_time_context(user_text);
        if let Some(call) = scripted_tool_call(user_text) {
            return Ok(ModelResponse {
                text: String::new(),
                tool_calls: vec![call],
                ..ModelResponse::default()
            });
        }
        Ok(ModelResponse {
            text: format!("fake: {}", user_text),
            tool_calls: Vec::new(),
            ..ModelResponse::default()
        })
    }

    fn complete_image(
        &mut self,
        prompt: &str,
        _image_data_url: &str,
        _limits: &ModelLimits,
    ) -> Result<ModelResponse, String> {
        Ok(ModelResponse {
            text: format!("fake image: {}", prompt),
            tool_calls: Vec::new(),
            ..ModelResponse::default()
        })
    }
}

pub struct OpenAiCompatibleModel {
    config: ModelConfig,
}

impl OpenAiCompatibleModel {
    pub fn from_config(config: &ModelConfig) -> Result<Self, String> {
        let mut cloned = config.clone();
        if cloned.api_key.is_empty() {
            cloned.api_key = std::env::var("COLIBRI_API_KEY").unwrap_or_default();
        }
        if cloned.api_key.is_empty() {
            return Err("model.api_key or COLIBRI_API_KEY is required".to_string());
        }
        Ok(Self { config: cloned })
    }

    fn request_with_retry(
        &self,
        url: &str,
        payload: &str,
        timeout_seconds: u64,
    ) -> Result<String, String> {
        let payload = provider_payload(&self.config, payload)?;
        for attempt in 0..=self.config.max_retries {
            if crate::cancellation::cancelled() {
                return Err("operation_cancelled".into());
            }
            let headers = if self.config.api_key.is_empty() {
                Vec::new()
            } else {
                provider_headers(&self.config)
            };
            let result = request_json("POST", url, &headers, Some(&payload), timeout_seconds);
            if crate::cancellation::cancelled() {
                return Err("operation_cancelled".into());
            }
            let failure = match result {
                Ok(response) if response.status.is_none_or(|status| status < 400) => {
                    return Ok(response.body);
                }
                Ok(response) => {
                    let status = response.status.unwrap_or(500);
                    model_failure_for_status(
                        status,
                        format!("model request failed: {}", response.body),
                    )
                }
                Err(error) => model_failure_for_transport(error),
            };
            if !failure.retryable || attempt >= self.config.max_retries {
                return Err(failure.encoded());
            }
            let delay_ms = retry_delay_ms(self.config.retry_backoff_ms, attempt);
            if delay_ms > 0 {
                let until = std::time::Instant::now() + Duration::from_millis(delay_ms);
                while std::time::Instant::now() < until {
                    if crate::cancellation::cancelled() {
                        return Err("operation_cancelled".into());
                    }
                    thread::sleep(
                        until
                            .saturating_duration_since(std::time::Instant::now())
                            .min(Duration::from_millis(25)),
                    );
                }
            }
        }
        Err("model_error:invalid_response:unreachable".to_string())
    }
}

fn retry_delay_ms(base_ms: u64, retry_index: usize) -> u64 {
    base_ms.saturating_mul(1u64.checked_shl(retry_index as u32).unwrap_or(u64::MAX))
}

impl ModelClient for OpenAiCompatibleModel {
    fn invalidate_capabilities(&mut self, home: &std::path::Path) {
        #[cfg(unix)]
        crate::model_metadata::invalidate(&self.config, home);
    }

    fn capabilities(
        &mut self,
        home: &std::path::Path,
    ) -> Option<crate::model_capabilities::ModelCapabilities> {
        #[cfg(unix)]
        return Some(crate::model_metadata::resolve_online(&self.config, home));
        #[cfg(not(unix))]
        Some(crate::model_capabilities::resolve(&self.config))
    }

    fn complete(
        &mut self,
        messages: &[Message],
        tools: &[serde_json::Value],
        system: &str,
        limits: &ModelLimits,
    ) -> Result<ModelResponse, String> {
        let tool_names = ToolNameMap::build(tools, messages);
        let payload = chat_payload(
            &self.config.model,
            system,
            messages,
            tools,
            limits.max_output_tokens,
            &tool_names,
        );
        let url = format!(
            "{}/chat/completions",
            self.config.base_url.trim_end_matches('/')
        );
        let body = self.request_with_retry(&url, &payload, limits.timeout_seconds)?;
        parse_chat_response(&body, &tool_names)
    }

    fn complete_image(
        &mut self,
        prompt: &str,
        image_data_url: &str,
        limits: &ModelLimits,
    ) -> Result<ModelResponse, String> {
        let payload = image_payload(
            &self.config.model,
            prompt,
            image_data_url,
            limits.max_output_tokens,
        );
        let url = format!(
            "{}/chat/completions",
            self.config.base_url.trim_end_matches('/')
        );
        let body = self.request_with_retry(&url, &payload, limits.timeout_seconds)?;
        parse_chat_response(&body, &ToolNameMap::default())
    }
}

struct ModelFailure {
    category: &'static str,
    message: String,
    retryable: bool,
}

impl ModelFailure {
    fn encoded(self) -> String {
        format!("model_error:{}:{}", self.category, self.message)
    }
}

fn model_failure_for_status(status: u16, message: String) -> ModelFailure {
    let (category, retryable) = match status {
        400 | 413 if is_context_overflow(&message) => ("context_overflow", false),
        408 => ("timeout", true),
        429 => ("rate_limit", true),
        500..=599 => ("server_error", true),
        _ => ("client_error", false),
    };
    ModelFailure {
        category,
        message,
        retryable,
    }
}

fn model_failure_for_transport(message: String) -> ModelFailure {
    let lower = message.to_ascii_lowercase();
    let category = if lower.contains("timed out") || lower.contains("timeout") {
        "timeout"
    } else {
        "transient_network"
    };
    ModelFailure {
        category,
        message,
        retryable: true,
    }
}

fn provider_kind(url: &url::Url) -> Option<&'static str> {
    match url.host_str()? {
        "dashscope.aliyuncs.com" | "dashscope-intl.aliyuncs.com" | "dashscope-us.aliyuncs.com" => {
            Some("qwen")
        }
        host if host.ends_with(".maas.aliyuncs.com") => Some("qwen"),
        "open.bigmodel.cn" => Some("glm"),
        "api.xiaomimimo.com"
        | "token-plan-cn.xiaomimimo.com"
        | "token-plan-sgp.xiaomimimo.com"
        | "token-plan-ams.xiaomimimo.com" => Some("mimo"),
        _ => None,
    }
}

pub(crate) fn model_key_required(url: &url::Url) -> bool {
    provider_kind(url).is_some()
        || matches!(
            url.host_str(),
            Some("api.openai.com" | "api.deepseek.com" | "openrouter.ai")
        )
}

fn provider_payload(config: &ModelConfig, payload: &str) -> Result<String, String> {
    let kind = url::Url::parse(&config.base_url)
        .ok()
        .and_then(|url| provider_kind(&url));
    let Some(kind) = kind else {
        return Ok(payload.to_string());
    };
    let mut value: serde_json::Value = serde_json::from_str(payload).map_err(|e| e.to_string())?;
    if let Some(tokens) = value
        .as_object_mut()
        .filter(|_| kind != "mimo")
        .and_then(|v| v.remove("max_completion_tokens"))
    {
        value["max_tokens"] = tokens;
    }
    if kind == "qwen" && (config.model == "qwen-plus" || config.model.starts_with("qwen-plus-")) {
        value["enable_thinking"] = serde_json::json!(false);
    }
    if kind == "glm" && config.model.eq_ignore_ascii_case("glm-4.7") {
        value["thinking"] = serde_json::json!({"type":"disabled"});
    }
    if kind == "mimo"
        && matches!(
            config.model.as_str(),
            "mimo-v2.6-pro" | "mimo-v2.6-flash" | "mimo-v2.6-pro-ultraspeed"
        )
    {
        value["thinking"] = serde_json::json!({"type":"disabled"});
    }
    serde_json::to_string(&value).map_err(|e| e.to_string())
}

fn provider_headers(config: &ModelConfig) -> Vec<(&'static str, String)> {
    let mimo = url::Url::parse(&config.base_url)
        .ok()
        .and_then(|url| provider_kind(&url))
        == Some("mimo");
    if mimo {
        vec![("api-key", config.api_key.clone())]
    } else {
        vec![("Authorization", format!("Bearer {}", config.api_key))]
    }
}

pub fn build_model(config: &ModelConfig) -> Result<Box<dyn ModelClient>, String> {
    build_model_for_path(config, &crate::config::default_config_path())
}

pub fn build_model_for_path(
    config: &ModelConfig,
    path: &std::path::Path,
) -> Result<Box<dyn ModelClient>, String> {
    construct_model(config).map_err(|error| {
        let path_text = path.to_string_lossy();
        let quoted = shell_words::quote(&path_text);
        format!("未配置 AI 模型。\n原因：{error}\n配置文件：{}\n请运行：colibri --config {quoted} configure\n按提示逐步填写 API 地址、模型 ID 和密钥。",path.display())
    })
}

fn construct_model(config: &ModelConfig) -> Result<Box<dyn ModelClient>, String> {
    match config.provider.as_str() {
        "fake" => Ok(Box::new(FakeModel::new())),
        "openai_compatible" => {
            let url = crate::http::http_endpoint(&config.base_url)?;
            if config.model.trim().is_empty() {
                return Err("model.model is required".into());
            }
            if model_key_required(&url) {
                return Ok(Box::new(OpenAiCompatibleModel::from_config(config)?));
            }
            let mut config = config.clone();
            if config.api_key.is_empty() {
                config.api_key = std::env::var("COLIBRI_API_KEY").unwrap_or_default();
            }
            Ok(Box::new(OpenAiCompatibleModel { config }))
        }
        other => Err(format!("Unsupported model provider: {}", other)),
    }
}

fn scripted_tool_call(text: &str) -> Option<ToolCall> {
    let rest = text.strip_prefix("tool:")?;
    let (name, args) = rest.split_once(' ').unwrap_or((rest, "{}"));
    let arguments = serde_json::from_str::<serde_json::Value>(args)
        .ok()?
        .as_object()
        .cloned()?;
    Some(ToolCall {
        id: "call_1".to_string(),
        name: name.trim().to_string(),
        arguments,
    })
}

fn chat_payload(
    model: &str,
    system: &str,
    messages: &[Message],
    tools: &[serde_json::Value],
    max_tokens: usize,
    tool_names: &ToolNameMap,
) -> String {
    let mut api_messages = Vec::new();
    if !system.is_empty() {
        api_messages.push(serde_json::json!({"role": "system", "content": system}));
    }
    for message in messages {
        api_messages.push(api_message(message, tool_names));
    }
    let mut payload = serde_json::json!({
        "model": model,
        "messages": api_messages,
        "max_completion_tokens": max_tokens,
    });
    if !tools.is_empty() {
        payload["tools"] = serde_json::Value::Array(tool_names.encode_tools(tools));
    }
    serde_json::to_string(&payload).unwrap_or_else(|_| "{}".to_string())
}

fn image_payload(model: &str, prompt: &str, image_data_url: &str, max_tokens: usize) -> String {
    let payload = serde_json::json!({
        "model": model,
        "messages": [
            {
                "role": "user",
                "content": [
                    {"type": "text", "text": prompt},
                    {"type": "image_url", "image_url": {"url": image_data_url}},
                ],
            }
        ],
        "max_completion_tokens": max_tokens,
    });
    serde_json::to_string(&payload).unwrap_or_else(|_| "{}".to_string())
}

fn api_message(message: &Message, tool_names: &ToolNameMap) -> serde_json::Value {
    let mut value = serde_json::json!({
        "role": message.role,
        "content": message.content,
    });
    if let Some(tool_call_id) = &message.tool_call_id {
        value["tool_call_id"] = serde_json::json!(tool_call_id);
    }
    if !message.tool_calls.is_empty() {
        value["tool_calls"] = serde_json::Value::Array(
            message
                .tool_calls
                .iter()
                .map(|call| {
                    serde_json::json!({
                        "id": call.id,
                        "type": "function",
                        "function": {
                            "name": tool_names.encode(&call.name),
                            "arguments": serde_json::to_string(&call.arguments).unwrap_or_else(|_| "{}".to_string())
                        }
                    })
                })
                .collect(),
        );
    }
    value
}

fn parse_chat_response(body: &str, tool_names: &ToolNameMap) -> Result<ModelResponse, String> {
    let data: serde_json::Value = serde_json::from_str(body).map_err(|error| {
        format!(
            "model_error:invalid_response:Model response was not valid JSON: {}",
            error
        )
    })?;
    let choice = data
        .get("choices")
        .and_then(|choices| choices.as_array())
        .and_then(|choices| choices.first())
        .ok_or_else(|| "model_error:invalid_response:Model response missing choices".to_string())?;
    let message = choice
        .get("message")
        .ok_or_else(|| "model_error:invalid_response:Model response missing choices".to_string())?;
    let text = message
        .get("content")
        .and_then(|value| value.as_str())
        .unwrap_or("")
        .to_string();
    let tool_calls = message
        .get("tool_calls")
        .and_then(|value| value.as_array())
        .map(|items| {
            items
                .iter()
                .map(|item| parse_tool_call(item, tool_names))
                .collect()
        })
        .unwrap_or_else(Vec::new);
    let stop_reason = choice
        .get("finish_reason")
        .and_then(|value| value.as_str())
        .map(str::to_string);
    Ok(ModelResponse {
        text,
        tool_calls,
        stop_reason,
        usage: parse_usage(data.get("usage")),
    })
}

fn parse_usage(value: Option<&serde_json::Value>) -> Option<ModelUsage> {
    let usage = value?.as_object()?;
    let prompt_details = usage
        .get("prompt_tokens_details")
        .and_then(|value| value.as_object());
    let input_details = usage
        .get("input_tokens_details")
        .and_then(|value| value.as_object());
    let cache_read = first_nonnegative_usize([
        usage.get("prompt_cache_hit_tokens"),
        prompt_details.and_then(|details| details.get("cached_tokens")),
        input_details.and_then(|details| details.get("cached_tokens")),
        usage.get("cache_read_input_tokens"),
        usage.get("cache_read_tokens"),
        usage.get("cached_tokens"),
    ]);
    let cache_write = first_nonnegative_usize([
        prompt_details.and_then(|details| details.get("cache_write_tokens")),
        input_details.and_then(|details| details.get("cache_write_tokens")),
        usage.get("cache_creation_input_tokens"),
        usage.get("cache_write_input_tokens"),
        usage.get("cache_write_tokens"),
    ]);
    let prompt_tokens =
        first_nonnegative_usize([usage.get("prompt_tokens"), usage.get("input_tokens")]);
    let output_tokens =
        first_nonnegative_usize([usage.get("completion_tokens"), usage.get("output_tokens")]);
    let total_tokens = first_nonnegative_usize([usage.get("total_tokens")]);
    if prompt_tokens.is_none()
        && output_tokens.is_none()
        && total_tokens.is_none()
        && cache_read.is_none()
        && cache_write.is_none()
    {
        return None;
    }
    let cache_read_tokens = cache_read.unwrap_or(0);
    let cache_write_tokens = cache_write.unwrap_or(0);
    let input_tokens = prompt_tokens
        .unwrap_or(0)
        .saturating_sub(cache_read_tokens)
        .saturating_sub(cache_write_tokens);
    let output_tokens = output_tokens.unwrap_or(0);
    Some(ModelUsage {
        input_tokens,
        output_tokens,
        cache_read_tokens,
        cache_write_tokens,
        total_tokens: total_tokens
            .unwrap_or(input_tokens + output_tokens + cache_read_tokens + cache_write_tokens),
    })
}

fn first_nonnegative_usize<const N: usize>(
    values: [Option<&serde_json::Value>; N],
) -> Option<usize> {
    values.into_iter().flatten().find_map(|value| {
        value
            .as_u64()
            .and_then(|number| usize::try_from(number).ok())
    })
}

fn is_context_overflow(message: &str) -> bool {
    let lower = message.to_ascii_lowercase();
    [
        "context_length_exceeded",
        "context length",
        "maximum context",
        "too many tokens",
    ]
    .iter()
    .any(|signal| lower.contains(signal))
        || (lower.contains("input token") && (lower.contains("exceed") || lower.contains("limit")))
}

fn parse_tool_call(value: &serde_json::Value, tool_names: &ToolNameMap) -> ToolCall {
    let function = value.get("function").unwrap_or(&serde_json::Value::Null);
    let raw_arguments = function
        .get("arguments")
        .and_then(|value| value.as_str())
        .unwrap_or("{}");
    let arguments = serde_json::from_str::<serde_json::Value>(raw_arguments)
        .ok()
        .and_then(|value| value.as_object().cloned())
        .unwrap_or_else(|| {
            let mut fallback = serde_json::Map::new();
            fallback.insert(
                "raw".to_string(),
                serde_json::Value::String(raw_arguments.to_string()),
            );
            fallback
        });
    ToolCall {
        id: value
            .get("id")
            .and_then(|value| value.as_str())
            .unwrap_or("")
            .to_string(),
        name: tool_names.decode(
            function
                .get("name")
                .and_then(|value| value.as_str())
                .unwrap_or(""),
        ),
        arguments,
    }
}

#[derive(Default)]
struct ToolNameMap {
    internal_to_api: BTreeMap<String, String>,
    api_to_internal: BTreeMap<String, String>,
}

impl ToolNameMap {
    fn build(tools: &[serde_json::Value], messages: &[Message]) -> Self {
        let mut names = BTreeSet::new();
        for tool in tools {
            if let Some(name) = tool
                .get("function")
                .and_then(|function| function.get("name"))
                .and_then(|name| name.as_str())
            {
                names.insert(name.to_string());
            }
        }
        for message in messages {
            for call in &message.tool_calls {
                if !call.name.is_empty() {
                    names.insert(call.name.clone());
                }
            }
        }

        let mut internal_to_api = BTreeMap::new();
        let mut used = BTreeSet::new();
        for name in names.iter().filter(|name| is_legal_api_tool_name(name)) {
            internal_to_api.insert(name.clone(), name.clone());
            used.insert(name.clone());
        }
        for name in names.iter().filter(|name| !is_legal_api_tool_name(name)) {
            let api_name = unique_api_tool_name(name, &used);
            internal_to_api.insert(name.clone(), api_name.clone());
            used.insert(api_name);
        }
        let api_to_internal = internal_to_api
            .iter()
            .map(|(internal, api)| (api.clone(), internal.clone()))
            .collect();
        Self {
            internal_to_api,
            api_to_internal,
        }
    }

    fn encode(&self, name: &str) -> String {
        self.internal_to_api
            .get(name)
            .cloned()
            .unwrap_or_else(|| name.to_string())
    }

    fn decode(&self, name: &str) -> String {
        self.api_to_internal
            .get(name)
            .cloned()
            .unwrap_or_else(|| name.to_string())
    }

    fn encode_tools(&self, tools: &[serde_json::Value]) -> Vec<serde_json::Value> {
        tools
            .iter()
            .map(|tool| {
                let mut encoded = tool.clone();
                if let Some(function) = encoded
                    .get_mut("function")
                    .and_then(|function| function.as_object_mut())
                {
                    let name = function
                        .get("name")
                        .and_then(|name| name.as_str())
                        .map(str::to_string);
                    if let Some(name) = name {
                        function.insert(
                            "name".to_string(),
                            serde_json::Value::String(self.encode(&name)),
                        );
                    }
                }
                encoded
            })
            .collect()
    }
}

fn is_legal_api_tool_name(name: &str) -> bool {
    if name.len() > API_TOOL_NAME_MAX_LENGTH {
        return false;
    }
    let mut bytes = name.bytes();
    bytes
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic())
        && bytes.all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

fn unique_api_tool_name(name: &str, used: &BTreeSet<String>) -> String {
    let mut candidate = String::new();
    let mut previous_was_invalid = false;
    for character in name.chars() {
        if character.is_ascii_alphanumeric() || matches!(character, '_' | '-') {
            candidate.push(character);
            previous_was_invalid = false;
        } else if !previous_was_invalid {
            candidate.push('_');
            previous_was_invalid = true;
        }
    }
    if !candidate
        .as_bytes()
        .first()
        .is_some_and(u8::is_ascii_alphabetic)
    {
        candidate.insert_str(0, "tool_");
    }
    candidate.truncate(API_TOOL_NAME_MAX_LENGTH);
    if !used.contains(&candidate) {
        return candidate;
    }

    let digest = format!("{:x}", md5::compute(name.as_bytes()));
    let digest = &digest[..12];
    for attempt in 0..=used.len() {
        let suffix = if attempt == 0 {
            format!("_{}", digest)
        } else {
            format!("_{}_{}", digest, attempt)
        };
        let prefix_length = API_TOOL_NAME_MAX_LENGTH.saturating_sub(suffix.len());
        let alias = format!(
            "{}{}",
            &candidate[..candidate.len().min(prefix_length)],
            suffix
        );
        if alias.len() <= API_TOOL_NAME_MAX_LENGTH && !used.contains(&alias) {
            return alias;
        }
    }
    unreachable!("finite tool names must have an available protocol alias")
}

#[cfg(test)]
mod tests {
    use super::{model_key_required, provider_payload, retry_delay_ms};

    #[test]
    fn qwen_glm_requests_use_documented_limits_and_non_thinking_defaults() {
        for (base, model, flag) in [
            (
                "https://dashscope.aliyuncs.com/compatible-mode/v1",
                "qwen-plus",
                "enable_thinking",
            ),
            (
                "https://workspace.cn-beijing.maas.aliyuncs.com/compatible-mode/v1",
                "qwen-plus",
                "enable_thinking",
            ),
            (
                "https://open.bigmodel.cn/api/paas/v4",
                "glm-4.7",
                "thinking",
            ),
            (
                "https://open.bigmodel.cn/api/coding/paas/v4",
                "glm-4.7",
                "thinking",
            ),
        ] {
            let mut config = crate::config::AgentConfig::default().model;
            config.base_url = base.into();
            config.model = model.into();
            assert!(model_key_required(&url::Url::parse(base).unwrap()));
            let tools = serde_json::json!([{"type":"function","function":{"name":"shell_run"}}]);
            let original = serde_json::json!({"max_completion_tokens":8192,"tools":tools,"messages":[{"role":"tool","tool_call_id":"call1","content":"done"}]});
            let result: serde_json::Value =
                serde_json::from_str(&provider_payload(&config, &original.to_string()).unwrap())
                    .unwrap();
            assert_eq!(result["max_tokens"], 8192);
            assert!(result.get("max_completion_tokens").is_none());
            assert_eq!(result["tools"], original["tools"]);
            assert_eq!(result["messages"], original["messages"]);
            if flag == "thinking" {
                assert_eq!(result[flag]["type"], "disabled");
            } else {
                assert_eq!(result[flag], false);
            }
            config.model = "future-model".into();
            let result: serde_json::Value =
                serde_json::from_str(&provider_payload(&config, &original.to_string()).unwrap())
                    .unwrap();
            assert!(result.get(flag).is_none());
        }
    }

    #[test]
    fn mimo_preserves_completion_token_parameter_and_uses_its_auth_header() {
        for base in [
            "https://api.xiaomimimo.com/v1",
            "https://token-plan-cn.xiaomimimo.com/v1",
            "https://token-plan-sgp.xiaomimimo.com/v1",
            "https://token-plan-ams.xiaomimimo.com/v1",
        ] {
            let mut config = crate::config::AgentConfig::default().model;
            config.base_url = base.into();
            config.model = "mimo-v2.6-pro".into();
            config.api_key = "fixture-key".into();
            assert!(model_key_required(&url::Url::parse(base).unwrap()));
            assert_eq!(
                super::provider_headers(&config),
                vec![("api-key", "fixture-key".to_string())]
            );
            let result:serde_json::Value=serde_json::from_str(&provider_payload(&config,r#"{"max_completion_tokens":4096,"messages":[{"role":"user","content":"test"}]}"#).unwrap()).unwrap();
            assert_eq!(result["max_completion_tokens"], 4096);
            assert!(result.get("max_tokens").is_none());
            assert_eq!(result["thinking"]["type"], "disabled");
        }
        let mut config = crate::config::AgentConfig::default().model;
        config.base_url = "https://api.xiaomimimo.com.example/v1".into();
        config.api_key = "fixture-key".into();
        assert!(!model_key_required(
            &url::Url::parse(&config.base_url).unwrap()
        ));
        assert_eq!(
            super::provider_headers(&config),
            vec![("Authorization", "Bearer fixture-key".to_string())]
        );
    }

    #[test]
    fn unrelated_and_lookalike_endpoints_keep_original_payload() {
        let payload = r#"{"max_completion_tokens":10}"#;
        for base in [
            "https://api.openai.com/v1",
            "https://open.bigmodel.cn.example/v1",
            "https://dashscope.aliyuncs.com.example/v1",
            "http://localhost:8000/v1",
        ] {
            let mut config = crate::config::AgentConfig::default().model;
            config.base_url = base.into();
            config.model = "qwen-plus".into();
            assert_eq!(provider_payload(&config, payload).unwrap(), payload);
        }
    }

    #[test]
    fn retry_delay_uses_deterministic_exponential_backoff() {
        assert_eq!(retry_delay_ms(500, 0), 500);
        assert_eq!(retry_delay_ms(500, 1), 1000);
        assert_eq!(retry_delay_ms(500, 2), 2000);
        assert_eq!(retry_delay_ms(0, 4), 0);
    }
}

pub fn escape_json(value: &str) -> String {
    value
        .chars()
        .flat_map(|ch| match ch {
            '"' => "\\\"".chars().collect::<Vec<_>>(),
            '\\' => "\\\\".chars().collect::<Vec<_>>(),
            '\n' => "\\n".chars().collect::<Vec<_>>(),
            '\r' => "\\r".chars().collect::<Vec<_>>(),
            '\t' => "\\t".chars().collect::<Vec<_>>(),
            other => vec![other],
        })
        .collect()
}

pub fn map_to_json(map: &BTreeMap<String, String>) -> String {
    let entries = map
        .iter()
        .map(|(key, value)| format!("\"{}\":\"{}\"", escape_json(key), escape_json(value)))
        .collect::<Vec<_>>();
    format!("{{{}}}", entries.join(","))
}
