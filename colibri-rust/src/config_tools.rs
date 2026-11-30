//! On-demand configuration guidance and checks, shared by every agent adapter.
use crate::{messages::ToolResult, tools::ToolContext};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

pub(crate) fn path(context: &ToolContext) -> PathBuf {
    let p = &context.config.mcp_config_path;
    let p = if p.as_os_str().is_empty() {
        context.runtime_home.join("mcp.json")
    } else {
        p.clone()
    };
    let p = if p.is_absolute() {
        p
    } else {
        std::env::current_dir().unwrap_or_default().join(p)
    };
    crate::tools::canonicalize_existing_prefix(&p)
}
pub(crate) fn is_mcp_path(p: &Path, context: &ToolContext) -> bool {
    crate::tools::canonicalize_existing_prefix(p) == path(context)
}
pub(crate) fn validate_content(content: &str) -> Result<Value, String> {
    if content.len() > 1024 * 1024 {
        return Err("MCP 配置文件超过 1 MiB".into());
    }
    let document: Value = serde_json::from_str(content).map_err(|_| "MCP JSON 配置无效")?;
    crate::mcp::servers(&document)?;
    Ok(document)
}

pub(crate) fn run(
    name: &str,
    args: &BTreeMap<String, String>,
    context: &ToolContext,
) -> ToolResult {
    let result = (|| -> Result<Value, String> {
        if matches!(
            args.get("section").map(String::as_str),
            Some("context" | "models")
        ) {
            return extra_config(name, args, context);
        }
        if args.get("section").map(String::as_str) != Some("mcp") {
            return Err("section 必须为 mcp".into());
        }
        if name == "config.set" {
            return Err("MCP editing uses files.patch after config.validate".into());
        }
        let allowed = match name {
            "config.describe" => vec!["section"],
            "config.validate" => vec!["section", "document"],
            "config.check" => vec!["section", "server"],
            _ => return Err("未知配置操作".into()),
        };
        if args.keys().any(|key| !allowed.contains(&key.as_str())) {
            return Err("配置工具包含不支持的参数".into());
        }
        let path = path(context);
        if name == "config.describe" {
            // The live document may be invalid; guidance must still be readable.
            let names = crate::mcp::read_config(&path)
                .and_then(|d| crate::mcp::servers(&d))
                .map(|s| s.into_iter().map(|s| s.name).collect::<Vec<_>>());
            return Ok(
                json!({"section":"mcp","path":path,"format":"mcpServers object only","services":names.as_ref().ok(),"configuration_error":names.err(),
                "fields":{"description":"optional string","type":"optional: http/streamable-http/streamable_http or stdio","url":"remote Streamable HTTP endpoint; exclusive with command","headers":"HTTP headers including Authorization; literal string values","command":"local executable; exclusive with url","args":"array of command arguments","env":"local process environment string map"},
                "example":{"mcpServers":{"example":{"url":"https://mcp.example.com/mcp","description":"Example service"}}},
                "limits":{"max_servers":8,"max_file_bytes":1048576},
                "workflow":["Read the actual file if present. Preserve all unrelated services and credentials.","Only mcpServers format is supported. No legacy arrays, token, embedded TOML servers, OAuth, SSE-only transport, or variable placeholder expansion.","File reads may redact credentials. Prefer files.patch with unique context for existing files. Never rewrite redacted values or invent credentials.","Call config.validate(section=mcp, document=<candidate JSON object>) before saving; omitted document validates the saved file.","Save using files.patch, or files.write for a new file. MCP file writes are validated and atomic. Keep credentials out of messages.","Call config.check(section=mcp, server=<name>) after saving. This reads the saved file and verifies initialization and tools/list, without invoking a tool.","Report the actual outcome. Changes load on the next conversation turn; restart is not required. Do not send slash commands through shell."]}),
            );
        }
        let document = match args.get("document") {
            Some(raw) => validate_content(raw)?,
            None => crate::mcp::read_config(&path)?,
        };
        let servers = crate::mcp::servers(&document)?;
        if name == "config.validate" {
            return Ok(
                json!({"valid":true,"path":path,"services":servers.iter().map(|s| &s.name).collect::<Vec<_>>()}),
            );
        }
        let name = args
            .get("server")
            .filter(|s| !s.is_empty())
            .ok_or("缺少 server")?;
        let server = servers
            .iter()
            .find(|s| &s.name == name)
            .ok_or("未找到指定 MCP 服务")?;
        crate::mcp::configure(&servers);
        crate::mcp::reset(server);
        let tools = crate::mcp::operation(server, "list_tools", "", json!({}))?;
        let names: Vec<_> = tools
            .as_array()
            .ok_or("MCP 工具列表无效")?
            .iter()
            .filter_map(|t| t["name"].as_str())
            .collect();
        Ok(json!({"connected":true,"server":name,"tool_count":names.len(),"tools":names}))
    })();
    match result {
        Ok(value) => {
            let (text, projected) = crate::tool_archive::project(&value, "config_result", context);
            let mut result = ToolResult::ok(text);
            result.truncated = projected;
            result
        }
        Err(error) => ToolResult::error("config_error", error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        config::AgentConfig,
        tools::{run_tool, tool_specs_for_config},
    };
    #[test]
    fn guide_validate_and_atomic_edit_preserve_config_and_secrets() {
        let scratch = crate::config_io::Scratch::new(&std::env::temp_dir()).unwrap();
        let target = scratch.0.join("custom-mcp.json");
        let mut config = AgentConfig::default();
        config.mcp_config_path = target.clone();
        let specs = tool_specs_for_config(&config);
        assert!(specs
            .iter()
            .any(|s| s["function"]["name"] == "config.describe"));
        assert!(!serde_json::to_string(&specs)
            .unwrap()
            .contains(target.to_str().unwrap()));
        let context = ToolContext::new(config, scratch.0.clone());
        let guide = run_tool("config.describe", r#"{"section":"mcp"}"#, &context).unwrap();
        let value: Value = serde_json::from_str(&guide.text).unwrap();
        assert_eq!(
            value["path"],
            crate::tools::canonicalize_existing_prefix(&target)
                .to_str()
                .unwrap()
        );
        assert!(!target.exists());
        let document = json!({"mcpServers":{"one":{"url":"https://example.com/mcp","headers":{"Authorization":"Bearer test-secret"}}}});
        let candidate = json!({"section":"mcp","document":document});
        assert!(
            run_tool("config.validate", &candidate.to_string(), &context)
                .unwrap()
                .ok
        );
        assert!(!target.exists());
        let write = json!({"path":target,"content":document.to_string()});
        assert!(
            run_tool("files.write", &write.to_string(), &context)
                .unwrap()
                .ok
        );
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&target).unwrap().permissions().mode() & 0o777,
            0o600
        );
        let original = std::fs::read(&target).unwrap();
        assert!(
            !run_tool(
                "files.write",
                &json!({"path":target,"content":"[]"}).to_string(),
                &context
            )
            .unwrap()
            .ok
        );
        assert_eq!(std::fs::read(&target).unwrap(), original);
        assert!(
            !run_tool(
                "files.patch",
                &json!({"path":target,"old_text":"mcpServers","new_text":"legacy"}).to_string(),
                &context
            )
            .unwrap()
            .ok
        );
        assert_eq!(std::fs::read(&target).unwrap(), original);
        let guide = run_tool("config.describe", r#"{"section":"mcp"}"#, &context).unwrap();
        assert!(!guide.text.contains("test-secret"));
        assert!(guide.text.contains("one"));
        assert!(
            run_tool("config.validate", r#"{"section":"mcp"}"#, &context)
                .unwrap()
                .ok
        );
        assert!(
            !run_tool(
                "config.check",
                r#"{"section":"mcp","server":"missing"}"#,
                &context
            )
            .unwrap()
            .ok
        );
        let mut text = document.to_string();
        crate::secrets::redact_config_content(&mut text);
        assert!(!text.contains("test-secret"));
    }
}
fn context_document(value: &Value) -> Result<usize, String> {
    let object = value.as_object().ok_or("document 必须为对象")?;
    if object.len() != 1 || !object.contains_key("input_context_tokens") {
        return Err("context 只接受 input_context_tokens".into());
    }
    object["input_context_tokens"]
        .as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .filter(|n| *n <= i64::MAX as usize)
        .ok_or("input_context_tokens 必须为非负整数".into())
}
fn extra_config(
    name: &str,
    args: &BTreeMap<String, String>,
    context: &ToolContext,
) -> Result<Value, String> {
    let section = args.get("section").map(String::as_str).unwrap_or_default();
    if !["config.describe", "config.validate", "config.set"].contains(&name) {
        return Err("此配置节不支持连接检查".into());
    }
    if args
        .keys()
        .any(|k| !["section", "document"].contains(&k.as_str()))
    {
        return Err("配置工具包含不支持的参数".into());
    }
    let candidate = args
        .get("document")
        .map(|s| serde_json::from_str::<Value>(s).map_err(|_| "document JSON无效"))
        .transpose()?;
    if section == "models" {
        let path = &context.config.model.catalog_path;
        if name == "config.describe" {
            let catalog = crate::model_catalog::read(path)?.unwrap_or(crate::model_catalog::parse(
                crate::model_catalog::DEFAULT_DOCUMENT,
            )?);
            return Ok(
                json!({"section":section,"path":path,"models":catalog.models,"using_template":!path.exists(),"format":{"models":[{"base_url":"https://api.example/v1","model":"model-id","context_window":131072,"max_output_tokens":16384}]},"workflow":"Read the full existing file, preserve unrelated models, validate the complete candidate, then config.set. No credentials. Applies on next model request."}),
            );
        }
        let text = if let Some(document) = candidate {
            document.to_string()
        } else if name == "config.set" {
            return Err("config.set 必须提供 document".into());
        } else {
            std::fs::read_to_string(path).map_err(|_| "models.json 无法读取")?
        };
        let parsed = crate::model_catalog::parse(&text)?;
        if name == "config.set" {
            let parent = path.parent().ok_or("配置路径无效")?;
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            let _lock =
                crate::config_io::lock(&parent.join("models.lock")).map_err(|e| e.to_string())?;
            crate::config_io::atomic_write(
                path,
                serde_json::to_string_pretty(&parsed)
                    .map_err(|e| e.to_string())?
                    .as_bytes(),
            )
            .map_err(|e| e.to_string())?;
        }
        return Ok(
            json!({"valid":true,"saved":name=="config.set","path":path,"model_count":parsed.models.len()}),
        );
    }
    let path = &context.config.config_path;
    if name == "config.describe" {
        let live = if path.exists() {
            crate::config::AgentConfig::load(Some(path))?
        } else {
            (*context.config).clone()
        };
        let caps = crate::model_metadata::peek(&live.model, &context.runtime_home);
        return Ok(
            json!({"section":"context","path":path,"field":"session.input_context_tokens","configured":live.session.input_context_tokens,"unset_value":0,"fallback":65536,"trigger_ratio":0.8,"model_window":caps.context_window,"model_source":caps.source,"workflow":"config.set(section=context, document={input_context_tokens: nonnegative integer}). 0 removes the override. Uses last actual API input plus output, no incremental estimates. Does not change models.json."}),
        );
    }
    let value = if let Some(value) = candidate {
        context_document(&value)?
    } else if name == "config.set" {
        return Err("config.set 必须提供 document".into());
    } else {
        crate::config::AgentConfig::load(Some(path))?
            .session
            .input_context_tokens
    };
    if name == "config.set" {
        crate::config::set_context_tokens(path, value)?;
    }
    Ok(
        json!({"valid":true,"saved":name=="config.set","path":path,"input_context_tokens":value,"trigger_ratio":0.8}),
    )
}
