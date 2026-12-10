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
    let already_configured = {
        let _guard = CONFIG_WRITE
            .lock()
            .map_err(|_| AgentError::ConfigUnavailable)?;
        let previous = read_config(&path)?;
        let input = std::str::from_utf8(previous.as_deref().unwrap_or_default())
            .map_err(|_| AgentError::InvalidConfig)?;
        match client.configure(input, &command)? {
            Some(content) => {
                write_config(&path, previous.as_deref(), &content)?;
                false
            }
            None => true,
        }
    };

    Ok(AgentConnection {
        config_path,
        already_configured,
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
