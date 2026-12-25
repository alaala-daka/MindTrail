use super::agent::{AgentClient, AgentError};
use serde_json::{Value, json, value::RawValue};
use std::collections::BTreeMap;

type Change = Result<Option<String>, AgentError>;

pub(super) fn deepseek(input: &str, command: &str, args: [&str; 3]) -> Change {
    // Cordis applies a sequence of patches. Keep existing tags (including !!js)
    // and comments verbatim, without evaluating the user's profile.
    let entry = format!(
        "- insert:\n    - id: mcp-mindtrail\n      name: '@deepseek-ai/dsh-mcp-client'\n      config:\n        serverName: mindtrail\n        transport: stdio\n        command: {}\n        args: {}",
        json!(command), json!(args)
    );
    let normalized = input.replace("\r\n", "\n");
    let mut empty_array = false;
    let mut seen = false;
    for line in normalized.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') { continue; }
        if line.trim_end() == "[]" && !seen {
            empty_array = true;
        } else if empty_array || (!line.starts_with("- ") && (!seen || !line.starts_with(' '))) {
            return Err(AgentError::InvalidConfig);
        }
        seen = true;
    }
    let mut found = false;
    let mut lines = normalized.lines().peekable();
    while let Some(line) = lines.next() {
        if line == "- insert:" && lines.peek() == Some(&"    - id: mcp-mindtrail") {
            if found || !entry.lines().skip(1).all(|expected| lines.next() == Some(expected)) {
                return Err(AgentError::ServerConflict);
            }
            found = true;
        } else if !line.trim_start().starts_with('#') && line.to_ascii_lowercase().contains("mindtrail") {
            return Err(AgentError::ServerConflict);
        }
    }
    if found { return Ok(None); }
    let nl = if input.contains("\r\n") { "\r\n" } else { "\n" };
    let entry = entry.replace('\n', nl);
    if empty_array {
        let mut output = input.to_owned();
        let offset = input.lines().find(|l| l.trim_end() == "[]").ok_or(AgentError::InvalidConfig)?;
        let start = offset.as_ptr() as usize - input.as_ptr() as usize;
        output.replace_range(start..start + 2, &entry);
        return Ok(Some(output));
    }
    let sep = if input.is_empty() || input.ends_with('\n') { "" } else { nl };
    Ok(Some(format!("{input}{sep}{entry}{nl}")))
}

// Mask JSONC syntax without moving any byte offsets. Only the new member is
// spliced into the original file, preserving comments, formatting and numbers.
pub(super) fn mask_jsonc(input: &str) -> Result<String, AgentError> {
    let mut bytes = input.as_bytes().to_vec();
    let mut i = 0;
    let mut comma = None;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => {
                comma = None;
                i += 1;
                while i < bytes.len() && bytes[i] != b'"' {
                    i += if bytes[i] == b'\\' { 2 } else { 1 };
                }
            }
            b'/' if bytes.get(i + 1) == Some(&b'/') => {
                while i < bytes.len() && !matches!(bytes[i], b'\r' | b'\n') {
                    bytes[i] = b' ';
                    i += 1;
                }
                continue;
            }
            b'/' if bytes.get(i + 1) == Some(&b'*') => {
                let end = input[i + 2..].find("*/").ok_or(AgentError::InvalidConfig)? + i + 4;
                bytes[i..end].fill(b' ');
                i = end;
                continue;
            }
            b',' => comma = Some(i),
            b'}' | b']' => {
                if let Some(pos) = comma.take() { bytes[pos] = b' '; }
            }
            c if c.is_ascii_whitespace() => (),
            _ => comma = None,
        }
        i += 1;
    }
    String::from_utf8(bytes).map_err(|_| AgentError::InvalidConfig)
}

pub(super) fn json_client(client: AgentClient, input: &str, command: &str, args: [&str; 3]) -> Change {
    let (key, entry) = match client {
        AgentClient::VsCode => ("servers", json!({"type":"stdio","command":command,"args":args})),
        AgentClient::Opencode => ("mcp", json!({"type":"local","command":[command,args[0],args[1],args[2]],"enabled":true})),
        _ => ("mcpServers", json!({"command":command,"args":args})),
    };
    let input = if input.trim().is_empty() { "{}" } else { input };
    let clean = if matches!(client, AgentClient::VsCode | AgentClient::Opencode | AgentClient::Cursor) {
        mask_jsonc(input)?
    } else {
        input.to_owned()
    };
    let root: BTreeMap<String, &RawValue> = serde_json::from_str(&clean).map_err(|_| AgentError::InvalidConfig)?;
    let (object, member, empty) = if let Some(raw) = root.get(key) {
        let servers: BTreeMap<String, Value> = serde_json::from_str(raw.get()).map_err(|_| AgentError::InvalidConfig)?;
        if let Some(old) = servers.get("mindtrail") {
            let valid = old.get("command") == entry.get("command")
                && old.get("args") == entry.get("args")
                && match client {
                    AgentClient::Opencode => old.get("type").and_then(Value::as_str) == Some("local"),
                    _ => old.get("type").is_none_or(|v| v == "stdio"),
                }
                && old.get("enabled").is_none_or(|v| v == true)
                && old.get("disabled").is_none_or(|v| v == false)
                && ["url", "httpUrl", "serverUrl"].iter().all(|k| old.get(k).is_none());
            return if valid { Ok(None) } else { Err(AgentError::ServerConflict) };
        }
        (raw.get(), format!("\"mindtrail\": {entry}"), servers.is_empty())
    } else {
        (clean.trim_start(), format!("\"{key}\": {{\"mindtrail\": {entry}}}"), root.is_empty())
    };
    let pos = object.as_ptr() as usize - clean.as_ptr() as usize + 1;
    let mut result = input.to_owned();
    let nl = if input.contains("\r\n") { "\r\n" } else { "\n" };
    let indent = if root.contains_key(key) { "    " } else { "  " };
    let end = if empty { nl } else { "," };
    result.insert_str(pos, &format!("{nl}{indent}{member}{end}"));
    Ok(Some(result))
}

#[cfg(test)]
mod tests {
    use super::*;
    const EXE: &str = r"C:\中文 目录\MindTrail\producer.exe";

    #[test]
    fn harness_keeps_other_patches_and_rejects_conflicts() {
        let apply = |s: &str| AgentClient::DeepseekHarness.configure(s, EXE);
        for input in ["", "# []\n[]\n", "# keep\r\n- id: example\r\n  config: !!js true\r\n"] {
            let result = apply(input).unwrap().unwrap();
            assert!(result.contains("serverName: mindtrail"));
            assert!(result.contains(r#"args: ["mcp","--queue","deepseek_harness"]"#));
            assert!(result.contains(&json!(EXE).to_string()));
            if input.contains("!!js") { assert!(result.starts_with(input)); }
            if input.starts_with("# []") { assert!(result.starts_with("# []\n- insert:")); }
            assert_eq!(apply(&result), Ok(None));
            assert_eq!(apply(&result.replace("stdio", "invalid")), Err(AgentError::ServerConflict));
        }
        assert_eq!(apply("other: true"), Err(AgentError::InvalidConfig));
        assert_eq!(apply("- id: mcp-mindtrail"), Err(AgentError::ServerConflict));
    }

    #[test]
    fn jsonc_keeps_comments_and_executable_arrays() {
        for (client, key) in [(AgentClient::VsCode,"servers"), (AgentClient::Opencode,"mcp"), (AgentClient::Cursor,"mcpServers")] {
            let original = format!("\u{feff}{{/* 保留 */\"{key}\":{{\n// before\n\"old\":{{\"url\":\"https://example.org/*\"}},}},}}");
            let result = client.configure(&original, EXE).unwrap().unwrap();
            assert!(result.starts_with("\u{feff}{/* 保留 */"));
            assert!(result.contains("// before"));
            let value: Value = serde_json::from_str(&mask_jsonc(&result[3..]).unwrap()).unwrap();
            assert_eq!(value[key]["old"]["url"], "https://example.org/*");
            let item = &value[key]["mindtrail"];
            if key == "mcp" {
                assert_eq!(item["command"], json!([EXE,"mcp","--queue","opencode"]));
                assert_eq!(item["type"], "local");
            } else {
                assert_eq!(item["command"], EXE);
                assert_eq!(item["args"][2], client.queue());
            }
            assert_eq!(client.configure(&result, EXE), Ok(None));
            assert_eq!(client.configure(&result, "another"), Err(AgentError::ServerConflict));
            assert_eq!(client.configure("{/* bad", EXE), Err(AgentError::InvalidConfig));
        }
    }

    #[test]
    fn client_ids_match_queues_and_accept_empty_config() {
        for id in ["deepseek_harness", "omp", "cursor", "gemini_cli", "antigravity", "vs_code", "opencode"] {
            let client: AgentClient = serde_json::from_value(json!(id)).unwrap();
            assert_eq!(client.queue(), id);
            let output = client.configure("", EXE).unwrap().unwrap();
            assert_eq!(client.configure(&output, EXE), Ok(None));
        }
    }
}
