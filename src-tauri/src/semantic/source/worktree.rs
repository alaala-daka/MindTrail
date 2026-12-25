use std::{
    collections::VecDeque, fs::{self, File, OpenOptions},
    io::Read, path::{Component, Path, PathBuf},
};
use crate::semantic::agent_types::{AgentResult, Location};
use super::{
    is_link, local_absolute, MAX_FILE_BYTES, MAX_LINES, MAX_EXCERPT_BYTES,
};
use serde_json::{json, Value};
use tokio::sync::watch;
use std::sync::{Arc, atomic::{AtomicBool, Ordering}};

const UNAVAILABLE: &str = "source_unavailable";

fn allowed_name(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    let stem = name.split('.').next().unwrap_or("");
    !name.is_empty() && !name.ends_with([' ', '.']) &&
                                                    !name.contains([':', '~', '*', '?', '<', '>', '|', '"']) &&
                                                !name.chars().any(char::is_control) &&
                                            !matches!(stem,"con"|"conin$"|"conout$"|"aux"|"nul"|"prn")
                                        &&
                                        !((stem.starts_with("com") || stem.starts_with("lpt")) &&
                                                    stem.chars().count() == 4) &&
                                    !matches!(name.as_str(),".git"|".hg"|".svn"|".ssh"|".gnupg"|".aws"|".azure"|".kube"|".codex"|".npmrc"|".pypirc"|".netrc"|"_netrc"|".gitconfig"|".git-credentials"|"credentials"|"credentials.json"|"application_default_credentials.json"|"secrets.json"|"secrets.yaml"|"secrets.yml"|"kubeconfig")
                                &&
                                !matches!(name.as_str(),"credentials.toml"|"credentials.yaml"|"credentials.yml"|"auth.json"|".docker"|".gnupg"|".vault-token"|"hosts.yml"|".terraform"|".tools"|".gitmodules")
                            && !name.starts_with(".env") && !name.starts_with("id_rsa")
                    && !name.starts_with("id_ed25519") &&
                !name.starts_with("id_dsa") && !name.starts_with("id_ecdsa")
        &&
        ![".key", ".pfx", ".p12", ".pem", ".kdbx", ".sqlite", ".sqlite3",
                            ".sqlite-wal", ".sqlite3-wal",
                            ".db"].iter().any(|ext| name.ends_with(ext))
}
pub(crate) fn relative(path: &str) -> Option<String> {
    if path.len() > 4096 || path.is_empty() || path.starts_with(['\\', '/']) {
        return None;
    }
    let normalized = path.replace('\\', "/");
    let names: Vec<_> = normalized.split('/').filter(|n| *n != ".").collect();
    (!names.is_empty() && names.len() <= 128 &&
                names.iter().all(|n|
                        allowed_name(n))).then(|| names.join("/"))
}
#[derive(Clone, Debug)]
pub struct Worktree {
    pub root: String,
    pub identity: String,
    canonical: PathBuf,
    active: Arc<AtomicBool>,
}
struct Opened {
    file: File,
    _parents: Vec<File>,
}

#[cfg(windows)]
fn open_entry(path: &Path, directory: bool) -> AgentResult<File> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::*;
    let mut o = OpenOptions::new();
    if directory {
        o.access_mode(FILE_READ_ATTRIBUTES | FILE_LIST_DIRECTORY);
    } else { o.read(true); }
    // Disallow rename, deletion and conversion to a reparse point while a component is in use.
    o.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT |
                FILE_FLAG_BACKUP_SEMANTICS).share_mode(FILE_SHARE_READ);
    let file = o.open(path).map_err(|_| UNAVAILABLE)?;
    use std::os::windows::io::AsRawHandle;
    if unsafe { GetFileType(file.as_raw_handle()) } != FILE_TYPE_DISK {
        return Err(UNAVAILABLE);
    }
    check_type(&file, directory)?;
    Ok(file)
}
#[cfg(target_os="linux")]
fn open_entry(path: &Path, directory: bool) -> AgentResult<File> {
    use std::os::unix::fs::OpenOptionsExt;
    // O_NOFOLLOW | O_NONBLOCK: never traverse a link or wait on a FIFO.
    let f =
        OpenOptions::new().read(true).custom_flags(0o400000 |
                            0o4000).open(path).map_err(|_| UNAVAILABLE)?;
    check_type(&f, directory)?;
    Ok(f)
}
#[cfg(not(any(windows,target_os="linux")))]
fn open_entry(_: &Path, _: bool) -> AgentResult<File> { Err(UNAVAILABLE) }
fn check_type(file: &File, dir: bool) -> AgentResult<()> {
    let m = file.metadata().map_err(|_| UNAVAILABLE)?;
    if !dir {

        #[cfg(windows)]
        {
            use std::os::windows::io::AsRawHandle;
            use windows_sys::Win32::Storage::FileSystem::{
                GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
            };
            let mut info = BY_HANDLE_FILE_INFORMATION::default();
            if unsafe {
                            GetFileInformationByHandle(file.as_raw_handle(), &mut info)
                        } == 0 || info.nNumberOfLinks != 1 {
                return Err(UNAVAILABLE);
            }
        }

        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if m.nlink() != 1 { return Err(UNAVAILABLE); }
        }
    }
    if is_link(&m) || if dir { !m.is_dir() } else { !m.is_file() } {
        Err(UNAVAILABLE)
    } else { Ok(()) }
}
#[cfg(windows)]
fn identity(f: &File) -> AgentResult<String> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::*;
    let mut id = FILE_ID_INFO::default();
    if unsafe {
                GetFileInformationByHandleEx(f.as_raw_handle(), FileIdInfo,
                    (&mut id as *mut FILE_ID_INFO).cast(),
                    std::mem::size_of_val(&id) as u32)
            } == 0 {
        return Err(UNAVAILABLE);
    }
    Ok(format!("{}:{:02x?}",id.VolumeSerialNumber,id.FileId.Identifier))
}
#[cfg(unix)]
fn identity(f: &File) -> AgentResult<String> {
    use std::os::unix::fs::MetadataExt;
    let m = f.metadata().map_err(|_| UNAVAILABLE)?;
    Ok(format!("{}:{}",m.dev(),m.ino()))
}
#[cfg(windows)]
fn handle_path(f: &File) -> AgentResult<PathBuf> {
    use std::{
        ffi::OsString, os::windows::{io::AsRawHandle, ffi::OsStringExt},
    };
    use windows_sys::Win32::Storage::FileSystem::GetFinalPathNameByHandleW;
    let mut buf = vec![0u16;32768];
    let len =
        unsafe {
                GetFinalPathNameByHandleW(f.as_raw_handle(), buf.as_mut_ptr(),
                    buf.len() as u32, 0)
            } as usize;
    if len == 0 || len >= buf.len() { return Err(UNAVAILABLE); }
    Ok(PathBuf::from(OsString::from_wide(&buf[..len])))
}
#[cfg(target_os="linux")]
fn fd_path(f: &File) -> PathBuf {
    use std::os::fd::AsRawFd;
    PathBuf::from(format!("/proc/self/fd/{}",f.as_raw_fd()))
}
#[cfg(target_os="linux")]
fn handle_path(f: &File) -> AgentResult<PathBuf> {
    fs::read_link(fd_path(f)).map_err(|_| UNAVAILABLE)
}
#[cfg(not(any(windows,target_os="linux")))]
fn handle_path(_: &File) -> AgentResult<PathBuf> { Err(UNAVAILABLE) }

fn open_root(path: &Path) -> AgentResult<Opened> {
    if !local_absolute(path) ||
            path.components().any(|c| matches!(c,Component::ParentDir)) {
        return Err("invalid_workspace");
    }
    let mut parents = Vec::new();
    let mut components =
        path.ancestors().filter(|p| local_absolute(p)).collect::<Vec<_>>();
    components.reverse();
    for part in components {
        parents.push(open_entry(part,
                        true).map_err(|_| "invalid_workspace")?);
    }
    Ok(Opened {
            file: parents.pop().ok_or("invalid_workspace")?,
            _parents: parents,
        })
}
impl Worktree {
    pub fn confirm(root: &str) -> AgentResult<Self> {
        if root.len() > 4096 { return Err("invalid_workspace"); }
        let path = Path::new(root);
        let opened = open_root(path)?;
        let canonical =
            handle_path(&opened.file).map_err(|_| "invalid_workspace")?;
        if canonical.components().any(|part|
                    matches!(part,Component::Normal(name) if
                        matches!(name.to_string_lossy().to_ascii_lowercase().as_str(),".git"|".svn"|".hg"|".ssh"|".gnupg"|".aws"|".azure"|".kube")))
            {
            return Err("invalid_workspace");
        }
        if canonical != path.canonicalize().map_err(|_| "invalid_workspace")?
                || !local_absolute(&canonical) {
            return Err("invalid_workspace");
        }
        Ok(Self {
                root: root.to_owned(),
                identity: identity(&opened.file)?,
                canonical,
                active: Arc::new(AtomicBool::new(true)),
            })
    }
    pub fn revoke(&self) { self.active.store(false, Ordering::Release); }
    pub fn canonical_root(&self) -> &str {
        self.canonical.to_str().unwrap_or(&self.root)
    }
    fn authorized(&self) -> AgentResult<()> {
        if self.active.load(Ordering::Acquire) {
            Ok(())
        } else { Err("workspace_required") }
    }
    pub fn valid(&self) -> bool { self.open(".", true).is_ok() }
    fn open(&self, path: &str, dir: bool) -> AgentResult<Opened> {
        self.authorized()?;
        let mut opened = open_root(Path::new(&self.root))?;
        if identity(&opened.file)? != self.identity ||
                handle_path(&opened.file)? != self.canonical {
            return Err("workspace_required");
        }
        if path == "." && dir { return Ok(opened); }
        let path = relative(path).ok_or(UNAVAILABLE)?;
        let mut expected = self.canonical.clone();
        let mut components = path.split('/').peekable();
        while let Some(name) = components.next() {
            self.authorized()?;
            expected.push(name);
            #[cfg(target_os="linux")]
            let next = fd_path(&opened.file).join(name);
            #[cfg(not(target_os="linux"))]
            let next = expected.clone();
            let file = open_entry(&next, components.peek().is_some() || dir)?;
            let actual = handle_path(&file)?;
            #[cfg(windows)]
            let same =
                actual.parent() == expected.parent() &&
                    actual.file_name().and_then(|s|
                                s.to_str()).is_some_and(|s|
                            allowed_name(s) && s.to_lowercase() == name.to_lowercase());
            #[cfg(not(windows))]
            let same = actual == expected;
            if !same { return Err(UNAVAILABLE); }
            expected = actual;
            opened._parents.push(std::mem::replace(&mut opened.file, file));
        }
        Ok(opened)
    }
    fn bytes(&self, path: &str, budget: &mut usize) -> AgentResult<String> {
        let mut opened = self.open(path, false)?;
        let length = opened.file.metadata().map_err(|_| UNAVAILABLE)?.len();
        if length > MAX_FILE_BYTES {
            return Err(UNAVAILABLE);
        }
        if length > *budget as u64 {
            return Err("input_too_large");
        }
        let mut bytes = Vec::new();
        let limit = (*budget as u64).min(MAX_FILE_BYTES + 1);
        let read = opened.file.by_ref().take(limit).read_to_end(&mut bytes);
        *budget -= bytes.len();
        read.map_err(|_| UNAVAILABLE)?;
        self.authorized()?;
        if bytes.len() as u64 != length || bytes.contains(&0) {
            return Err(UNAVAILABLE);
        }
        let source = String::from_utf8(bytes).map_err(|_| UNAVAILABLE)?;
        Ok(source.strip_prefix('\u{feff}').map(str::to_owned).unwrap_or(source))
    }
    pub fn read(&self, loc: &Location) -> AgentResult<(String, Location)> {
        let path = relative(&loc.path).ok_or(UNAVAILABLE)?;
        if loc.start_line == 0 || loc.end_line < loc.start_line ||
                loc.end_line - loc.start_line >= MAX_LINES {
            return Err(UNAVAILABLE);
        }
        let s = self.bytes(&path, &mut (MAX_FILE_BYTES as usize + 1))?;
        let mut out = String::new();
        let mut end = loc.start_line - 1;
        for line in
            s.lines().skip(usize::try_from(end).map_err(|_|
                                UNAVAILABLE)?).take((loc.end_line - end) as usize) {
            if out.len() + line.len() + usize::from(end >= loc.start_line) >
                    MAX_EXCERPT_BYTES {
                break;
            }
            if end >= loc.start_line { out.push('\n'); }
            out.push_str(line);
            end += 1;
        }
        if end < loc.start_line { return Err(UNAVAILABLE); }
        Ok((out,
                Location { path, start_line: loc.start_line, end_line: end }))
    }
    #[cfg(test)]
    pub fn has_location(&self, loc: &Location) -> bool {
        let mut budget = MAX_FILE_BYTES as usize + 1;
        self.line_count(&loc.path, &mut budget).ok().flatten().is_some_and(|n|
                loc.start_line > 0 && loc.end_line >= loc.start_line &&
                    n >= loc.end_line)
    }
    pub fn line_count(&self, path: &str, budget: &mut usize) -> AgentResult<Option<u64>> {
        match self.bytes(path, budget) {
            Ok(source) => Ok(Some(source.lines().count() as u64)),
            Err("input_too_large") => Err("input_too_large"),
            Err(_) => Ok(None),
        }
    }
    fn entries(&self, path: &str, cancel: &watch::Receiver<bool>)
        -> AgentResult<Vec<(String, bool)>> {
        let directory = self.open(path, true)?;
        #[cfg(target_os="linux")]
        let base = fd_path(&directory.file);
        #[cfg(not(target_os="linux"))]
        let base = handle_path(&directory.file)?;
        let mut entries = Vec::new();
        for item in fs::read_dir(base).map_err(|_| UNAVAILABLE)?.take(1024) {
            self.authorized()?;
            if *cancel.borrow() { return Err("cancelled"); }
            let Ok(item) = item else { continue };
            let Ok(name) = item.file_name().into_string() else { continue };
            if !allowed_name(&name) ||
                    matches!(name.to_ascii_lowercase().as_str(),"node_modules"|"target"|".next"|"dist"|"build")
                {
                continue;
            }
            let sub =
                if path == "." { name } else { format!("{path}/{name}") };
            let Ok(kind) = item.file_type() else { continue };
            if (!kind.is_dir() && !kind.is_file()) ||
                    self.open(&sub, kind.is_dir()).is_err() {
                continue;
            }
            entries.push((sub, kind.is_dir()));
        }
        entries.sort();
        Ok(entries)
    }
    pub fn list(&self, path: &str, cancel: &watch::Receiver<bool>)
        -> AgentResult<Value> {
        Ok(json!({"paths":self.entries(path,cancel)?.into_iter().take(50).map(|(p,_)|p).collect::<Vec<_>>()}))
    }
    pub fn search(&self, query: &str, path: &str,
        cancel: &watch::Receiver<bool>) -> AgentResult<Value> {
        if query.trim().is_empty() || query.chars().count() > 200 {
            return Err(UNAVAILABLE);
        }
        let dir = self.open(path, true).is_ok();
        if !dir { self.open(path, false)?; }
        let mut queue = VecDeque::from([(path.to_owned(), dir, 0)]);
        let mut files = 0;
        let mut directories = 0;
        let mut budget = 8 * 1024 * 1024;
        let mut hits = Vec::new();
        while let Some((path, dir, depth)) = queue.pop_front() {
            if *cancel.borrow() { return Err("cancelled"); }
            if files >= 256 || budget == 0 || hits.len() >= 24 { break; }
            if dir {
                if depth >= 8 || directories >= 256 { continue; }
                directories += 1;
                for (name, d) in self.entries(&path, cancel)? {
                    if queue.len() >= 2048 { break; }
                    queue.push_back((name, d, depth + 1));
                }
            } else {
                files += 1;
                if let Ok(s) = self.bytes(&path, &mut budget) {
                    for (i, line) in s.lines().enumerate() {
                        if line.contains(query) {
                            hits.push(json!({"path":path,"line":i+1}));
                            if hits.len() == 24 { break; }
                        }
                    }
                }
            }
        }
        Ok(json!({"matches":hits}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn move_fixture_for_replacement(from: &Path, to: &Path) -> std::io::Result<()> {
        #[cfg(windows)]
        for _ in 0..20 {
            use windows_sys::Win32::Foundation::ERROR_SHARING_VIOLATION;
            match fs::rename(from, to) {
                // Another process can briefly open a new test directory without sharing delete access.
                Err(error) if error.raw_os_error() == Some(ERROR_SHARING_VIOLATION as i32) => {
                    std::thread::sleep(std::time::Duration::from_millis(25));
                }
                result => return result,
            }
        }
        fs::rename(from, to)
    }

    #[test]
    fn tools_verify_relative_files_line_bounds_identity_and_exclusions() {
        let root =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("target").join(super::super::super::agent_types::opaque_id().unwrap());
        fs::create_dir_all(root.join("src")).unwrap();
        let tree = Worktree::confirm(root.to_str().unwrap()).unwrap();
        fs::write(root.join("src/route.ts"),
                "\u{feff}first\r\nneedle\r\n").unwrap();
        for name in [".env", ".git-credentials", "binary.rs", "oversize.rs"] {
            fs::write(root.join(name), "secret").unwrap();
        }
        fs::write(root.join("binary.rs"), b"\xff\0binary").unwrap();
        fs::write(root.join("oversize.rs"),
                vec![b'a';MAX_FILE_BYTES as usize+1]).unwrap();
        let loc =
            |path: &str|
                Location { path: path.into(), start_line: 1, end_line: 2 };
        for p in
            ["../outside", "C:relative", "//remote/share", "file:stream",
                    ".env", ".git-credentials", "oversize.rs", "binary.rs"] {
            assert!(tree.read(&loc(p)).is_err(),"{p}");
        }
        let (_, cancel) = watch::channel(false);
        assert_eq!(tree.search("needle",".",&cancel).unwrap(),json!({"matches":[{"path":"src/route.ts","line":2}]}));
        assert_eq!(tree.search("absent",".",&cancel).unwrap(),json!({"matches":[]}));
        assert!(tree.search(&"a".repeat(201),".",&cancel).is_err());
        assert_eq!(tree.read(&loc("src/route.ts")).unwrap().0,"first\nneedle");

        #[cfg(windows)]
        assert_eq!(tree.read(&loc("SRC/ROUTE.TS")).unwrap().0,"first\nneedle");
        assert!(!tree.has_location(&Location{end_line:3,..loc("src/route.ts")}));
        assert!(tree.read(&Location{end_line:121,..loc("src/route.ts")}).is_err());
        let identity_root = root.join("identity");
        fs::create_dir(&identity_root).unwrap();
        let original = Worktree::confirm(identity_root.to_str().unwrap()).unwrap();
        let renamed = identity_root.with_extension("old");
        move_fixture_for_replacement(&identity_root, &renamed).unwrap();
        fs::create_dir(&identity_root).unwrap();
        assert!(!original.valid());
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn rejects_junctions_outside_worktree() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("target")
            .join(super::super::super::agent_types::opaque_id().unwrap());
        fs::create_dir_all(&root).unwrap();
        let tree = Worktree::confirm(root.to_str().unwrap()).unwrap();
        let (_, cancel) = watch::channel(false);
        let loc = |path: &str| Location { path: path.into(), start_line: 1, end_line: 2 };
        let outside = root.with_extension("elsewhere");
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join("secret.rs"),
                "external-sentinel").unwrap();
        let junction = root.join("linked");
        let created =
            std::process::Command::new("cmd").args(["/C", "mklink",
                                        "/J"]).arg(&junction).arg(&outside).output().unwrap();
        if !created.status.success() {
            fs::remove_dir_all(&outside).unwrap();
            fs::remove_dir(&root).unwrap();
            panic!("mklink /J failed: {created:?}");
        }
        assert!(tree.read(&loc("linked/secret.rs")).is_err());
        assert!(tree.list("linked",&cancel).is_err());
        assert!(tree.search("external-sentinel","linked",&cancel).is_err());
        assert_eq!(tree.search("external-sentinel",".",&cancel).unwrap()["matches"],json!([]));
        assert!(Worktree::confirm(junction.to_str().unwrap()).is_err());
        fs::remove_dir(junction).unwrap();
        fs::remove_dir_all(outside).unwrap();
        fs::remove_dir(root).unwrap();
    }
}
