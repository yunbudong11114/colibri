//! Editable endpoint-specific model capacities. Contains no credentials.
use crate::config::ModelConfig;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, fs, io::Read, path::Path};

pub const DEFAULT_CONTEXT_TOKENS: usize = 65_536;
pub const DEFAULT_DOCUMENT: &str = include_str!("../assets/models.json");
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub base_url: String,
    pub model: String,
    pub context_window: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_output_tokens: Option<usize>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Catalog {
    pub models: Vec<Entry>,
}
fn endpoint(raw: &str) -> Result<String, String> {
    let mut url = crate::http::http_endpoint(raw).map_err(|_| "models.json API 地址无效")?;
    if url.query().is_some()
        || url.fragment().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err("models.json API 地址不得包含凭据、查询参数或片段".into());
    }
    let path = url
        .path()
        .trim_end_matches('/')
        .trim_end_matches("/chat/completions")
        .to_owned();
    url.set_path(&path);
    Ok(url.as_str().trim_end_matches('/').to_owned())
}
pub fn parse(text: &str) -> Result<Catalog, String> {
    if text.len() > 1024 * 1024 {
        return Err("models.json 超过1 MiB".into());
    }
    let mut catalog: Catalog =
        serde_json::from_str(text).map_err(|_| "models.json 格式或字段无效".to_string())?;
    if catalog.models.len() > 256 {
        return Err("models.json 最多256个模型".into());
    }
    let mut seen = BTreeSet::new();
    for item in &mut catalog.models {
        item.base_url = endpoint(&item.base_url)?;
        if item.model.trim().is_empty()
            || item.model != item.model.trim()
            || item.model.len() > 256
            || item.context_window == 0
            || item.context_window > i64::MAX as usize
            || item
                .max_output_tokens
                .is_some_and(|n| n == 0 || n > item.context_window)
        {
            return Err("models.json 模型名称或token容量无效".into());
        }
        if !seen.insert((item.base_url.clone(), item.model.clone())) {
            return Err("models.json 模型重复".into());
        }
    }
    Ok(catalog)
}
pub fn read(path: &Path) -> Result<Option<Catalog>, String> {
    let file = match fs::File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err("models.json 无法读取".into()),
    };
    let mut text = String::new();
    file.take(1024 * 1024 + 1)
        .read_to_string(&mut text)
        .map_err(|_| "models.json 无法读取".to_string())?;
    parse(&text).map(Some)
}
pub fn configured(config: &ModelConfig) -> Option<Entry> {
    let base = endpoint(&config.base_url).ok()?;
    read(&config.catalog_path)
        .ok()
        .flatten()?
        .models
        .into_iter()
        .find(|e| e.base_url == base && e.model == config.model)
}
pub fn bundled(config: &ModelConfig) -> Option<Entry> {
    let base = endpoint(&config.base_url).ok()?;
    parse(DEFAULT_DOCUMENT)
        .ok()?
        .models
        .into_iter()
        .find(|e| e.base_url == base && e.model == config.model)
}
pub fn set_window(config: &ModelConfig, value: usize) -> Result<(), String> {
    let parent = config.catalog_path.parent().ok_or("models.json 路径无效")?;
    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let _lock = crate::config_io::lock(&parent.join("models.lock")).map_err(|e| e.to_string())?;
    let mut catalog = read(&config.catalog_path)?.unwrap_or(parse(DEFAULT_DOCUMENT)?);
    let base = endpoint(&config.base_url)?;
    let previous = catalog
        .models
        .iter()
        .find(|e| e.base_url == base && e.model == config.model)
        .cloned();
    catalog
        .models
        .retain(|e| !(e.base_url == base && e.model == config.model));
    if value > 0 {
        catalog.models.push(Entry {
            base_url: base,
            model: config.model.clone(),
            context_window: value,
            max_output_tokens: previous
                .and_then(|e| e.max_output_tokens)
                .filter(|n| *n <= value),
        });
    }
    let text = serde_json::to_string_pretty(&catalog).map_err(|e| e.to_string())?;
    parse(&text)?;
    crate::config_io::atomic_write(&config.catalog_path, text.as_bytes()).map_err(|e| e.to_string())
}
