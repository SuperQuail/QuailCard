//! Chat 和 Responses 使用相同的严格结构要求。可选参数不能为了通过协议校验被改成必填。
use crate::ai::llm::request::ToolSchema;
use serde_json::{json, Value};

/// 对象的每个属性必须列在 required 中，数组、联合和嵌套对象同样需要检查。
fn strict_shape(node: &Value) -> bool {
    if !node.is_object() {
        return false;
    }
    if [
        "allOf",
        "oneOf",
        "not",
        "if",
        "then",
        "else",
        "patternProperties",
        "dependentRequired",
        "dependentSchemas",
    ]
    .iter()
    .any(|key| node.get(key).is_some())
    {
        return false;
    }
    let is_object = node["type"] == "object"
        || node["type"]
            .as_array()
            .is_some_and(|types| types.iter().any(|t| t == "object"));
    if is_object || node.get("properties").is_some() {
        let Some(properties) = node["properties"].as_object() else {
            return false;
        };
        let required = node["required"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        if node["additionalProperties"] != false
            || properties.len() != required.len()
            || properties.iter().any(|(key, value)| {
                !required.iter().any(|name| name == key) || !strict_shape(value)
            })
        {
            return false;
        }
    }
    if node.get("items").is_some_and(|items| !strict_shape(items))
        || node.get("anyOf").is_some_and(|branches| {
            !branches
                .as_array()
                .is_some_and(|options| !options.is_empty() && options.iter().all(strict_shape))
        })
    {
        return false;
    }
    node["$defs"]
        .as_object()
        .is_none_or(|defs| defs.values().all(strict_shape))
}

/// 显式发送 strict=false 以免 Responses 自动收紧可选参数；不改变工具执行前的本地校验。
pub(super) fn definition(tool: &ToolSchema) -> Value {
    let strict = tool.parameters["type"] == "object" && strict_shape(&tool.parameters);
    json!({"name":tool.name, "description":tool.description, "strict":strict, "parameters":tool.parameters})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    /// 顶层或嵌套字段可选时不让整批 GPT 请求因单个工具的声明被拒绝。
    fn optional_fields_remain_optional_on_the_wire() {
        let inner = json!({"type":"object","additionalProperties":false,"required":["word"],"properties":{"word":{"type":"string"},"example":{"type":"string"}}});
        let mut tool = ToolSchema {
            name: "vocabulary".into(),
            description: "测试".into(),
            parameters: json!({"type":"object","additionalProperties":false,"required":["items"],"properties":{"items":{"type":"array","items":inner}}}),
        };
        let optional = definition(&tool);
        assert_eq!(optional["strict"], false);
        assert_eq!(optional["parameters"], tool.parameters);
        tool.parameters["properties"]["items"]["items"]["required"] = json!(["word", "example"]);
        assert_eq!(definition(&tool)["strict"], true);
        tool.parameters["required"] = json!([]);
        assert_eq!(definition(&tool)["strict"], false);
    }
}
