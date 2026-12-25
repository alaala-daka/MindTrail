use super::agent::{AgentClient, AgentError};
use serde_json::value::RawValue;
use std::{collections::BTreeMap, ops::Range, path::Path};

type Fields<'a> = BTreeMap<String, &'a RawValue>;

// Return only the command token. Never search/replace across a user's config.
fn command_token(client: AgentClient, input: &str) -> Option<(String, Range<usize>)> {
    if matches!(client, AgentClient::Codex) {
        let doc = toml_edit::Document::parse(input).ok()?;
        let server = doc.get("mcp_servers")?.get("mindtrail")?.as_table_like()?;
        if server.iter().any(|(key, _)| !matches!(key, "command" | "args" | "enabled")) {
            return None;
        }
        let token = server.get("command")?;
        return Some((token.as_str()?.to_owned(), token.span()?));
    }
    if matches!(client, AgentClient::DeepseekHarness) {
        let mut lines = input.lines();
        lines.find(|line| *line == "    - id: mcp-mindtrail")?;
        let token = lines.nth(4)?.strip_prefix("        command: ")?;
        let pos = token.as_ptr() as usize - input.as_ptr() as usize;
        return Some((serde_json::from_str(token).ok()?, pos..pos + token.len()));
    }
    let clean = super::formats::mask_jsonc(input).ok()?;
    let root: Fields = serde_json::from_str(&clean).ok()?;
    let key = match client {
        AgentClient::VsCode => "servers",
        AgentClient::Opencode => "mcp",
        _ => "mcpServers",
    };
    let servers: Fields = serde_json::from_str(root.get(key)?.get()).ok()?;
    let entry: Fields = serde_json::from_str(servers.get("mindtrail")?.get()).ok()?;
    if entry.keys().any(|key| !matches!(key.as_str(), "command" | "args" | "type" | "enabled" | "disabled")) {
        return None;
    }
    let mut token = entry.get("command")?.get();
    if matches!(client, AgentClient::Opencode) {
        let parts: Vec<&RawValue> = serde_json::from_str(token).ok()?;
        token = parts.first()?.get();
    }
    let pos = token.as_ptr() as usize - clean.as_ptr() as usize;
    Some((serde_json::from_str(token).ok()?, pos..pos + token.len()))
}

// A disconnected drive or a denied metadata query is insufficient evidence of removal.
fn missing_local_producer(old: &str) -> bool {
    use windows_sys::Win32::{Storage::FileSystem::GetDriveTypeW, System::WindowsProgramming::DRIVE_FIXED};
    let bytes = old.as_bytes();
    if !matches!(bytes, [b'A'..=b'Z' | b'a'..=b'z', b':', b'\\', ..])
        || old[3..].split('\\').any(|part| part.is_empty() || part.ends_with(['.', ' '])
            || part.contains(['/', ':', '%', '$', '*', '?', '"', '<', '>', '|']))
    {
        return false;
    }
    let drive = [bytes[0] as u16, b':' as u16, b'\\' as u16, 0];
    // SAFETY: drive is a NUL-terminated UTF-16 drive root.
    if unsafe { GetDriveTypeW(drive.as_ptr()) } != DRIVE_FIXED {
        return false;
    }
    std::fs::symlink_metadata(old).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
}

pub(super) fn plan(
    client: AgentClient,
    input: &str,
    command: &str,
    confirmed: Option<&str>,
) -> Result<(Option<String>, bool), AgentError> {
    match configure(client, input, command, confirmed) {
        Err(AgentError::MigrationRequired(old)) if missing_local_producer(&old) => {
            let change = configure(client, input, command, Some(&old))?;
            Ok((change, true))
        }
        result => result.map(|change| (change, confirmed.is_some())),
    }
}

pub(super) fn configure(
    client: AgentClient,
    input: &str,
    command: &str,
    confirmed: Option<&str>,
) -> Result<Option<String>, AgentError> {
    use AgentError::*;
    match client.configure(input, command) {
        Err(ServerConflict) => {}
        Ok(Some(_)) if confirmed.is_some() => return Err(ConfigChanged),
        other => return other,
    }
    let body = input.strip_prefix('\u{feff}').unwrap_or(input);
    let (old, span) = command_token(client, body).ok_or(ServerConflict)?;
    let path = Path::new(&old);
    if !path.is_absolute()
        || !old.replace('/', "\\").to_ascii_lowercase().ends_with(r"\producer\mindtrail-producer.exe")
        || old.chars().any(char::is_control)
        || client.configure(input, &old) != Ok(None)
    {
        return Err(ServerConflict);
    }
    match confirmed {
        None => return Err(MigrationRequired(old)),
        Some(value) if value != old => return Err(ConfigChanged),
        _ => {}
    }
    let replacement = if matches!(client, AgentClient::Codex) {
        toml_edit::Value::from(command).to_string()
    } else {
        serde_json::json!(command).to_string()
    };
    let offset = input.len() - body.len();
    let mut output = input.to_owned();
    output.replace_range(offset + span.start..offset + span.end, &replacement);
    // Reuse the client validator for queue, transport, flags and required arguments.
    if client.configure(&output, command) != Ok(None) {
        return Err(ServerConflict);
    }
    Ok(Some(output))
}

#[cfg(test)]
mod tests {
    use super::*;
    use AgentClient::*;
    use AgentError::*;
    const OLD: &str = r"C:\old release\producer\mindtrail-producer.exe";

    #[test]
    fn repair_only_missing_local_installations() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("target")
            .join(format!("mt-repair-{}", getrandom::u64().unwrap())).join("producer");
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("mindtrail-producer.exe");
        let old = exe.to_str().unwrap();
        std::fs::write(&exe, []).unwrap();
        let saved = Codex.configure("", old).unwrap().unwrap();
        assert_eq!(plan(Codex, &saved, NEW, None), Err(MigrationRequired(old.into())));
        assert_eq!(plan(Codex, &saved, old, None), Ok((None, false)));
        assert_eq!(plan(Codex, "", NEW, None), Ok((Codex.configure("", NEW).unwrap(), false)));
        std::fs::remove_file(exe.as_path()).unwrap();
        std::fs::remove_dir(&dir).unwrap();
        std::fs::remove_dir(dir.parent().unwrap()).unwrap();
        assert_eq!(plan(Codex, &saved.replace("--queue", "--other"), NEW, None), Err(ServerConflict));
        assert!(!missing_local_producer(r"\\server\share\producer\mindtrail-producer.exe"));
        for client in [Codex, ClaudeCode, DeepseekHarness, Omp, Cursor, GeminiCli, Antigravity,
            VsCode, Opencode, QoderIde, QoderCli, QoderCnIde, QoderCnCli, Workbuddy,
            WorkbuddyCodeIde, WorkbuddyCodeCli] {
            let input = client.configure("", old).unwrap().unwrap();
            let (output, updated) = plan(client, &input, NEW, None).unwrap();
            assert!(updated);
            assert_eq!(client.configure(&output.unwrap(), NEW), Ok(None));
        }
    }
    const NEW: &str = r"D:\新版 beta\producer\mindtrail-producer.exe";

    #[test]
    fn all_clients_require_confirmation_and_reconnect_idempotently() {
        for client in [Codex, ClaudeCode, DeepseekHarness, Omp, Cursor, GeminiCli, Antigravity,
            VsCode, Opencode, QoderIde, QoderCli, QoderCnIde, QoderCnCli, Workbuddy,
            WorkbuddyCodeIde, WorkbuddyCodeCli] {
            let input = format!("\u{feff}{}", client.configure("", OLD).unwrap().unwrap().replace('\n', "\r\n"));
            assert_eq!(configure(client, &input, NEW, None), Err(MigrationRequired(OLD.into())), "{}", client.queue());
            assert_eq!(configure(client, &input, NEW, Some("stale")), Err(ConfigChanged));
            let output = configure(client, &input, NEW, Some(OLD)).unwrap().unwrap();
            assert!(output.starts_with('\u{feff}'));
            assert_eq!(configure(client, &output, NEW, None), Ok(None));
            assert_eq!(configure(client, &input.replace("--queue", "--other"), NEW, Some(OLD)), Err(ServerConflict));
        }
    }

    #[test]
    fn preserves_comments_and_unrelated_commands() {
        let input = format!("{{// keep\r\n\"servers\":{{\"other\":{{\"command\":{}}},}},}}", serde_json::json!(OLD));
        let saved = VsCode.configure(&input, OLD).unwrap().unwrap();
        assert_eq!(configure(VsCode, &saved, NEW, Some(OLD)), VsCode.configure(&input, NEW));
        let edited = saved.replacen("\"type\":", "\"env\":{},\"type\":", 1);
        assert_eq!(configure(VsCode, &edited, NEW, Some(OLD)), Err(ServerConflict));
        assert_eq!(configure(Codex, "", NEW, Some(OLD)), Err(ConfigChanged));
        let custom = Codex.configure("", r"C:\other.exe").unwrap().unwrap();
        assert_eq!(configure(Codex, &custom, NEW, None), Err(ServerConflict));
    }
}
