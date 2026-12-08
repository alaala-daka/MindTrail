use super::{agent_types::*, source::worktree::{relative, Worktree}};
use serde_json::{json, Map, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    time::Instant,
};
use tokio::sync::watch;

const MAX_EVIDENCE_FILES: usize = 256;
const MAX_EVIDENCE_BYTES: usize = 16 * 1024 * 1024;

pub struct Evidence {
    pub fingerprint: String,
    pub trigger: u64,
    pub missing: Vec<Missing>,
    pub events: Vec<(Reference, Value)>,
    pub locations: BTreeSet<Location>,
}

pub fn project(node: &str, events: &[Value], api_only: bool,
    mut valid: impl FnMut(&Location) -> AgentResult<bool>)
    -> AgentResult<Evidence> {
    let mut outgoing = BTreeSet::new();
    let mut incoming = BTreeSet::new();
    for e in events.iter().filter(|e| e["type"] == "call.edge") {
        let p = &e["payload"];
        if p["from"] == node {
            outgoing.insert(p["to"].as_str().ok_or("invalid_context")?);
        }
        if p["to"] == node {
            incoming.insert(p["from"].as_str().ok_or("invalid_context")?);
        }
    }
    let mut present = false;
    let mut purpose = false;
    let mut by_node: BTreeMap<&str, BTreeSet<Location>> = BTreeMap::new();
    let mut rows: BTreeMap<String, (u64, String, Value)> = BTreeMap::new();
    let mut restored_at = BTreeMap::new();
    let mut deleted = BTreeSet::new();
    for e in events {
        let p = &e["payload"];
        let kind = e["type"].as_str().ok_or("invalid_context")?;
        let seq = e["seq"].as_u64().ok_or("invalid_context")?;
        let id = super::snapshot::event_node(e).unwrap_or("");
        let scope = id == node || outgoing.contains(id);
        if kind != "call.edge" && !scope &&
                (api_only || !incoming.contains(id)) {
            continue;
        }
        let relevant = kind == "call.edge" || scope;
        if id == node && kind != "call.edge" &&
                (!api_only || kind == "api.expose") {
            present = true;
        }
        if id == node && kind == "api.expose" &&
                p["summary"].as_str().is_some_and(|s| !s.trim().is_empty()) {
            purpose = true;
        }
        let mut data = Map::new();
        for key in ["id", "from", "to", "capabilityId"] {
            if let Some(id) = p[key].as_str() {
                data.insert(key.into(), id.into());
            }
        }
        for key in
            ["kind", "signature", "summary", "purpose", "action", "title",
                    "goal", "quote", "context"] {
            if let Some(s) =
                    p[key].as_str().map(str::trim).filter(|s| !s.is_empty()) {
                data.insert(key.into(), s.into());
            }
        }
        if let Some(path) = p["path"].as_str().and_then(relative) {
            data.insert("path".into(), path.clone().into());
            if let Some(first) = p["startLine"].as_u64().filter(|n| *n > 0) {
                let last = p["endLine"].as_u64().unwrap_or(first);
                if last >= first {
                    data.insert("startLine".into(), first.into());
                    data.insert("endLine".into(), last.into());
                    if scope && p["action"] != "delete" {
                        by_node.entry(id).or_default().insert(Location {
                                path,
                                start_line: first,
                                end_line: last,
                            });
                    }
                }
            }
        }
        if scope && kind == "file.change" {
            if p["action"] == "delete" {
                by_node.remove(id);
                if deleted.insert(id) { restored_at.insert(id, seq); }
            } else if deleted.remove(id) { restored_at.insert(id, seq); }
        }
        let value = json!({"type":kind,"payload":data});
        // The incoming caller's own reports provide extra model context only.
        let key = format!("{}{}",if relevant{"1"}else{"0"},value);
        rows.entry(key).or_insert((seq, id.to_owned(), value));
    }
    if !present { return Err("invalid_context"); }
    let locations: BTreeSet<_> = by_node.into_values().flatten().collect();
    let mut effective = Vec::new();
    for location in &locations {
        if valid(location)? { effective.push(location); }
    }
    let mut missing = Vec::new();
    if !purpose { missing.push(Missing::Purpose); }
    if effective.is_empty() { missing.push(Missing::Implementation); }
    let semantic: Vec<_> =
        rows.iter().filter(|(k, _)|
                        k.starts_with('1')).map(|(_, (_, _, v))| v).collect();
    let trigger =
        rows.iter().filter(|(k, _)|
                                    k.starts_with('1')).map(|(_, v)|
                                v.0).chain(restored_at.values().copied()).max().ok_or("invalid_context")?;
    let fingerprint =
        digest(&serde_json::to_vec(&json!(["mindtrail-interface-v1",node,semantic,effective,missing])).map_err(|_|
                            "invalid_context")?);
    let mut selected: Vec<_> = rows.into_values().collect();
    selected.sort_by_key(|(seq, id, _)|
            (id != node, std::cmp::Reverse(*seq)));
    let mut events = Vec::new();
    let mut budget = 24 * 1024;
    for (seq, node_id, v) in selected {
        let n = v.to_string().len();
        if n > budget { continue; }
        budget -= n;
        events.push((Reference::Event { id: opaque_id()?, seq, node_id }, v));
        if events.len() == 32 { break; }
    }
    Ok(Evidence { fingerprint, trigger, missing, events, locations })
}

pub fn check_budget(cancel: &watch::Receiver<bool>, deadline: Instant)
    -> AgentResult<()> {
    if Instant::now() >= deadline { return Err("timeout"); }
    if *cancel.borrow() || cancel.has_changed().is_err() {
        return Err("cancelled");
    }
    Ok(())
}

pub fn location_check<'a>(tree: Option<&'a Worktree>,
    cancel: &'a watch::Receiver<bool>, deadline: Instant)
    -> impl FnMut(&Location) -> AgentResult<bool> + 'a {
    location_check_with_limits(tree, cancel, deadline, MAX_EVIDENCE_FILES, MAX_EVIDENCE_BYTES)
}

fn location_check_with_limits<'a>(
    tree: Option<&'a Worktree>,
    cancel: &'a watch::Receiver<bool>,
    deadline: Instant,
    max_files: usize,
    mut remaining_bytes: usize,
) -> impl FnMut(&Location) -> AgentResult<bool> + 'a {
    let mut lengths: BTreeMap<String, Option<u64>> = BTreeMap::new();
    move |loc| {
        check_budget(cancel, deadline)?;
        let Some(tree) = tree else { return Ok(true) };
        if let Some(lines) = lengths.get(&loc.path) {
            return Ok(lines.is_some_and(|n| n >= loc.end_line));
        }
        if lengths.len() >= max_files || remaining_bytes == 0 {
            return Err("input_too_large");
        }
        let lines = tree.line_count(&loc.path, &mut remaining_bytes)?;
        check_budget(cancel, deadline)?;
        lengths.insert(loc.path.clone(), lines);
        Ok(lines.is_some_and(|n| n >= loc.end_line))
    }
}
pub fn checked_locations(tree: &Worktree, locations: &BTreeSet<Location>,
    cancel: &watch::Receiver<bool>, deadline: Instant)
    -> AgentResult<BTreeSet<Location>> {
    let mut check = location_check(Some(tree), cancel, deadline);
    let mut valid = BTreeSet::new();
    for location in locations {
        if check(location)? { valid.insert(location.clone()); }
    }
    Ok(valid)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn purpose_implementation_duplicates_edges_deletion_and_restore() {
        fn ev(seq: u64, kind: &str, p: Value) -> Value {
            json!({"seq":seq,"type":kind,"payload":p})
        }
        let api = |seq, p: Value| ev(seq, "api.expose", p);
        let base = json!({"id":"a","kind":"fn","signature":"foo()"});
        let mut e = vec![api(2,base.clone())];
        let initial = project("a", &e, true, |_| Ok(true)).unwrap();
        e.push(api(3, json!({"id":"other","kind":"fn","signature":"bar()"})));
        e.push(api(4, base.clone()));
        let same = project("a", &e, true, |_| Ok(true)).unwrap();
        assert_eq!(same.fingerprint,initial.fingerprint);
        assert_eq!(same.trigger,2);
        let mut p = base;
        p["summary"] = "purpose".into();
        e.push(api(5, p));
        assert_eq!(project("a",&e,true,|_|Ok(true)).unwrap().missing,vec![Missing::Implementation]);
        let file =
            json!({"id":"f","path":"src/f.rs","action":"modify","startLine":2});
        e.push(ev(6, "file.change", file.clone()));
        let edge = json!({"from":"a","to":"f","kind":"calls"});
        e.push(ev(7, "call.edge", edge.clone()));
        e.push(ev(8, "call.edge", edge));
        let linked = project("a", &e, true, |_| Ok(true)).unwrap();
        assert!(linked.missing.is_empty());
        assert_eq!(linked.trigger,7);
        e.push(ev(9, "file.change",
                json!({"id":"f","path":"src/f.rs","action":"delete"})));
        assert_eq!(project("a",&e,true,|_|Ok(true)).unwrap().missing,vec![Missing::Implementation]);
        e.push(ev(10, "file.change", file));
        assert_eq!(project("a",&e,true,|_|Ok(true)).unwrap().trigger,10);
    }

    #[test]
    fn location_checks_stop_on_cancellation_and_timeout() {
        let fixture = crate::semantic::agent::tests::Fixture::new();
        let tree = Worktree::confirm(fixture.root.to_str().unwrap()).unwrap();
        let (stop, token) = watch::channel(false);
        let location =
            Location { path: "route.rs".into(), start_line: 1, end_line: 2 };
        let deadline = Instant::now() + std::time::Duration::from_secs(5);
        let mut check = location_check(Some(&tree), &token, deadline);
        assert_eq!(check(&location), Ok(true));
        stop.send_replace(true);
        assert_eq!(check(&location), Err("cancelled"));
        assert_eq!(location_check(Some(&tree), &token,
        Instant::now())(&location), Err("timeout"));
    }

    #[test]
    fn location_budget_is_shared_across_prefixes_and_never_reports_false_missing() {
        let fixture = crate::semantic::agent::tests::Fixture::new();
        std::fs::write(fixture.root.join("a.rs"), "α\n").unwrap();
        std::fs::write(fixture.root.join("b.rs"), "b\n").unwrap();
        let tree = Worktree::confirm(fixture.root.to_str().unwrap()).unwrap();
        let (_stop, token) = watch::channel(false);
        let deadline = Instant::now() + std::time::Duration::from_secs(5);
        let events = [
            json!({"seq":2,"type":"api.expose","payload":{"id":"a","kind":"fn","signature":"f()","summary":"purpose","path":"a.rs","startLine":1}}),
            json!({"seq":3,"type":"api.expose","payload":{"id":"a","kind":"fn","signature":"f()","path":"b.rs","startLine":1}}),
        ];
        for (file_limit, byte_limit) in [(1, 100), (100, 4)] {
            let mut check = location_check_with_limits(Some(&tree), &token, deadline, file_limit, byte_limit);
            let first = project("a", &events[..1], true, &mut check).unwrap();
            assert!(first.missing.is_empty());
            let repeated = project("a", &events[..1], true, &mut check).unwrap();
            assert_eq!(repeated.fingerprint, first.fingerprint);
            assert!(matches!(project("a", &events, true, &mut check), Err("input_too_large")));
        }
        assert!(project("a", &events, true, location_check(Some(&tree), &token, deadline)).unwrap().missing.is_empty());
    }
}
