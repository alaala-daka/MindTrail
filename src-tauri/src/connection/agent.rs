use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum AgentClient {
    Codex,
    ClaudeCode,
    DeepseekHarness,
    Omp,
    Cursor,
    GeminiCli,
    Antigravity,
    VsCode,
    Opencode,
    QoderIde,
    QoderCli,
    QoderCnIde,
    QoderCnCli,
    Workbuddy,
    WorkbuddyCodeIde,
    WorkbuddyCodeCli,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum AgentError {
    WrongWindow,
    #[cfg(not(windows))]
    UnsupportedPlatform,
    #[cfg(windows)]
    ProducerUnavailable,
    ConfigUnavailable,
    #[cfg(any(windows, test))]
    InvalidConfig,
    #[cfg(any(windows, test))]
    ServerConflict,
    #[cfg(windows)]
    MigrationRequired(String),
    #[cfg(windows)]
    ConfigChanged,
    #[cfg(windows)]
    ConfigRecovery,
}

#[derive(Serialize)]
pub(crate) struct AgentConnection {
    pub(crate) config_path: String,
    pub(crate) already_configured: bool,
    pub(crate) path_updated: bool,
    pub(crate) launch_requested: bool,
}

#[cfg(any(windows, test))]
mod config {
    use super::{AgentClient, AgentError};
    use serde_json::{Map, Value, json};
    use toml_edit::{Array, DocumentMut, Item, Table, Value as TomlValue};

    const SERVER: &str = "mindtrail";

    impl AgentClient {
        pub(crate) fn queue(self) -> &'static str {
            match self {
                Self::Codex => "codex",
                Self::ClaudeCode => "claude_code",
                Self::DeepseekHarness => "deepseek_harness",
                Self::Omp => "omp",
                Self::Cursor => "cursor",
                Self::GeminiCli => "gemini_cli",
                Self::Antigravity => "antigravity",
                Self::VsCode => "vs_code",
                Self::Opencode => "opencode",
                Self::QoderIde => "qoder_ide",
                Self::QoderCli => "qoder_cli",
                Self::QoderCnIde => "qoder_cn_ide",
                Self::QoderCnCli => "qoder_cn_cli",
                Self::Workbuddy => "workbuddy",
                Self::WorkbuddyCodeIde => "workbuddy_code_ide",
                Self::WorkbuddyCodeCli => "workbuddy_code_cli",
            }
        }

        pub(crate) fn configure(
            self,
            input: &str,
            command: &str,
        ) -> Result<Option<String>, AgentError> {
            let (bom, input) = input
                .strip_prefix('\u{feff}')
                .map_or(("", input), |text| ("\u{feff}", text));
            let args = ["mcp", "--queue", self.queue()];
            let change = match self {
                Self::Codex => configure_toml(input, command, args),
                Self::DeepseekHarness => super::super::formats::deepseek(input, command, args),
                Self::VsCode | Self::Opencode | Self::Cursor | Self::Omp | Self::GeminiCli | Self::Antigravity =>
                    super::super::formats::json_client(self, input, command, args),
                Self::ClaudeCode | Self::Workbuddy | Self::WorkbuddyCodeCli => {
                    configure_json(input, command, args, true)
                }
                _ => configure_json(input, command, args, false),
            }?;
            Ok(change.map(|text| format!("{bom}{text}")))
        }
    }

    pub(crate) fn portable_command(path: &str) -> String {
        if let Some(path) = path.strip_prefix(r"\\?\UNC\") {
            return format!(r"\\{path}");
        }
        if let Some(path) = path.strip_prefix(r"\\?\") {
            if path.as_bytes().get(1..3) == Some(b":\\") {
                return path.to_owned();
            }
        }
        path.to_owned()
    }

    fn matches_command(existing: Option<&str>, expected: &str) -> bool {
        existing.is_some_and(|path| portable_command(path).eq_ignore_ascii_case(expected))
    }

    fn configure_toml(
        input: &str,
        command: &str,
        args: [&str; 3],
    ) -> Result<Option<String>, AgentError> {
        let mut document = input
            .parse::<DocumentMut>()
            .map_err(|_| AgentError::InvalidConfig)?;
        let servers = document
            .as_table_mut()
            .entry("mcp_servers")
            .or_insert_with(|| Item::Table(Table::new()));
        let servers = servers
            .as_table_like_mut()
            .ok_or(AgentError::InvalidConfig)?;
        if let Some(server) = servers.get(SERVER) {
            let server = server.as_table_like().ok_or(AgentError::ServerConflict)?;
            let same_command =
                matches_command(server.get("command").and_then(Item::as_str), command);
            let same_args = server
                .get("args")
                .and_then(Item::as_array)
                .is_some_and(|current| current.iter().map(TomlValue::as_str).eq(args.map(Some)));
            let enabled = server
                .get("enabled")
                .is_none_or(|state| state.as_bool() == Some(true));
            return if same_command && same_args && enabled && server.get("url").is_none() {
                Ok(None)
            } else {
                Err(AgentError::ServerConflict)
            };
        }

        let mut entry = Table::new();
        entry.insert("command", toml_edit::value(command));
        entry.insert(
            "args",
            toml_edit::value(args.into_iter().collect::<Array>()),
        );
        servers.insert(SERVER, Item::Table(entry));
        Ok(Some(document.to_string()))
    }

    fn configure_json(
        input: &str,
        command: &str,
        args: [&str; 3],
        typed: bool,
    ) -> Result<Option<String>, AgentError> {
        let mut document: Map<String, Value> = if input.is_empty() {
            Map::new()
        } else {
            serde_json::from_str(input).map_err(|_| AgentError::InvalidConfig)?
        };
        let servers = document.entry("mcpServers").or_insert_with(|| json!({}));
        let servers = servers.as_object_mut().ok_or(AgentError::InvalidConfig)?;
        if let Some(server) = servers.get(SERVER) {
            let same_command =
                matches_command(server.get("command").and_then(Value::as_str), command);
            let same_args = server
                .get("args")
                .and_then(Value::as_array)
                .is_some_and(|current| current.iter().map(Value::as_str).eq(args.map(Some)));
            let stdio = server
                .get("type")
                .is_none_or(|kind| kind.as_str() == Some("stdio"));
            let enabled = server
                .get("disabled")
                .is_none_or(|state| state.as_bool() == Some(false))
                && server
                    .get("enabled")
                    .is_none_or(|state| state.as_bool() == Some(true));
            return if same_command && same_args && stdio && enabled && server.get("url").is_none() {
                Ok(None)
            } else {
                Err(AgentError::ServerConflict)
            };
        }

        let entry = if typed {
            json!({ "type": "stdio", "command": command, "args": args })
        } else {
            json!({ "command": command, "args": args })
        };
        servers.insert(SERVER.to_owned(), entry);
        serde_json::to_string_pretty(&document)
            .map(|text| Some(format!("{text}\n")))
            .map_err(|_| AgentError::InvalidConfig)
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        const COMMAND: &str = r"C:\用户文件\MindTrail\mindtrail-producer.exe";

        #[test]
        fn codex_preserves_other_servers_and_is_idempotent() {
            for input in [
                "# keep\n[mcp_servers.other]\nurl = \"https://example.org/mcp\"\n",
                "mcp_servers = { other = { url = \"https://example.org/mcp\" } }\n",
            ] {
                let output = AgentClient::Codex
                    .configure(input, COMMAND)
                    .unwrap()
                    .unwrap();
                if input.starts_with('#') {
                    assert!(output.contains("# keep"));
                }
                let parsed = output.parse::<DocumentMut>().unwrap();
                assert_eq!(
                    parsed["mcp_servers"]["other"]["url"].as_str(),
                    Some("https://example.org/mcp")
                );
                assert_eq!(AgentClient::Codex.configure(&output, COMMAND), Ok(None));
            }
        }

        #[test]
        fn json_clients_keep_settings_and_use_distinct_queues() {
            let input = r#"{"projects":{"C:/work":{"mcpServers":{"other":{}}}},"mcpServers":{"existing":{"command":"tool"}}}"#;
            let mut queues = std::collections::HashSet::new();
            for client in [
                AgentClient::ClaudeCode,
                AgentClient::Omp,
                AgentClient::Cursor,
                AgentClient::GeminiCli,
                AgentClient::Antigravity,
                AgentClient::QoderIde,
                AgentClient::QoderCli,
                AgentClient::QoderCnIde,
                AgentClient::QoderCnCli,
                AgentClient::Workbuddy,
                AgentClient::WorkbuddyCodeIde,
                AgentClient::WorkbuddyCodeCli,
            ] {
                let output = client.configure(input, COMMAND).unwrap().unwrap();
                let data: Value = serde_json::from_str(&output).unwrap();
                assert_eq!(data["mcpServers"]["existing"]["command"], "tool");
                assert!(data["projects"]["C:/work"]["mcpServers"]["other"].is_object());
                assert_eq!(data["mcpServers"]["mindtrail"]["command"], COMMAND);
                assert!(
                    queues.insert(
                        data["mcpServers"]["mindtrail"]["args"][2]
                            .as_str()
                            .unwrap()
                            .to_owned()
                    )
                );
                assert_eq!(client.configure(&output, COMMAND), Ok(None));
            }
        }

        #[test]
        fn invalid_configs_and_conflicts_are_not_rewritten() {
            assert_eq!(
                AgentClient::Codex.configure("mcp_servers = 3", COMMAND),
                Err(AgentError::InvalidConfig)
            );
            assert_eq!(
                AgentClient::Codex.configure(
                    "[mcp_servers.mindtrail]\nurl = 'https://example.org'",
                    COMMAND
                ),
                Err(AgentError::ServerConflict)
            );
            assert_eq!(
                AgentClient::Workbuddy.configure(r#"{"mcpServers": []}"#, COMMAND),
                Err(AgentError::InvalidConfig)
            );
            assert_eq!(
                AgentClient::Workbuddy.configure(
                    r#"{"mcpServers":{"mindtrail":{"command":"other"}}}"#,
                    COMMAND
                ),
                Err(AgentError::ServerConflict)
            );
        }

        #[test]
        fn accepts_the_existing_windows_codex_configuration() {
            let previous = format!(
                r#"[mcp_servers.mindtrail]
command = '\\?\{COMMAND}'
args = ["mcp", "--queue", "codex"]
"#
            );
            assert_eq!(AgentClient::Codex.configure(&previous, COMMAND), Ok(None));
        }
    }
}

#[cfg(windows)]
pub(crate) use config::portable_command;
