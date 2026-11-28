//! Validate discovered tool arguments without fetching schemas or reading files.
use crate::messages::ToolResult;
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

struct NoExternalSchemas;
impl jsonschema::Retrieve for NoExternalSchemas {
    fn retrieve(
        &self,
        _: &jsonschema::Uri<String>,
    ) -> Result<Value, Box<dyn std::error::Error + Send + Sync>> {
        Err("external MCP schema references are unavailable".into())
    }
}

#[derive(Default)]
pub(super) struct Validators(Mutex<BTreeMap<String, Result<Arc<jsonschema::Validator>, String>>>);
impl Validators {
    pub(super) fn retain(&self, schemas: impl Iterator<Item = Value>) {
        let keys: std::collections::BTreeSet<_> = schemas.map(|v| v.to_string()).collect();
        self.0.lock().unwrap().retain(|key, _| keys.contains(key));
    }

    pub(super) fn check(&self, schema: &Value, arguments: &Value) -> Result<(), ToolResult> {
        let validator = {
            let mut validators = self.0.lock().unwrap();
            validators
                .entry(schema.to_string())
                .or_insert_with(|| {
                    if !schema.is_object() {
                        return Err("MCP 工具缺少有效的参数 schema。".into());
                    }
                    jsonschema::options()
                        .with_retriever(NoExternalSchemas)
                        .build(schema)
                        .map(Arc::new)
                        .map_err(|_| "MCP 工具参数 schema 无效或包含无法解析的引用。".into())
                })
                .clone()
        }
        .map_err(|text| ToolResult::error("invalid_schema", text))?;
        if let Err(error) = validator.validate(arguments) {
            // Display locations only: library Display includes argument values.
            return Err(ToolResult::error(
                "invalid_arguments",
                format!(
                    "MCP 参数校验失败：字段 {}，规则 {}。请按搜索返回的 inputSchema 修正。",
                    error.instance_path, error.schema_path
                ),
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn validates_nested_arrays_constraints_combinators_and_local_refs() {
        let validators = Validators::default();
        let schema = json!({
            "$schema":"https://json-schema.org/draft/2020-12/schema",
            "type":"object","required":["items","mode"],"additionalProperties":false,
            "$defs":{"item":{"type":"object","required":["count"],"properties":{"count":{"type":"integer","minimum":1}},"additionalProperties":false}},
            "properties":{
                "items":{"type":"array","minItems":1,"items":{"$ref":"#/$defs/item"}},
                "mode":{"enum":["fast","safe"]},
                "choice":{"oneOf":[{"type":"string","minLength":2},{"type":"number","maximum":5}]}
            }
        });
        assert!(validators
            .check(
                &schema,
                &json!({"items":[{"count":1}],"mode":"fast","choice":"ok"})
            )
            .is_ok());
        for arguments in [
            json!({}),
            json!({"items":[],"mode":"fast"}),
            json!({"items":[{"count":0}],"mode":"fast"}),
            json!({"items":[{"count":1.5}],"mode":"fast"}),
            json!({"items":[{"count":1}],"mode":"other"}),
            json!({"items":[{"count":1}],"mode":"fast","extra":true}),
            json!({"items":[{"count":1}],"mode":"safe","choice":8}),
        ] {
            assert!(!validators.check(&schema, &arguments).unwrap_err().ok);
        }
        assert_eq!(validators.0.lock().unwrap().len(), 1);
        validators.retain(std::iter::empty());
        assert!(validators.0.lock().unwrap().is_empty());
    }

    #[test]
    fn bad_schemas_and_external_refs_fail_closed_without_echoing_values() {
        let validators = Validators::default();
        for schema in [
            Value::Null,
            json!({"type":"made-up"}),
            json!({"$ref":"https://invalid.example/secret"}),
            json!({"$ref":"file:///etc/passwd"}),
        ] {
            let error = validators
                .check(&schema, &json!({"key":"credential-value"}))
                .unwrap_err();
            assert_eq!(error.error_type.as_deref(), Some("invalid_schema"));
            assert!(!error.text.contains("credential-value"));
        }
        let error = validators
            .check(
                &json!({"type":"object","properties":{"key":{"type":"integer"}}}),
                &json!({"key":"credential-value"}),
            )
            .unwrap_err();
        assert!(!error.text.contains("credential-value"));
        assert!(error.text.contains("/properties/key/type"));
    }
}
