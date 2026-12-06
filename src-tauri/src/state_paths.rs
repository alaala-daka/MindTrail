use std::io;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use std::ptr;
use windows_sys::Win32::{
    System::Com::CoTaskMemFree,
    UI::Shell::{FOLDERID_LocalAppData, FOLDERID_Profile, SHGetKnownFolderPath},
};
use windows_sys::core::GUID;

pub(crate) const MIGRATION_REQUIRED: &str =
    "发现旧版 MindTrail 数据。请退出 MindTrail 和 Codex，运行 mindtrail-producer.exe migrate-state，再重新启动。";

fn known_folder(id: &GUID) -> io::Result<PathBuf> {
    let mut raw = ptr::null_mut();
    let status = unsafe { SHGetKnownFolderPath(id, 0, ptr::null_mut(), &mut raw) };
    let result = if status < 0 || raw.is_null() {
        Err(io::Error::other(format!("Windows Known Folder lookup failed (0x{:08X})", status as u32)))
    } else {
        let mut len = 0;
        unsafe {
            while *raw.add(len) != 0 {
                len += 1;
            }
            let path = PathBuf::from(std::ffi::OsString::from_wide(std::slice::from_raw_parts(raw, len)));
            if path.is_absolute() {
                Ok(path)
            } else {
                Err(io::Error::other("Windows Known Folder returned a non-absolute path"))
            }
        }
    };
    unsafe { CoTaskMemFree(raw.cast()) };
    result
}

pub(crate) fn target() -> io::Result<PathBuf> {
    Ok(known_folder(&FOLDERID_LocalAppData)?.join("MindTrailData").join("state"))
}

pub(crate) fn legacy() -> io::Result<PathBuf> {
    Ok(known_folder(&FOLDERID_Profile)?.join(".path-tracker"))
}

pub(crate) fn candidate() -> io::Result<PathBuf> {
    let root = target()?;
    let parent = root.parent().ok_or_else(|| io::Error::other("MindTrail data path has no parent"))?;
    crate::gateway::ensure_private_state_parent(parent).map_err(|error| {
        report_failure("secure the private data directory", &error);
        io::Error::other("Unable to secure the private MindTrail data directory")
    })?;
    Ok(root)
}

pub(crate) fn resolve() -> io::Result<PathBuf> {
    let root = candidate()?;
    crate::gateway::state_migration::validate_state_selection(&root, &legacy()?).map_err(|error| {
        // Only this specific startup condition may tell the user to run migration.
        if error.kind() == io::ErrorKind::AlreadyExists {
            return io::Error::new(io::ErrorKind::AlreadyExists, MIGRATION_REQUIRED);
        }
        report_failure("validate the state location", &error);
        io::Error::other("Unable to validate the MindTrail data location")
    })?;
    Ok(root)
}

pub(crate) fn report_failure(stage: &str, error: &io::Error) {
    eprintln!("MindTrail: could not {stage} ({:?}, OS code {:?})", error.kind(), error.raw_os_error());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_state_path_is_outside_the_install_and_legacy_directories() {
        let root = target().unwrap();
        assert!(!root.starts_with(known_folder(&FOLDERID_LocalAppData).unwrap().join("MindTrail")));
        assert!(!root.starts_with(legacy().unwrap()));
    }

    #[test]
    fn unknown_folder_fails_without_an_environment_fallback() {
        let invalid = GUID::from_u128(0);
        assert!(known_folder(&invalid).is_err());
    }
}
