use super::*;
use std::collections::BTreeSet;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Target {
    Definition(String, String),
    Reported(Location),
}

// Only follow direct links between the selected API and its file, in either UI view.
fn targets(node: &str, ev: &Evidence) -> Vec<Target> {
    let mut result = BTreeSet::new();
    let mut seen = HashSet::new();
    // Projected reports are newest first within each node.
    for (_, file) in &ev.events {
        if file["type"] != "file.change" { continue; }
        let p = &file["payload"];
        let Some(id) = p["id"].as_str() else { continue };
        if !seen.insert(id) || p["action"] == "delete" { continue; }
        let Some(path) = p["path"].as_str() else { continue };
        if !path.ends_with(".rs") { continue; }
        for (_, api) in &ev.events {
            if api["type"] != "api.expose" { continue; }
            let a = &api["payload"];
            let Some(api_id) = a["id"].as_str() else { continue };
            if node != id && node != api_id { continue; }
            if !ev.events.iter().any(|(_, e)| e["type"] == "call.edge"
                && e["payload"]["from"] == api_id && e["payload"]["to"] == id) { continue; }
            if let Some(sig) = a["signature"].as_str() {
                result.insert(Target::Definition(path.to_owned(), sig.to_owned()));
            }
        }
    }
    // Multiple candidate files for an API need disambiguation by the agent.
    if result.iter().filter_map(|t| match t {
        Target::Definition(path, _) => Some(path), _ => None
    }).collect::<BTreeSet<_>>().len() > 1 {
        result.clear();
    }
    if result.is_empty() && !ev.missing.contains(&Missing::Implementation) {
        result.extend(ev.locations.iter().take(4).cloned().map(Target::Reported));
    }
    result.into_iter().take(4).collect()
}

fn collect(tree: &Worktree, token: &watch::Receiver<bool>, plan: Vec<Target>)
    -> AgentResult<Vec<(String, Location)>> {
    let mut excerpts = Vec::new();
    for target in plan {
        if *token.borrow() { return Err("cancelled"); }
        let read = match target {
            Target::Definition(path, signature) => definition(tree, token, &signature, &path),
            Target::Reported(mut loc) => {
                loc.end_line = loc.end_line.min(loc.start_line.saturating_add(119));
                tree.read(&loc).map(Some)
            }
        };
        match read {
            Ok(Some(item)) if !excerpts.contains(&item) => excerpts.push(item),
            Ok(_) | Err("source_unavailable" | "input_too_large") => (),
            Err(e) => return Err(e),
        }
    }
    Ok(excerpts)
}

pub(super) async fn load(scope: &ModelScope<'_>, ev: &Evidence) -> AgentResult<Vec<(String, Location)>> {
    let plan = targets(&scope.context.node_id, ev);
    if plan.is_empty() { return Ok(vec![]); }
    let permit = scope.workers.clone().acquire_owned().await.map_err(|_| "busy")?;
    scope.verify().await?;
    let tree = scope.tree.clone();
    let token = scope.cancel.clone();
    let reader = scope.reader.clone();
    let result = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        if reader.is_closed() { return Err("gateway_unavailable"); }
        collect(&tree, &token, plan)
    }).await.map_err(|_| "source_unavailable")?;
    scope.verify().await?;
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::semantic::{agent::tests::Fixture, agent_evidence::project};

    #[test]
    fn retrieves_linked_definitions_from_either_side_without_line_numbers() {
        let fixture = Fixture::new();
        let tree = Worktree::confirm(fixture.root.to_str().unwrap()).unwrap();
        let (_tx, token) = watch::channel(false);
        let path = fixture.root.join("queue.rs");
        let source = format!("{}fn preflight_mcp(x: i64) {{\n    check(x);\n}}\n\npub fn replace_rejected_mcp() {{}}", "// header\n".repeat(543));
        std::fs::write(&path, &source).unwrap();
        let mut events = vec![
            json!({"type":"file.change","seq":1,"payload":{"id":"file","path":"queue.rs","action":"modify"}}),
            json!({"type":"api.expose","seq":2,"payload":{"id":"a","signature":"fn preflight_mcp(x:i64)"}}),
            json!({"type":"api.expose","seq":3,"payload":{"id":"b","signature":"fn replace_rejected_mcp()"}}),
            json!({"type":"call.edge","seq":4,"payload":{"from":"a","to":"file"}}),
            json!({"type":"call.edge","seq":5,"payload":{"from":"b","to":"file"}}),
        ];
        let get = |id: &str, rows: &[Value]| {
            let ev = project(id, rows, id != "file", |_| Ok(true)).unwrap();
            collect(&tree, &token, targets(id, &ev)).unwrap()
        };
        let both = get("file", &events);
        assert_eq!(both.len(), 2);
        assert_eq!(both[0].1.start_line, 544);
        assert_eq!(both[0].1.end_line, 546);
        assert!(both[0].0.contains("check(x)"));
        assert_eq!(get("a", &events), both[..1]);
        std::fs::write(&path, format!("{source}\nfn preflight_mcp(x:i64) {{}}")).unwrap();
        assert!(get("a", &events).is_empty());
        events[0]["payload"]["action"] = json!("delete");
        assert!(get("file", &events).is_empty());
    }
}

