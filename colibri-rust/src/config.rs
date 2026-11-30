use std::path::{Path, PathBuf};

pub const DEFAULT_USER_CONFIG: &str = "~/.colibri/config.toml";

#[derive(Clone, Debug)]
pub struct ModelConfig {
    pub provider: String,
    pub base_url: String,
    pub model: String,
    pub api_key: String,
    pub timeout_seconds: u64,
    pub max_output_tokens: usize,
    pub catalog_path: PathBuf,
    pub max_retries: usize,
    pub retry_backoff_ms: u64,
}

#[derive(Clone, Debug)]
pub struct VisionConfig {
    pub model: String,
    pub base_url: String,
    pub api_key: String,
    pub timeout_seconds: u64,
    pub max_image_bytes: usize,
}

#[derive(Clone, Debug)]
pub struct SessionConfig {
    pub input_context_tokens: usize,
    pub idle_exit_enabled: bool,
    pub idle_exit_seconds: u64,
    pub transcript: bool,
    pub restore_transcript: bool,
    pub transcript_retention_days: u64,
    pub transcript_max_total_bytes: usize,
}

#[derive(Clone, Debug)]
pub struct ToolsConfig {
    pub enabled: Vec<String>,
    pub max_result_chars: usize,
    pub max_shell_seconds: f64,
}

#[derive(Clone, Debug)]
pub struct SkillsConfig {
    pub dir: PathBuf,
    pub max_catalog: usize,
    pub max_catalog_chars: usize,
    pub max_instruction_chars: usize,
}

#[derive(Clone, Debug)]
pub struct ConsoleConfig {
    pub status: bool,
    pub plain_answer: bool,
}

#[derive(Clone, Debug)]
pub struct MemoryConfig {
    pub root: PathBuf,
    pub max_search_results: usize,
    pub enabled: bool,
    pub max_recall_chars: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HardwareDeviceConfig {
    pub name: String,
    pub path: PathBuf,
    pub transport: String,
    pub baud_rate: u32,
    pub capabilities: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct HardwareConfig {
    pub enabled: bool,
    pub discovery: String,
    pub operation_timeout_seconds: f64,
    pub max_transfer_bytes: usize,
    pub devices: Vec<HardwareDeviceConfig>,
}

#[derive(Clone, Debug)]
pub struct GatewayConfig {
    pub enabled_channels: Vec<String>,
    pub max_sessions: usize,
    pub session_idle_seconds: u64,
    pub max_pending_inbound: usize,
    pub max_concurrent_turns: usize,
}

#[derive(Clone, Debug)]
pub struct WeixinChannelConfig {
    pub enabled: bool,
    pub token: String,
    pub base_url: String,
    pub allow_from: Vec<String>,
    pub poll_timeout_seconds: u64,
    pub auth_timeout_seconds: u64,
}

#[derive(Clone, Debug)]
pub struct AgentConfig {
    pub config_path: PathBuf,
    pub model: ModelConfig,
    pub vision: VisionConfig,
    pub session: SessionConfig,
    pub tools: ToolsConfig,
    pub skills: SkillsConfig,
    pub console: ConsoleConfig,
    pub memory: MemoryConfig,
    pub hardware: HardwareConfig,
    pub gateway: GatewayConfig,
    pub channels_weixin: WeixinChannelConfig,
    pub mcp_config_path: PathBuf,
    pub mcp_servers: serde_json::Value,
}

impl Default for AgentConfig {
    fn default() -> Self {
        Self {
            config_path: default_config_path(),
            model: ModelConfig {
                provider: "fake".to_string(),
                base_url: "https://api.openai.com/v1".to_string(),
                model: "fake-colibri-model".to_string(),
                api_key: String::new(),
                timeout_seconds: 60,
                max_output_tokens: 16384,
                catalog_path: colibri_home().join("models.json"),
                max_retries: 2,
                retry_backoff_ms: 500,
            },
            vision: VisionConfig {
                model: String::new(),
                base_url: String::new(),
                api_key: String::new(),
                timeout_seconds: 60,
                max_image_bytes: 4 * 1024 * 1024,
            },
            session: SessionConfig {
                input_context_tokens: 0,
                idle_exit_enabled: false,
                idle_exit_seconds: 300,
                transcript: true,
                restore_transcript: true,
                transcript_retention_days: 30,
                transcript_max_total_bytes: 128 * 1024 * 1024,
            },
            tools: ToolsConfig {
                enabled: vec![
                    "shell".to_string(),
                    "files".to_string(),
                    "image".to_string(),
                    "memory".to_string(),
                    "skills".to_string(),
                ],
                max_result_chars: 32000,
                max_shell_seconds: 30.0,
            },
            skills: SkillsConfig {
                dir: colibri_home().join("skills"),
                max_catalog: 32,
                max_catalog_chars: 4000,
                max_instruction_chars: 8000,
            },
            console: ConsoleConfig {
                status: true,
                plain_answer: true,
            },
            memory: MemoryConfig {
                root: colibri_home().join("memory"),
                max_search_results: 5,
                enabled: true,
                max_recall_chars: 6000,
            },
            hardware: HardwareConfig {
                enabled: false,
                discovery: "on_demand".to_string(),
                operation_timeout_seconds: 2.0,
                max_transfer_bytes: 4096,
                devices: Vec::new(),
            },
            gateway: GatewayConfig {
                enabled_channels: vec!["weixin".to_string()],
                max_sessions: 4,
                session_idle_seconds: 600,
                max_pending_inbound: 8,
                max_concurrent_turns: 1,
            },
            mcp_config_path: PathBuf::new(),
            mcp_servers: serde_json::json!({"mcpServers":{}}),
            channels_weixin: WeixinChannelConfig {
                enabled: false,
                token: String::new(),
                base_url: "https://ilinkai.weixin.qq.com/".to_string(),
                allow_from: Vec::new(),
                poll_timeout_seconds: 35,
                auth_timeout_seconds: 300,
            },
        }
    }
}

impl AgentConfig {
    pub(crate) fn user_defaults() -> Self {
        let mut config = Self::default();
        config.model.provider = "openai_compatible".into();
        config.model.model.clear();
        config
    }

    pub fn load(path: Option<&Path>) -> Result<Self, String> {
        let path = path
            .map(Path::to_path_buf)
            .unwrap_or_else(default_config_path);
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                let mut config = Self::user_defaults();
                config.set_paths(&path)?;
                config.sync_enabled_tools();
                config.load_mcp(&path, &toml::Value::Table(Default::default()))?;
                return Ok(config);
            }
            Err(error) => {
                return Err(format!(
                    "failed to read config {}: {}",
                    path.display(),
                    error
                ))
            }
        };
        let mut config = Self::user_defaults();
        let value = text
            .parse::<toml::Value>()
            .map_err(|error| format!("failed to parse config {}: {}", path.display(), error))?;
        config.set_paths(&path)?;
        apply_toml_value(&mut config, &value)?;
        config.load_mcp(&path, &value)?;
        Ok(config)
    }
    pub(crate) fn set_paths(&mut self, path: &Path) -> Result<(), String> {
        self.config_path = path.to_path_buf();
        self.model.catalog_path = path.parent().unwrap_or(Path::new(".")).join("models.json");
        crate::model_catalog::read(&self.model.catalog_path)?;
        Ok(())
    }
    pub(crate) fn load_mcp(
        &mut self,
        config_path: &Path,
        document: &toml::Value,
    ) -> Result<(), String> {
        let parent = config_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let mcp = document.get("mcp");
        let path = resolve_mcp_path(
            parent,
            mcp.and_then(|table| table.get("config_path"))
                .map(toml::Value::as_str),
        )?;
        if mcp.and_then(|table| table.get("servers")).is_some() {
            return Err(
                "不再支持 config.toml 中的 mcp.servers，请使用独立 mcp.json 的 mcpServers 格式"
                    .into(),
            );
        }
        self.mcp_servers = crate::mcp::read_config(&path)?;
        self.mcp_config_path = path;
        Ok(())
    }

    fn sync_enabled_tools(&mut self) {
        if self.hardware.enabled && !self.tools.enabled.iter().any(|tool| tool == "hardware") {
            self.tools.enabled.push("hardware".into());
        }
        if !self.memory.enabled {
            self.tools.enabled.retain(|tool| tool != "memory");
        }
    }
}

fn resolve_mcp_path(parent: &Path, setting: Option<Option<&str>>) -> Result<PathBuf, String> {
    match setting {
        None => Ok(parent.join("mcp.json")),
        Some(Some(path)) if !path.trim().is_empty() => Ok(parent.join(expand_user_path(path))),
        _ => Err("invalid mcp.config_path".into()),
    }
}

pub fn expand_user_path(value: &str) -> PathBuf {
    if value == "~" {
        home_dir()
    } else if let Some(rest) = value.strip_prefix("~/") {
        home_dir().join(rest)
    } else {
        PathBuf::from(value)
    }
}

pub fn default_config_path() -> PathBuf {
    colibri_home().join("config.toml")
}

pub fn colibri_home() -> PathBuf {
    std::env::var_os("COLIBRI_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| expand_user_path("~/.colibri"))
}

/// Process RSS in KiB. `None` = current process; `Some(pid)` = that process.
pub fn rss_kb(pid: Option<u32>) -> Option<u64> {
    let pid = pid.unwrap_or_else(std::process::id);
    let proc_path = PathBuf::from("/proc").join(pid.to_string()).join("status");
    if let Ok(text) = std::fs::read_to_string(proc_path) {
        for line in text.lines() {
            if let Some(value) = line.strip_prefix("VmRSS:") {
                if let Some(value) = value
                    .split_whitespace()
                    .next()
                    .and_then(|value| value.parse().ok())
                {
                    return Some(value);
                }
            }
        }
    }
    let output = std::process::Command::new("ps")
        .arg("-o")
        .arg("rss=")
        .arg("-p")
        .arg(pid.to_string())
        .output()
        .ok()?;
    String::from_utf8_lossy(&output.stdout).trim().parse().ok()
}

fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

pub(crate) fn apply_toml_value(
    config: &mut AgentConfig,
    value: &toml::Value,
) -> Result<(), String> {
    validate_config_fields(value)?;
    if let Some(table) = value.get("model") {
        if let Some(value) = get_string(table, "provider") {
            config.model.provider = value;
        }
        if let Some(value) = get_string(table, "base_url") {
            config.model.base_url = value;
        }
        if let Some(value) = get_string(table, "model") {
            config.model.model = value;
        }
        if let Some(value) = get_string(table, "api_key") {
            config.model.api_key = value;
        }
        if let Some(value) = get_u64(table, "timeout_seconds") {
            config.model.timeout_seconds = value;
        }
        if let Some(value) = get_usize(table, "max_output_tokens") {
            config.model.max_output_tokens = value;
        }
        if let Some(value) = get_usize(table, "max_retries") {
            config.model.max_retries = value;
        }
        if let Some(value) = get_u64(table, "retry_backoff_ms") {
            config.model.retry_backoff_ms = value;
        }
    }
    if let Some(table) = value.get("vision") {
        if let Some(value) = get_string(table, "model") {
            config.vision.model = value;
        }
        if let Some(value) = get_string(table, "base_url") {
            config.vision.base_url = value;
        }
        if let Some(value) = get_string(table, "api_key") {
            config.vision.api_key = value;
        }
        if let Some(value) = get_u64(table, "timeout_seconds") {
            config.vision.timeout_seconds = value;
        }
        if let Some(value) = get_usize(table, "max_image_bytes") {
            config.vision.max_image_bytes = value;
        }
    }
    if let Some(table) = value.get("session") {
        if let Some(raw) = table.get("input_context_tokens") {
            config.session.input_context_tokens = raw
                .as_integer()
                .and_then(|n| usize::try_from(n).ok())
                .ok_or("session.input_context_tokens must be a nonnegative integer")?;
        }
        if let Some(value) = get_bool(table, "idle_exit_enabled") {
            config.session.idle_exit_enabled = value;
        }
        if let Some(value) = get_u64(table, "idle_exit_seconds") {
            config.session.idle_exit_seconds = value;
        }
        if let Some(value) = get_bool(table, "transcript") {
            config.session.transcript = value;
        }
        if let Some(value) = get_bool(table, "restore_transcript") {
            config.session.restore_transcript = value;
        }
        if let Some(value) = get_u64(table, "transcript_retention_days") {
            config.session.transcript_retention_days = value;
        }
        if let Some(value) = get_usize(table, "transcript_max_total_bytes") {
            config.session.transcript_max_total_bytes = value;
        }
    }
    if let Some(table) = value.get("tools") {
        if let Some(value) = get_string_list(table, "enabled") {
            config.tools.enabled = value;
        }
        if let Some(value) = get_usize(table, "max_result_chars") {
            config.tools.max_result_chars = value;
        }
        if let Some(value) = get_f64(table, "max_shell_seconds") {
            config.tools.max_shell_seconds = value;
        }
    }
    if let Some(table) = value.get("skills") {
        if let Some(value) = get_string(table, "dir") {
            config.skills.dir = expand_user_path(&value);
        }
        if let Some(value) = get_usize(table, "max_catalog") {
            config.skills.max_catalog = value;
        }
        if let Some(value) = get_usize(table, "max_catalog_chars") {
            config.skills.max_catalog_chars = value;
        }
        if let Some(value) = get_usize(table, "max_instruction_chars") {
            config.skills.max_instruction_chars = value;
        }
    }
    if let Some(table) = value.get("console") {
        if let Some(value) = get_bool(table, "status") {
            config.console.status = value;
        }
        if let Some(value) = get_bool(table, "plain_answer") {
            config.console.plain_answer = value;
        }
    }
    if let Some(table) = value.get("memory") {
        if let Some(value) = get_string(table, "root") {
            config.memory.root = expand_user_path(&value);
        }
        if let Some(value) = get_usize(table, "max_search_results") {
            config.memory.max_search_results = value;
        }
        if let Some(value) = get_bool(table, "enabled") {
            config.memory.enabled = value;
        }
        if let Some(value) = get_usize(table, "max_recall_chars") {
            config.memory.max_recall_chars = value;
        }
    }
    if let Some(table) = value.get("hardware") {
        let Some(hardware_table) = table.as_table() else {
            return Err("unknown config field: hardware".to_string());
        };
        if let Some(value) = hardware_table.get("enabled") {
            config.hardware.enabled = value
                .as_bool()
                .ok_or_else(|| "hardware.enabled must be a boolean".to_string())?;
        }
        if let Some(value) = hardware_table.get("discovery") {
            config.hardware.discovery = value
                .as_str()
                .ok_or_else(|| "hardware.discovery must be on_demand".to_string())?
                .to_string();
        }
        if let Some(value) = hardware_table.get("operation_timeout_seconds") {
            config.hardware.operation_timeout_seconds = value
                .as_float()
                .or_else(|| value.as_integer().map(|item| item as f64))
                .ok_or_else(|| "hardware.operation_timeout_seconds must be a number".to_string())?;
        }
        if let Some(value) = hardware_table.get("max_transfer_bytes") {
            config.hardware.max_transfer_bytes = value
                .as_integer()
                .and_then(|item| usize::try_from(item).ok())
                .ok_or_else(|| "hardware.max_transfer_bytes must be an integer".to_string())?;
        }
        if let Some(raw_devices) = hardware_table.get("devices") {
            let Some(entries) = raw_devices.as_array() else {
                return Err("hardware.devices must be an array of tables".to_string());
            };
            let mut devices = Vec::new();
            for (index, entry) in entries.iter().enumerate() {
                let Some(device) = entry.as_table() else {
                    return Err(format!("hardware.devices[{}] must be a table", index));
                };
                for key in device.keys() {
                    if ![
                        "name",
                        "path",
                        "transport",
                        "baud_rate",
                        "capabilities",
                        "allow_write",
                    ]
                    .contains(&key.as_str())
                    {
                        return Err(format!("unknown config field: hardware.devices.{}", key));
                    }
                }
                let Some(name) = device.get("name").and_then(toml::Value::as_str) else {
                    return Err(format!(
                        "hardware.devices[{}] requires name and path",
                        index
                    ));
                };
                let Some(path) = device.get("path").and_then(toml::Value::as_str) else {
                    return Err(format!(
                        "hardware.devices[{}] requires name and path",
                        index
                    ));
                };
                let transport = device
                    .get("transport")
                    .and_then(toml::Value::as_str)
                    .unwrap_or("serial_json")
                    .to_string();
                let baud_rate = match device.get("baud_rate") {
                    Some(value) => value
                        .as_integer()
                        .and_then(|value| u32::try_from(value).ok())
                        .ok_or_else(|| format!("unsupported hardware baud_rate: {}", value))?,
                    None => 115200,
                };
                let capabilities = match device.get("capabilities") {
                    Some(value) => {
                        let Some(values) = value.as_array() else {
                            return Err(format!(
                                "invalid hardware capabilities for device: {}",
                                name
                            ));
                        };
                        let mut parsed = Vec::new();
                        for value in values {
                            let Some(value) = value.as_str() else {
                                return Err(format!(
                                    "invalid hardware capabilities for device: {}",
                                    name
                                ));
                            };
                            parsed.push(value.to_string());
                        }
                        parsed
                    }
                    None => vec!["serial".to_string()],
                };
                devices.push(HardwareDeviceConfig {
                    name: name.to_string(),
                    path: PathBuf::from(path),
                    transport,
                    baud_rate,
                    capabilities,
                });
            }
            config.hardware.devices = devices;
        }
        if config.hardware.discovery != "on_demand" {
            return Err("hardware.discovery must be on_demand".to_string());
        }
        validate_hardware_config(&config.hardware)?;
    }
    if let Some(table) = value.get("gateway") {
        if let Some(value) = get_string_list(table, "enabled_channels") {
            config.gateway.enabled_channels = value;
        }
        if let Some(value) = get_usize(table, "max_sessions") {
            config.gateway.max_sessions = value;
        }
        if let Some(value) = get_u64(table, "session_idle_seconds") {
            config.gateway.session_idle_seconds = value;
        }
        if let Some(value) = get_usize(table, "max_pending_inbound") {
            config.gateway.max_pending_inbound = value.max(1);
        }
        if let Some(value) = get_usize(table, "max_concurrent_turns") {
            config.gateway.max_concurrent_turns = value.max(1);
        }
    }
    if let Some(table) = value.get("channels").and_then(|value| value.get("weixin")) {
        if let Some(value) = get_bool(table, "enabled") {
            config.channels_weixin.enabled = value;
        }
        if let Some(value) = get_string(table, "token") {
            config.channels_weixin.token = value;
        }
        if let Some(value) = get_string(table, "base_url") {
            config.channels_weixin.base_url = value;
        }
        if let Some(value) = get_string_list(table, "allow_from") {
            config.channels_weixin.allow_from = value;
        }
        if let Some(value) = get_u64(table, "poll_timeout_seconds") {
            config.channels_weixin.poll_timeout_seconds = value;
        }
        if let Some(value) = get_u64(table, "auth_timeout_seconds") {
            config.channels_weixin.auth_timeout_seconds = value;
        }
    }
    config.sync_enabled_tools();

    Ok(())
}

fn validate_config_fields(value: &toml::Value) -> Result<(), String> {
    let sections = [
        "model", "vision", "session", "tools", "skills", "console", "memory", "hardware",
        "gateway", "channels", "mcp",
    ];
    if let Some(root) = value.as_table() {
        for (key, section) in root {
            if !sections.contains(&key.as_str()) {
                return Err(format!("unknown config section: {key}"));
            }
            if !section.is_table() {
                return Err(format!("config section must be a table: {key}"));
            }
        }
    }
    validate_table(value, "mcp", &["config_path"])?;

    validate_table(
        value,
        "model",
        &[
            "provider",
            "base_url",
            "model",
            "api_key",
            "timeout_seconds",
            "max_output_tokens",
            "max_retries",
            "retry_backoff_ms",
        ],
    )?;
    validate_table(
        value,
        "vision",
        &[
            "model",
            "base_url",
            "api_key",
            "timeout_seconds",
            "max_image_bytes",
        ],
    )?;
    validate_table(
        value,
        "session",
        &[
            "input_context_tokens",
            "idle_exit_enabled",
            "idle_exit_seconds",
            "transcript",
            "restore_transcript",
            "transcript_retention_days",
            "transcript_max_total_bytes",
        ],
    )?;
    validate_table(
        value,
        "tools",
        &["enabled", "max_result_chars", "max_shell_seconds"],
    )?;
    validate_table(
        value,
        "skills",
        &[
            "dir",
            "max_catalog",
            "max_catalog_chars",
            "max_instruction_chars",
        ],
    )?;
    validate_table(value, "console", &["status", "plain_answer"])?;
    validate_table(
        value,
        "memory",
        &["root", "max_search_results", "enabled", "max_recall_chars"],
    )?;
    validate_table(
        value,
        "hardware",
        &[
            "enabled",
            "discovery",
            "operation_timeout_seconds",
            "max_transfer_bytes",
            "devices",
        ],
    )?;
    validate_table(
        value,
        "gateway",
        &[
            "enabled_channels",
            "max_sessions",
            "session_idle_seconds",
            "max_pending_inbound",
            "max_concurrent_turns",
        ],
    )?;
    if let Some(channels) = value.get("channels") {
        validate_nested_table(
            channels,
            "weixin",
            &[
                "enabled",
                "token",
                "base_url",
                "allow_from",
                "poll_timeout_seconds",
                "auth_timeout_seconds",
            ],
        )?;
    }
    Ok(())
}

fn validate_table(root: &toml::Value, section: &str, allowed: &[&str]) -> Result<(), String> {
    let Some(table) = root.get(section).and_then(toml::Value::as_table) else {
        return Ok(());
    };
    for key in table.keys() {
        if !allowed.contains(&key.as_str()) {
            return Err(format!("unknown config field: {}.{}", section, key));
        }
    }
    Ok(())
}

fn validate_nested_table(
    root: &toml::Value,
    section: &str,
    allowed: &[&str],
) -> Result<(), String> {
    let Some(table) = root.get(section).and_then(toml::Value::as_table) else {
        return Ok(());
    };
    for key in table.keys() {
        if !allowed.contains(&key.as_str()) {
            return Err(format!(
                "unknown config field: channels.{}.{}",
                section, key
            ));
        }
    }
    Ok(())
}

fn get_string(table: &toml::Value, key: &str) -> Option<String> {
    table.get(key)?.as_str().map(ToString::to_string)
}

fn get_string_list(table: &toml::Value, key: &str) -> Option<Vec<String>> {
    Some(
        table
            .get(key)?
            .as_array()?
            .iter()
            .filter_map(|value| value.as_str().map(ToString::to_string))
            .collect(),
    )
}

fn get_bool(table: &toml::Value, key: &str) -> Option<bool> {
    table.get(key)?.as_bool()
}

fn get_usize(table: &toml::Value, key: &str) -> Option<usize> {
    table.get(key)?.as_integer()?.try_into().ok()
}

fn get_u64(table: &toml::Value, key: &str) -> Option<u64> {
    table.get(key)?.as_integer()?.try_into().ok()
}

fn get_f64(table: &toml::Value, key: &str) -> Option<f64> {
    let value = table.get(key)?;
    value
        .as_float()
        .or_else(|| value.as_integer().map(|item| item as f64))
}

fn validate_hardware_config(config: &HardwareConfig) -> Result<(), String> {
    if !(config.operation_timeout_seconds > 0.0 && config.operation_timeout_seconds <= 60.0) {
        return Err("hardware.operation_timeout_seconds must be > 0 and <= 60".to_string());
    }
    if !(1..=65536).contains(&config.max_transfer_bytes) {
        return Err("hardware.max_transfer_bytes must be between 1 and 65536".to_string());
    }
    let mut names = std::collections::BTreeSet::new();
    let allowed_capabilities = ["serial", "gpio", "i2c", "spi"];
    let allowed_baud_rates = [9600, 19200, 38400, 57600, 115200, 230400];
    for device in &config.devices {
        if !valid_hardware_name(&device.name) {
            return Err(format!("invalid hardware device name: {}", device.name));
        }
        if !names.insert(device.name.clone()) {
            return Err(format!("duplicate hardware device name: {}", device.name));
        }
        if !hardware_path_is_allowed(&device.path) {
            return Err(format!(
                "hardware device path must be below /dev: {}",
                device.path.display()
            ));
        }
        if device.transport != "serial_json" {
            return Err("hardware device transport must be serial_json".to_string());
        }
        if !allowed_baud_rates.contains(&device.baud_rate) {
            return Err(format!(
                "unsupported hardware baud_rate: {}",
                device.baud_rate
            ));
        }
        if device.capabilities.is_empty()
            || device
                .capabilities
                .iter()
                .any(|capability| !allowed_capabilities.contains(&capability.as_str()))
        {
            return Err(format!(
                "invalid hardware capabilities for device: {}",
                device.name
            ));
        }
        let unique = device
            .capabilities
            .iter()
            .collect::<std::collections::BTreeSet<_>>();
        if unique.len() != device.capabilities.len() {
            return Err(format!(
                "duplicate hardware capability for device: {}",
                device.name
            ));
        }
    }
    Ok(())
}

fn valid_hardware_name(value: &str) -> bool {
    let mut chars = value.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    value.len() <= 64
        && first.is_ascii_alphanumeric()
        && chars.all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-'))
}

fn hardware_path_is_allowed(path: &Path) -> bool {
    use std::path::Component;

    path.is_absolute()
        && path != Path::new("/dev")
        && path.starts_with("/dev")
        && !path
            .components()
            .any(|component| matches!(component, Component::ParentDir))
}

pub(crate) fn set_context_tokens(path: &Path, value: usize) -> Result<(), String> {
    if value > i64::MAX as usize {
        return Err("token budget is too large".into());
    }
    let parent = path.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let _lock = crate::config_io::lock(&parent.join("settings.lock")).map_err(|e| e.to_string())?;
    let original = match std::fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e.to_string()),
    };
    let mut document: toml_edit::DocumentMut =
        original.parse().map_err(|_| "config.toml format invalid")?;
    if value == 0 {
        if let Some(table) = document
            .get_mut("session")
            .and_then(|t| t.as_table_like_mut())
        {
            table.remove("input_context_tokens");
        }
    } else {
        if !document.contains_key("session") {
            document["session"] = toml_edit::Item::Table(toml_edit::Table::new());
        }
        document["session"]["input_context_tokens"] = toml_edit::value(value as i64);
    }
    let candidate = document.to_string();
    let parsed: toml::Value = candidate
        .parse()
        .map_err(|_| "config.toml format invalid")?;
    let mut config = AgentConfig::user_defaults();
    apply_toml_value(&mut config, &parsed)?;
    crate::config_io::atomic_write(path, candidate.as_bytes()).map_err(|e| e.to_string())
}
