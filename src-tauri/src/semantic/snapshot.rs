use super::types::{EvidenceKind, SemanticContext, SemanticEvidence, SemanticInput};
use serde_json::Value;
use std::collections::{HashMap, HashSet, VecDeque};

fn node_parents(events: &[Value]) -> HashMap<&str, &str> {
    let mut parents = HashMap::new();
    let mut capabilities = HashSet::new();
    for event in events {
        let kind = event.get("type").and_then(Value::as_str).unwrap_or("");
        let payload = &event["payload"];
        match kind {
            "task.start" => { parents.insert("root", ""); },
            "capability.intent" => {
                if let Some(id) = payload["id"].as_str() {
                    capabilities.insert(id);
                    parents.insert(id, "root");
                }
            },
            "api.expose" | "file.change" => {
                let parent = payload["capabilityId"].as_str().filter(|id| capabilities.contains(id)).unwrap_or("unassigned");
                if parent == "unassigned" { parents.insert("unassigned", "root"); }
                if let Some(id) = payload["id"].as_str() { parents.insert(id, parent); }
            },
            _ => {}
        }
    }
    parents
}

pub(crate) fn event_node(event: &Value) -> Option<&str> {
    match event["type"].as_str()? {
        "task.start" | "task.done" => Some("root"),
        "capability.intent" | "capability.done" | "api.expose" | "file.change" => event["payload"]["id"].as_str(),
        "call.edge" => event["payload"]["from"].as_str(),
        _ => None,
    }
}

fn scoped_nodes<'a>(events: &'a [Value], parents: &HashMap<&'a str, &'a str>, selected: &'a str) -> HashSet<&'a str> {
    let mut targets: HashMap<&str, Vec<&str>> = HashMap::new();
    for (&node, &parent) in parents { targets.entry(parent).or_default().push(node); }
    for event in events.iter().filter(|event| event["type"] == "call.edge") {
        if let (Some(from), Some(to)) = (event["payload"]["from"].as_str(), event["payload"]["to"].as_str()) {
            targets.entry(from).or_default().push(to);
        }
    }
    let mut scope = HashSet::from([selected]);
    let mut pending = VecDeque::from([selected]);
    while let Some(node) = pending.pop_front() {
        for &target in targets.get(node).into_iter().flatten() {
            if scope.insert(target) { pending.push_back(target); }
        }
    }
    // Include the selected node's parent context without expanding siblings.
    if let Some(&parent) = parents.get(selected) { scope.insert(parent); }
    scope.insert("root");
    scope
}

pub(super) fn allowed_nodes(input: &SemanticInput) -> HashSet<&str> {
    scoped_nodes(&input.events, &node_parents(&input.events), &input.context.node_id)
}

fn event_text(event: &Value) -> String {
    let payload = &event["payload"];
    let mut fields: Vec<_> = ["title", "goal", "summary", "signature", "kind", "path", "action", "purpose", "from", "to"]
        .into_iter().filter_map(|key| payload[key].as_str().filter(|value| !value.trim().is_empty()))
        .collect();
    if let Some(context) = payload["context"].as_str().filter(|value| !value.trim().is_empty()) { fields.push(context); }
    fields.join("\n")
}

pub fn build_input(context: SemanticContext, store_id: &str, events: Vec<Value>) -> Result<SemanticInput, &'static str> {
    if context.store_id != store_id || context.prefix_seq == 0 || events.len() as u64 != context.prefix_seq || [&context.store_id, &context.session_id, &context.node_id].iter().any(|s| s.is_empty() || s.len() > 256) { return Err("invalid_context"); }
    let parents = node_parents(&events);
    if !parents.contains_key(context.node_id.as_str()) { return Err("invalid_node"); }
    let scope = scoped_nodes(&events, &parents, &context.node_id);
    let mut scoped_events = Vec::new();
    let mut evidence = Vec::new();
    for (index, event) in events.iter().enumerate() {
        let seq = index as u64 + 1;
        if event["session"].as_str() != Some(context.session_id.as_str()) || event["seq"].as_u64() != Some(seq) || !event["payload"].is_object() { return Err("invalid_events"); }
        let Some(node) = event_node(event).filter(|id| scope.contains(id)) else { continue; };
        if event["type"] == "task.done" && context.node_id != "root" { continue; }
        if event["type"] == "call.edge" && !event["payload"]["to"].as_str().is_some_and(|id| scope.contains(id)) { continue; }
        scoped_events.push(event.clone());
        let id = format!("{}:{seq}", context.session_id);
        if let Some(text) = event["payload"]["quote"].as_str().filter(|text| !text.trim().is_empty()) {
            evidence.push(SemanticEvidence { kind: EvidenceKind::Quote, id: id.clone(), node_id: node.to_owned(), seq, text: text.to_owned(), location: None });
        }
        // Task-level events describe the work as a whole. They are evidence
        // for the task node, and context when analysing an individual node.
        if node != "root" || context.node_id == "root" {
            let text = event_text(event);
            if !text.is_empty() {
                evidence.push(SemanticEvidence { kind: EvidenceKind::Event, id, node_id: node.to_owned(), seq, text, location: None });
            }
        }
    }
    let input = SemanticInput { context, events: scoped_events, evidence, question: None };
    if serde_json::to_vec(&input).map_err(|_| "invalid_events")?.len() > 256 * 1024 { return Err("input_too_large"); }
    Ok(input)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn semantic_snapshot_handles_unassigned_and_limits_complete_input() {
        let ctx = SemanticContext { store_id: "a".into(), session_id: "s".into(), node_id: "unassigned".into(), prefix_seq: 2 };
        let events = vec![json!({"session":"s","seq":1,"type":"task.start","payload":{}}), json!({"session":"s","seq":2,"type":"file.change","payload":{"id":"f"}})];
        assert!(build_input(ctx.clone(), "a", events.clone()).is_ok());
        assert!(build_input(ctx.clone(), "other", events.clone()).is_err());
        let mut missing = ctx.clone(); missing.node_id = "missing".into(); assert!(build_input(missing, "a", events.clone()).is_err());
        let mut large = events; large[1]["payload"]["quote"] = json!("x".repeat(140_000));
        assert_eq!(build_input(ctx, "a", large).unwrap_err(), "input_too_large");
    }
}
