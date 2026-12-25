use super::agent::AgentClient;
use serde::Serialize;
use std::{fs, io, path::Path};
use tauri::Manager;

const FILES: [(&str, &[u8]); 2] = [
    ("SKILL.md", include_bytes!("../../../skills/mindtrail-trace/SKILL.md")),
    ("references/reporting.md", include_bytes!("../../../skills/mindtrail-trace/references/reporting.md")),
];

#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum State { Missing, Installed, Conflict }

#[derive(Serialize)]
pub(crate) struct Status {
    path: std::path::PathBuf,
    state: State,
}

#[tauri::command]
pub(crate) async fn mindtrail_skill(window: tauri::WebviewWindow, app: tauri::AppHandle,
    client: AgentClient, install: bool) -> Result<Status, &'static str> {
    super::require_main(window.label()).map_err(|_| "wrong_window")?;
    let home = app.path().home_dir().map_err(|_| "unavailable")?;
    let folder = match client {
        AgentClient::Codex => ".agents",
        AgentClient::ClaudeCode => ".claude",
        AgentClient::QoderCli => ".qoder",
        _ => return Err("unsupported"),
    };
    tauri::async_runtime::spawn_blocking(move || {
        let path = home.join(folder).join("skills/mindtrail-trace");
        let state = configure(&home, folder, install).map_err(|_| "unavailable")?;
        Ok(Status { path, state })
    }).await.map_err(|_| "unavailable")?
}

fn linked(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        meta.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    meta.is_symlink()
}

fn configure(home: &Path, folder: &str, install: bool) -> io::Result<State> {
    let mut parent = home.to_owned();
    for component in [folder, "skills"] {
        parent.push(component);
        match fs::symlink_metadata(&parent) {
            Ok(m) if linked(&m) || !m.is_dir() => return Ok(State::Conflict),
            Ok(_) => (),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                if !install { return Ok(State::Missing); }
                fs::create_dir(&parent)?;
            }
            Err(e) => return Err(e),
        }
    }
    let dest = parent.join("mindtrail-trace");
    match fs::symlink_metadata(&dest) {
        Ok(m) if linked(&m) || !m.is_dir() => return Ok(State::Conflict),
        Ok(_) => (),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            if !install { return Ok(State::Missing); }
            // Publish the complete skill together, never merge into an existing skill.
            let stage = parent.join(format!(".mindtrail-{:032x}", getrandom::u64().map_err(|_| io::Error::other("random"))?));
            fs::create_dir(&stage)?;
            let result = (|| {
                fs::create_dir(stage.join("references"))?;
                for (name, bytes) in FILES {
                    fs::write(stage.join(name), bytes)?;
                }
                fs::rename(&stage, &dest)
            })();
            if result.is_err() { let _ = fs::remove_dir_all(&stage); }
            result?;
        }
        Err(e) => return Err(e),
    }
    let meta = fs::symlink_metadata(dest.join("references"));
    if !matches!(meta, Ok(ref m) if m.is_dir() && !linked(m)) { return Ok(State::Conflict); }
    for (name, bytes) in FILES {
        let path = dest.join(name);
        if !matches!(fs::symlink_metadata(&path), Ok(m) if m.is_file() && !linked(&m) && m.len() == bytes.len() as u64)
            || fs::read(path)? != bytes {
            return Ok(State::Conflict);
        }
    }
    Ok(State::Installed)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn checks_without_writing_and_preserves_changes() {
        let home = std::env::temp_dir().join(format!("mt-skill-{}", getrandom::u64().unwrap()));
        fs::create_dir(&home).unwrap();
        let run = |write| configure(&home, ".agents", write).unwrap();
        assert_eq!(run(false), State::Missing);
        assert!(!home.join(".agents").exists());
        assert_eq!(run(true), State::Installed);
        assert_eq!(run(true), State::Installed);
        let file = home.join(".agents/skills/mindtrail-trace/references/reporting.md");
        fs::write(&file, "custom").unwrap();
        assert_eq!(run(true), State::Conflict);
        assert_eq!(fs::read_to_string(&file).unwrap(), "custom");
        fs::remove_file(&file).unwrap();
        assert_eq!(run(true), State::Conflict);
        assert!(!file.exists());
        fs::remove_dir_all(home).unwrap();
    }
}
