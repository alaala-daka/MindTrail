pub(super) mod worktree;
use std::{collections::HashSet, fs::{self, File}, io::Read, path::{Component, Path, PathBuf}};

use super::{snapshot::event_node, types::{EvidenceKind, SemanticError, SemanticEvidence, SemanticInput, SourceLocation, SourceNote}};

const MAX_LOCATIONS: usize = 12;
const MAX_FILE_BYTES: u64 = 1024 * 1024;
const MAX_EXCERPT_BYTES: usize = 12 * 1024;
const MAX_LINES: u64 = 120;

struct Workspace<'a> {
    selected: &'a Path,
    canonical: PathBuf,
}

impl<'a> Workspace<'a> {
    fn open(selected: &'a Path) -> Result<Self, SemanticError> {
        if !local_absolute(selected) { return Err(SemanticError::InvalidWorkspace); }
        let canonical = selected.canonicalize().map_err(|_| SemanticError::InvalidWorkspace)?;
        if !local_absolute(&canonical) || !canonical.is_dir() { return Err(SemanticError::InvalidWorkspace); }
        Ok(Self { selected, canonical })
    }

    fn read(&self, path: &str, first: u64, last: u64) -> Result<(String, SourceLocation), &'static str> {
        let reported = Path::new(path);
        let relative = if reported.is_absolute() {
            reported.strip_prefix(self.selected).or_else(|_| reported.strip_prefix(&self.canonical))
                .map_err(|_| "outside_workspace")?
        } else { reported };
        let mut candidate = self.canonical.clone();
        for component in relative.components() {
            let name = match component {
                Component::Normal(name) => name,
                Component::CurDir => continue,
                _ => return Err("outside_workspace"),
            };
            if name.to_string_lossy().contains(':') { return Err("outside_workspace"); }
            candidate.push(name);
            let entry = candidate.symlink_metadata().map_err(|_| "unavailable")?;
            if is_link(&entry) { return Err("outside_workspace"); }
            if !entry.is_dir() && !entry.is_file() { return Err("unavailable"); }
        }
        let resolved = candidate.canonicalize().map_err(|_| "unavailable")?;
        let relative = resolved.strip_prefix(&self.canonical).map_err(|_| "outside_workspace")?;
        if !resolved.is_file() { return Err("unavailable"); }
        let file = File::open(&resolved).map_err(|_| "unavailable")?;
        if !opened_in_workspace(&file, &self.canonical) { return Err("outside_workspace"); }
        if !file.metadata().map_err(|_| "unavailable")?.is_file() { return Err("unavailable"); }
        let mut bytes = Vec::new();
        file.take(MAX_FILE_BYTES + 1).read_to_end(&mut bytes).map_err(|_| "unavailable")?;
        if bytes.len() as u64 > MAX_FILE_BYTES { return Err("file_too_large"); }
        let source = std::str::from_utf8(&bytes).map_err(|_| "unsupported_text")?;
        if source.contains('\0') { return Err("unsupported_text"); }
        let source = source.strip_prefix('\u{feff}').unwrap_or(source);
        let skip = usize::try_from(first - 1).map_err(|_| "line_unavailable")?;
        let count = (last - first + 1).min(MAX_LINES) as usize;
        let mut excerpt = String::new();
        let mut end = first - 1;
        for line in source.lines().skip(skip).take(count) {
            if excerpt.len() + line.len() + usize::from(end >= first) > MAX_EXCERPT_BYTES { break; }
            if end >= first { excerpt.push('\n'); }
            excerpt.push_str(line);
            end += 1;
        }
        if end < first { return Err("line_unavailable"); }
        let path = relative.components().map(|part| part.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/");
        Ok((excerpt, SourceLocation { path, start_line: first, end_line: end }))
    }
}

#[cfg(windows)]
fn local_absolute(path: &Path) -> bool {
    use std::path::Prefix;
    use windows_sys::Win32::{
        Storage::FileSystem::GetDriveTypeW,
        System::WindowsProgramming::{DRIVE_FIXED, DRIVE_REMOVABLE},
    };
    let Some(Component::Prefix(prefix)) = path.components().next() else { return false; };
    let (Prefix::Disk(drive) | Prefix::VerbatimDisk(drive)) = prefix.kind() else { return false; };
    let root = [u16::from(drive), b':' as u16, b'\\' as u16, 0];
    path.is_absolute() && matches!(unsafe { GetDriveTypeW(root.as_ptr()) }, DRIVE_FIXED | DRIVE_REMOVABLE)
}

#[cfg(not(windows))]
fn local_absolute(path: &Path) -> bool { path.is_absolute() }

fn is_link(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
        metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    { metadata.is_symlink() }
}

#[cfg(windows)]
fn opened_in_workspace(file: &File, root: &Path) -> bool {
    use std::{ffi::OsString, os::windows::{ffi::OsStringExt, io::AsRawHandle}};
    use windows_sys::Win32::Storage::FileSystem::GetFinalPathNameByHandleW;
    let handle = file.as_raw_handle();
    let length = unsafe { GetFinalPathNameByHandleW(handle, std::ptr::null_mut(), 0, 0) };
    if length == 0 || length > 32_768 { return false; }
    let mut path = vec![0; length as usize];
    let used = unsafe { GetFinalPathNameByHandleW(handle, path.as_mut_ptr(), length, 0) };
    used > 0 && used < length && Path::new(&OsString::from_wide(&path[..used as usize])).starts_with(root)
}

#[cfg(target_os = "linux")]
fn opened_in_workspace(file: &File, root: &Path) -> bool {
    use std::os::fd::AsRawFd;
    fs::read_link(format!("/proc/self/fd/{}", file.as_raw_fd())).is_ok_and(|path| path.starts_with(root))
}

#[cfg(not(any(windows, target_os = "linux")))]
fn opened_in_workspace(_file: &File, _root: &Path) -> bool { false }

pub(super) fn collect(input: &mut SemanticInput, workspace: Option<&str>) -> Result<Vec<SourceNote>, SemanticError> {
    let workspace = workspace.map(Path::new).map(Workspace::open).transpose()?;
    let mut notes = Vec::new();
    let mut seen = HashSet::new();
    let mut locations: Vec<_> = input.events.iter().rev().filter_map(|event| {
        let node = event_node(event)?;
        let seq = event["seq"].as_u64()?;
        let payload = &event["payload"];
        let path = payload["path"].as_str()?;
        let first = payload["startLine"].as_u64().filter(|&n| n > 0)?;
        let last = payload["endLine"].as_u64().unwrap_or(first);
        (last >= first && payload["action"] != "delete").then_some((node, seq, path, first, last))
    }).collect();
    locations.sort_by_key(|(node, ..)| *node != input.context.node_id);
    for (node, seq, path, first, last) in locations {
        if !seen.insert((path, first, last)) { continue; }
        let note = |reason: &str| SourceNote { path: path.to_owned(), seq, reason: reason.into() };
        if seen.len() > MAX_LOCATIONS {
            notes.push(note("location_limit"));
            break;
        }
        let Some(workspace) = &workspace else {
            notes.push(note("workspace_required"));
            continue;
        };
        match workspace.read(path, first, last) {
            Ok((text, location)) => {
                let partial = location.end_line < last;
                input.evidence.push(SemanticEvidence {
                    kind: EvidenceKind::Src, id: format!("{}:{seq}", input.context.session_id),
                    node_id: node.to_owned(), seq, text, location: Some(location),
                });
                if serde_json::to_vec(input).map_err(|_| SemanticError::InvalidContext)?.len() > 256 * 1024 {
                    input.evidence.pop();
                    notes.push(note("input_limit"));
                } else if partial {
                    notes.push(note("partial_range"));
                }
            }
            Err(reason) => notes.push(note(reason)),
        }
    }
    Ok(notes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::semantic::{snapshot::build_input, types::SemanticContext};
    use serde_json::json;

    #[test]
    fn semantic_source_reads_scoped_lines_and_rejects_traversal() {
        let mut random = [0; 8];
        getrandom::fill(&mut random).unwrap();
        let folder = std::env::temp_dir().join(format!("mindtrail-source-{:x}", u64::from_ne_bytes(random)));
        let workspace = folder.join("workspace");
        fs::create_dir(&folder).unwrap();
        fs::create_dir(&workspace).unwrap();
        let contents = "\u{feff}first\r\n第二行\r\nthird\r\nlast\r\n";
        fs::write(workspace.join("api.rs"), contents).unwrap();
        fs::write(folder.join("outside.rs"), "outside fixture").unwrap();

        let events = vec![
            json!({"session":"s","seq":1,"type":"task.start","payload":{"title":"task"}}),
            json!({"session":"s","seq":2,"type":"capability.intent","payload":{"id":"cap","title":"cap"}}),
            json!({"session":"s","seq":3,"type":"api.expose","payload":{"id":"api","capabilityId":"cap","signature":"GET /api","summary":"返回详情","path":"./api.rs","startLine":2,"endLine":3}}),
            json!({"session":"s","seq":4,"type":"api.expose","payload":{"id":"unrelated","capabilityId":"cap","signature":"GET /private","path":"api.rs","startLine":4}}),
            json!({"session":"s","seq":5,"type":"file.change","payload":{"id":"file","capabilityId":"cap","path":"../outside.rs","startLine":1}}),
            json!({"session":"s","seq":6,"type":"call.edge","payload":{"from":"api","to":"file","kind":"calls"}}),
        ];
        let context = SemanticContext { store_id: "a".into(), session_id: "s".into(), node_id: "api".into(), prefix_seq: 6 };
        let mut input = build_input(context, "a", events).unwrap();
        let no_workspace = collect(&mut input, None).unwrap();
        assert_eq!(no_workspace.len(), 2);
        assert!(no_workspace.iter().all(|note| note.reason == "workspace_required"));
        let notes = collect(&mut input, workspace.to_str()).unwrap();
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].reason, "outside_workspace");
        let excerpts: Vec<_> = input.evidence.iter().filter(|item| item.kind == EvidenceKind::Src).collect();
        assert_eq!(excerpts.len(), 1);
        assert_eq!(excerpts[0].text, "第二行\nthird");
        let location = excerpts[0].location.as_ref().unwrap();
        assert_eq!((&*location.path, location.start_line, location.end_line), ("api.rs", 2, 3));
        assert!(input.evidence.iter().any(|item| item.kind == EvidenceKind::Event && item.text.contains("返回详情")));
        assert!(!input.events.iter().any(|event| event["seq"] == 4));
        assert_eq!(fs::read_to_string(workspace.join("api.rs")).unwrap(), contents);
        fs::remove_file(workspace.join("api.rs")).unwrap();
        fs::remove_file(folder.join("outside.rs")).unwrap();
        fs::remove_dir(workspace).unwrap();
        fs::remove_dir(folder).unwrap();
    }
}
