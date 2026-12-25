use super::agent::{AgentClient, AgentConnection, AgentError, portable_command};
use crate::distribution;
use std::{
    env, fs,
    io::{self, Read, Write},
    os::windows::{ffi::OsStrExt, fs::MetadataExt, process::CommandExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::Mutex,
    thread,
    time::{Duration, Instant},
};
use tauri::Manager;
use windows_sys::Win32::{
    Storage::FileSystem::{
        FILE_ATTRIBUTE_REPARSE_POINT, MOVEFILE_WRITE_THROUGH, MoveFileExW, ReplaceFileW,
    },
    System::Threading::{CREATE_NEW_CONSOLE, CREATE_NO_WINDOW},
};

const MAX_CONFIG_BYTES: u64 = 32 * 1024 * 1024;
static CONFIG_WRITE: Mutex<()> = Mutex::new(());

pub(super) fn connect(
    app: &tauri::AppHandle,
    client: AgentClient,
    migrate_from: Option<&str>,
) -> Result<AgentConnection, AgentError> {
    let producer = distribution::producer_path(app).map_err(|_| AgentError::ProducerUnavailable)?;
    let command = portable_command(producer.to_str().ok_or(AgentError::ProducerUnavailable)?);
    let home = app
        .path()
        .home_dir()
        .map_err(|_| AgentError::ConfigUnavailable)?;
    let roaming = app
        .path()
        .config_dir()
        .map_err(|_| AgentError::ConfigUnavailable)?;
    let path = config_path(client, &home, &roaming)?;
    let config_path = path
        .to_str()
        .ok_or(AgentError::ConfigUnavailable)?
        .to_owned();
    let (already_configured, path_updated) = {
        let _guard = CONFIG_WRITE
            .lock()
            .map_err(|_| AgentError::ConfigUnavailable)?;
        let previous = read_config(&path)?;
        let input = std::str::from_utf8(previous.as_deref().unwrap_or_default())
            .map_err(|_| AgentError::InvalidConfig)?;
        let (change, updated) = super::migration::plan(client, input, &command, migrate_from)?;
        match change {
            Some(content) => {
                write_config(&path, previous.as_deref(), &content)?;
                (false, updated)
            }
            None => (true, false),
        }
    };

    Ok(AgentConnection {
        config_path,
        already_configured,
        path_updated,
        launch_requested: launch(client, &home, &roaming),
    })
}

fn config_path(client: AgentClient, home: &Path, roaming: &Path) -> Result<PathBuf, AgentError> {
    let path = match client {
        AgentClient::Codex => {
            configured_directory("CODEX_HOME", || home.join(".codex")).join("config.toml")
        }
        AgentClient::ClaudeCode => {
            configured_directory("CLAUDE_CONFIG_DIR", || home.to_path_buf()).join(".claude.json")
        }
        AgentClient::DeepseekHarness => configured_directory("DSH_HOME", || home.join(".dsh"))
            .join("cordis.patch.yml"),
        AgentClient::Omp => configured_directory("OMP_CODING_AGENT_DIR", || home.join(".omp/agent"))
            .join("mcp.json"),
        AgentClient::Cursor => home.join(".cursor/mcp.json"),
        AgentClient::GeminiCli => home.join(".gemini/settings.json"),
        AgentClient::Antigravity => home.join(".gemini/config/mcp_config.json"),
        AgentClient::VsCode => roaming.join("Code/User/mcp.json"),
        AgentClient::Opencode => {
            let dir = configured_directory("XDG_CONFIG_HOME", || home.join(".config")).join("opencode");
            let json = dir.join("opencode.json");
            let jsonc = dir.join("opencode.jsonc");
            match (json.try_exists(), jsonc.try_exists()) {
                (Ok(true), Ok(true)) => return Err(AgentError::ServerConflict),
                (Ok(false), Ok(true)) => jsonc,
                (Ok(_), Ok(false)) => json,
                _ => return Err(AgentError::ConfigUnavailable),
            }
        }
        AgentClient::QoderIde => roaming.join("Qoder/SharedClientCache/mcp.json"),
        AgentClient::QoderCli => home.join(".qoder/settings.json"),
        AgentClient::QoderCnIde => home.join(".qoder-cn/mcp.json"),
        AgentClient::QoderCnCli => home.join(".qoder-cn/settings.json"),
        AgentClient::Workbuddy => home.join(".workbuddy/mcp.json"),
        AgentClient::WorkbuddyCodeIde => home.join(".codebuddy/mcp.json"),
        AgentClient::WorkbuddyCodeCli => {
            configured_directory("CODEBUDDY_CONFIG_DIR", || home.join(".codebuddy"))
                .join(".mcp.json")
        }
    };
    if path.is_absolute() {
        Ok(path)
    } else {
        Err(AgentError::ConfigUnavailable)
    }
}

fn configured_directory(name: &str, default: impl FnOnce() -> PathBuf) -> PathBuf {
    env::var_os(name)
        .filter(|path| !path.is_empty())
        .map_or_else(default, PathBuf::from)
}

fn read_config(path: &Path) -> Result<Option<Vec<u8>>, AgentError> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(AgentError::ConfigUnavailable),
    };
    if !meta.is_file() || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(AgentError::ConfigUnavailable);
    }
    let file = fs::File::open(path).map_err(|_| AgentError::ConfigUnavailable)?;
    let mut contents = Vec::new();
    file.take(MAX_CONFIG_BYTES + 1)
        .read_to_end(&mut contents)
        .map_err(|_| AgentError::ConfigUnavailable)?;
    if contents.len() as u64 > MAX_CONFIG_BYTES {
        return Err(AgentError::ConfigUnavailable);
    }
    Ok(Some(contents))
}

fn write_config(path: &Path, previous: Option<&[u8]>, content: &str) -> Result<(), AgentError> {
    if content.len() as u64 > MAX_CONFIG_BYTES {
        return Err(AgentError::ConfigUnavailable);
    }
    let parent = path.parent().ok_or(AgentError::ConfigUnavailable)?;
    fs::create_dir_all(parent).map_err(|_| AgentError::ConfigUnavailable)?;
    let mut random = [0; 16];
    getrandom::fill(&mut random).map_err(|_| AgentError::ConfigUnavailable)?;
    let temp = parent.join(format!(
        ".mindtrail-mcp-{:032x}.tmp",
        u128::from_be_bytes(random)
    ));
    let backup = temp.with_extension("bak");
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)
        .map_err(|_| AgentError::ConfigUnavailable)?;

    let written = file
        .write_all(content.as_bytes())
        .and_then(|()| file.sync_all());
    drop(file);
    let result = written
        .map_err(|_| AgentError::ConfigUnavailable)
        .and_then(|()| {
            if read_config(path)?.as_deref() != previous {
                return Err(AgentError::ConfigChanged);
            }
            let from: Vec<u16> = temp.as_os_str().encode_wide().chain([0]).collect();
            let to: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
            let recovery: Vec<u16> = backup.as_os_str().encode_wide().chain([0]).collect();
            // ReplaceFileW retains the existing config's ACL. For new configs, reject an intervening creation.
            // Both paths are NUL-terminated and remain valid for the call.
            let replaced = unsafe {
                if previous.is_some() {
                    ReplaceFileW(
                        to.as_ptr(),
                        from.as_ptr(),
                        recovery.as_ptr(),
                        0,
                        std::ptr::null_mut(),
                        std::ptr::null_mut(),
                    )
                } else {
                    MoveFileExW(from.as_ptr(), to.as_ptr(), MOVEFILE_WRITE_THROUGH)
                }
            };
            if replaced == 0 {
                let error = io::Error::last_os_error();
                if previous.is_some() && backup.is_file() {
                    // Restore the old name if the replacement stopped after it moved the original.
                    if unsafe {
                        MoveFileExW(recovery.as_ptr(), to.as_ptr(), MOVEFILE_WRITE_THROUGH)
                    } == 0
                    {
                        return Err(AgentError::ConfigRecovery);
                    }
                }
                if error.kind() == io::ErrorKind::AlreadyExists {
                    return Err(AgentError::ConfigChanged);
                }
                return Err(AgentError::ConfigUnavailable);
            }
            if previous.is_some() {
                let _ = fs::remove_file(backup);
            }
            Ok(())
        });
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}

fn launch(client: AgentClient, home: &Path, roaming: &Path) -> bool {
    match client {
        AgentClient::Codex => launch_start_menu("Codex") || launch_cli("codex", home, roaming),
        AgentClient::ClaudeCode => launch_cli("claude", home, roaming),
        AgentClient::DeepseekHarness => launch_start_menu("DeepSeek Harness") || launch_cli("dsh", home, roaming),
        AgentClient::Omp => launch_cli("omp", home, roaming),
        AgentClient::Cursor => launch_start_menu("Cursor") || launch_cli("cursor", home, roaming),
        AgentClient::GeminiCli => launch_cli("gemini", home, roaming),
        AgentClient::Antigravity => launch_start_menu("Antigravity IDE")
            || launch_start_menu("Google Antigravity IDE")
            || launch_cli("antigravity-ide", home, roaming),
        AgentClient::VsCode => launch_start_menu("Visual Studio Code") || launch_cli("code", home, roaming),
        AgentClient::Opencode => launch_start_menu("OpenCode") || launch_cli("opencode", home, roaming),
        AgentClient::QoderIde => launch_start_menu("Qoder"),
        AgentClient::QoderCli => launch_cli("qoder", home, roaming),
        AgentClient::QoderCnIde => launch_start_menu("Qoder CN"),
        AgentClient::QoderCnCli => launch_cli("qodercn", home, roaming),
        AgentClient::Workbuddy => launch_start_menu("WorkBuddy"),
        AgentClient::WorkbuddyCodeIde => {
            launch_start_menu("WorkBuddy Code") || launch_start_menu("CodeBuddy")
        }
        AgentClient::WorkbuddyCodeCli => launch_cli("codebuddy", home, roaming),
    }
}

fn launch_cli(name: &str, home: &Path, roaming: &Path) -> bool {
    let path = env::var_os("PATH").unwrap_or_default();
    let directories = env::split_paths(&path).chain([home.join(".local/bin"), roaming.join("npm")]);
    let executable = directories
        .filter(|dir| dir.is_absolute())
        .flat_map(|dir| {
            [
                dir.join(format!("{name}.exe")),
                dir.join(format!("{name}.cmd")),
            ]
        })
        .find(|path| path.is_file());
    executable.is_some_and(|path| {
        Command::new(path)
            .current_dir(home)
            .creation_flags(CREATE_NEW_CONSOLE)
            .spawn()
            .is_ok()
    })
}

fn launch_start_menu(app_name: &str) -> bool {
    const SCRIPT: &str = r#"
        $ErrorActionPreference = 'Stop'
        $app = Get-StartApps | Where-Object { $_.Name -eq $env:MINDTRAIL_AGENT_START_NAME } | Select-Object -First 1
        if (!$app) { exit 1 }
        Start-Process -FilePath (Join-Path $env:SystemRoot 'explorer.exe') -ArgumentList ('"shell:AppsFolder\' + $app.AppID + '"')
    "#;
    let Some(system_root) = env::var_os("SystemRoot")
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute())
    else {
        return false;
    };
    let shell = system_root.join("System32/WindowsPowerShell/v1.0/powershell.exe");
    let Ok(mut child) = Command::new(shell)
        .args(["-NoProfile", "-NonInteractive", "-Command", SCRIPT])
        .env("MINDTRAIL_AGENT_START_NAME", app_name)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
    else {
        return false;
    };

    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(50)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portable_upgrade_updates_only_the_confirmed_command_on_disk() {
        let root = env::temp_dir().join(format!("mt-upgrade-{}", getrandom::u64().unwrap()));
        let path = root.join("config.toml");
        let old = r"C:\old\producer\mindtrail-producer.exe";
        let new = r"D:\new\producer\mindtrail-producer.exe";
        let client = AgentClient::Codex;
        let source = format!(
            "# keep
[mcp_servers.other]
command = '{old}'
[mcp_servers.mindtrail]
command = '{old}' # keep
args = ['mcp', '--queue', 'codex']
"
        );
        write_config(&path, None, &source).unwrap();
        let bytes = read_config(&path).unwrap().unwrap();
        let input = std::str::from_utf8(&bytes).unwrap();
        let configure = super::super::migration::configure;
        assert_eq!(configure(client, input, new, None), Err(AgentError::MigrationRequired(old.into())));
        let output = configure(client, input, new, Some(old)).unwrap().unwrap();
        write_config(&path, Some(&bytes), &output).unwrap();
        let saved = fs::read_to_string(&path).unwrap();
        assert!(saved.starts_with(source.split("[mcp_servers.mindtrail]").next().unwrap()));
        assert!(saved.contains(" # keep\nargs"));
        assert_eq!(client.configure(&saved, new), Ok(None));
        assert_eq!(write_config(&path, Some(&bytes), &source), Err(AgentError::ConfigChanged));
        assert_eq!(fs::read_to_string(&path).unwrap(), saved);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn antigravity_writes_only_its_global_mcp_file() {
        let home = env::temp_dir().join(format!("mt-antigravity-{}", getrandom::u64().unwrap()));
        let gemini = config_path(AgentClient::GeminiCli, &home, &home).unwrap();
        let client = AgentClient::Antigravity;
        let path = config_path(client, &home, &home).unwrap();
        assert_eq!(path, home.join(".gemini/config/mcp_config.json"));
        fs::create_dir_all(gemini.parent().unwrap()).unwrap();
        fs::write(&gemini, r#"{"theme":"dark"}"#).unwrap();
        let command = r"C:\Program Files\MindTrail\producer.exe";
        let config = client.configure("", command).unwrap().unwrap();
        write_config(&path, None, &config).unwrap();
        let saved = fs::read_to_string(path).unwrap();
        assert_eq!(client.configure(&saved, command), Ok(None));
        assert_eq!(fs::read_to_string(gemini).unwrap(), r#"{"theme":"dark"}"#);
        let other = r#"{"mcpServers":{"mindtrail":{"serverUrl":"https://example.org"}}}"#;
        assert_eq!(client.configure(other, command), Err(AgentError::ServerConflict));
        fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn new_clients_write_once_and_preserve_concurrent_edits() {
        let root = env::temp_dir().join(format!("mindtrail-mcp-{}", getrandom::u64().unwrap()));
        fs::create_dir(&root).unwrap();
        let command = r"C:\Program Files\MindTrail\producer\mindtrail-producer.exe";
        for client in [
            AgentClient::DeepseekHarness, AgentClient::Omp, AgentClient::Cursor,
            AgentClient::GeminiCli, AgentClient::Antigravity, AgentClient::VsCode, AgentClient::Opencode,
        ] {
            let path = root.join(client.queue()).join("config");
            let content = client.configure("", command).unwrap().unwrap();
            write_config(&path, None, &content).unwrap();
            let bytes = read_config(&path).unwrap().unwrap();
            assert_eq!(client.configure(std::str::from_utf8(&bytes).unwrap(), command), Ok(None));
            assert_eq!(write_config(&path, None, "stale"), Err(AgentError::ConfigChanged));
            assert_eq!(fs::read(&path).unwrap(), bytes);
            write_config(&path, Some(&bytes), &format!("{content}\n")).unwrap();
            assert_eq!(fs::read_to_string(&path).unwrap(), format!("{content}\n"));
        }
        fs::remove_dir_all(root).unwrap();
    }
}
