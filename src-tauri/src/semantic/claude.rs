use serde_json::{json, Value};

use super::types::SemanticError;

pub(super) fn request(
    model: &str,
    messages: &[Value],
    tools: &Value,
) -> Result<Value, SemanticError> {
    let Some((system, history)) = messages.split_first() else {
        return Err(SemanticError::InvalidContext);
    };
    let mut native = Vec::new();
    let mut results = Vec::new();
    for message in history {
        if message["role"] == "tool" {
            let content = message["content"].as_str().ok_or(SemanticError::InvalidContext)?;
            let is_error = serde_json::from_str::<Value>(content)
                .is_ok_and(|value| value.get("error").is_some());
            results.push(json!({"type":"tool_result","tool_use_id":message["tool_call_id"],
                "content":content,"is_error":is_error}));
            continue;
        }
        if !results.is_empty() {
            native.push(json!({"role":"user","content":std::mem::take(&mut results)}));
        }
        let next = match message["role"].as_str() {
            Some("user") => message.clone(),
            Some("assistant") if message["native_content"].is_array() =>
                json!({"role":"assistant","content":message["native_content"]}),
            _ => return Err(SemanticError::InvalidContext),
        };
        native.push(next);
    }
    if !results.is_empty() {
        native.push(json!({"role":"user","content":results}));
    }
    let mut request = json!({"model":model,"max_tokens":4096,"system":system["content"],"messages":native});
    let definitions = tools.as_array().ok_or(SemanticError::InvalidContext)?;
    if !definitions.is_empty() {
        let tools: Vec<_> = definitions.iter().map(|tool| {
            let function = &tool["function"];
            json!({"name":function["name"],"description":function["description"],
                "input_schema":function["parameters"]})
        }).collect();
        request["tools"] = json!(tools);
    }
    Ok(request)
}

pub(super) fn choice(response: Value) -> Result<Value, SemanticError> {
    if response["role"] != "assistant" { return Err(SemanticError::InvalidOutput); }
    if response["stop_reason"] == "max_tokens" {
        return Ok(json!({"finish_reason":"length","message":{"role":"assistant"}}));
    }
    let blocks = response["content"].as_array().ok_or(SemanticError::InvalidOutput)?;
    let mut tools = Vec::new();
    let mut text = Vec::new();
    for block in blocks {
        match block["type"].as_str() {
            Some("tool_use") if block["input"].is_object() => tools.push(json!({
                "id":block["id"],"type":"function",
                "function":{"name":block["name"],"arguments":block["input"].to_string()}
            })),
            Some("text") => text.push(block["text"].as_str().ok_or(SemanticError::InvalidOutput)?),
            Some("thinking" | "redacted_thinking") => {}
            _ => return Err(SemanticError::InvalidOutput),
        }
    }
    match response["stop_reason"].as_str() {
        Some("tool_use") if !tools.is_empty() => Ok(json!({"finish_reason":"tool_calls",
            "message":{"role":"assistant","tool_calls":tools,"native_content":blocks}})),
        Some("end_turn" | "stop_sequence") if tools.is_empty() => Ok(json!({"finish_reason":"stop",
            "message":{"role":"assistant","content":text.concat()}})),
        _ => Err(SemanticError::InvalidOutput),
    }
}
