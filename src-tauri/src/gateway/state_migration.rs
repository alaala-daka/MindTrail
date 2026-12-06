use super::{DirectoryChain, FileLockError, PrivateDirectorySecurity, StateDirectory, Token, checked_leaf_with, checked_private_leaf, open_existing_directory_chain, validate_directory_dacl_for_import, validate_directory_dacl_snapshot, validate_private_file_acl, validate_private_file_acl_with_readonly, validate_private_file_object};
use std::{fs, io, mem, os::windows::{ffi::OsStrExt, io::FromRawHandle}, path::Path, ptr};
use windows_sys::Win32::{
    Foundation::{GENERIC_WRITE, INVALID_HANDLE_VALUE},
    Storage::FileSystem::{CREATE_NEW, CreateFileW, FILE_FLAG_OPEN_REPARSE_POINT, FILE_RENAME_INFO, FILE_SHARE_READ, FileRenameInfoEx, SetFileInformationByHandle},
};

const BACKUP: &str = "legacy-backup";

fn object(path: &Path) -> io::Result<Option<fs::Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => Ok(Some(metadata)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn conflict(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::AlreadyExists, message)
}

fn parent(path: &Path) -> io::Result<&Path> {
    path.parent().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "missing state parent"))
}

fn name(path: &Path) -> io::Result<&std::ffi::OsStr> {
    path.file_name().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "missing state name"))
}

fn wide(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain([0]).collect()
}

// The legacy pathname must remain occupied by a file, so older versions
// cannot create a directory there and start a second independent store.
fn retired_marker(path: &Path, create: bool) -> io::Result<()> {
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    use windows_sys::Win32::Storage::FileSystem::{FILE_READ_ATTRIBUTES, READ_CONTROL};

    let chain = open_existing_directory_chain(parent(path)?)?;
    let path = chain.path.join(name(path)?);
    if create && object(&path)?.is_none() {
        let security = PrivateDirectorySecurity::new()?;
        let attributes = security.attributes();
        let handle = unsafe {
            CreateFileW(wide(&path).as_ptr(), GENERIC_WRITE, FILE_SHARE_READ, &attributes, CREATE_NEW,
                FILE_FLAG_OPEN_REPARSE_POINT, ptr::null_mut())
        };
        if handle == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        let file = unsafe { fs::File::from_raw_handle(handle.cast()) };
        file.sync_all()?;
    }
    let file = fs::OpenOptions::new().access_mode(READ_CONTROL | FILE_READ_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ).custom_flags(FILE_FLAG_OPEN_REPARSE_POINT).open(path)?;
    let handle = file.as_raw_handle().cast();
    validate_private_file_object(handle)?;
    if validate_private_file_acl(handle).is_err() {
        // The empty marker lives at the legacy location and contains no data.
        // Codex may restore its read ACE here even after successful migration.
        let group = sandbox_group_sid()?;
        validate_private_file_acl_with_readonly(handle, group.as_deref())?;
    }
    if file.metadata()?.len() != 0 {
        return Err(conflict("legacy marker has unexpected contents"));
    }
    Ok(())
}

pub(crate) fn validate_state_selection(candidate: &Path, legacy: &Path) -> io::Result<()> {
    // Read the legacy name before testing whether the backup exists, so a
    // concurrent source rename cannot make a migration look like a new install.
    let old = object(legacy)?;
    let backup = object(&parent(candidate)?.join(BACKUP))?;
    match (old, backup) {
        (None, None) => Ok(()),
        (Some(old), Some(backup)) if old.is_file() && backup.is_dir() && object(candidate)?.is_some() => {
            retired_marker(legacy, false)
        }
        _ => Err(conflict("legacy state requires offline migration")),
    }
}

fn open_directory(path: &Path) -> io::Result<StateDirectory> {
    let chain = open_existing_directory_chain(parent(path)?)?;
    let leaf = checked_private_leaf(&chain, name(path)?, None, false)?;
    let path = chain.path.join(name(path)?);
    Ok(StateDirectory { _parent_chain: chain, _leaf: leaf, path })
}

fn move_directory(path: &Path, destination_chain: &DirectoryChain, destination: &std::ffi::OsStr) -> io::Result<()> {
    let chain = open_existing_directory_chain(parent(path)?)?;
    // DELETE access conflicts with the handles held by running gateways
    // and queue workers. Use this same verified handle for the rename.
    let handle = checked_private_leaf(&chain, name(path)?, None, true)?;
    rename_no_replace(&handle, &destination_chain.path.join(destination))
}

fn sandbox_group_sid() -> io::Result<Option<Vec<u32>>> {
    use windows_sys::Win32::{
        Foundation::ERROR_NONE_MAPPED,
        Security::{LookupAccountNameW, SECURITY_MAX_SID_SIZE, SidTypeAlias},
        System::WindowsProgramming::GetComputerNameW,
    };
    let mut computer = [0u16; 256];
    let mut len = computer.len() as u32;
    if unsafe { GetComputerNameW(computer.as_mut_ptr(), &mut len) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let account: Vec<u16> = computer[..len as usize].iter().copied()
        .chain("\\CodexSandboxUsers".encode_utf16()).chain([0]).collect();
    let mut sid = vec![0u32; (SECURITY_MAX_SID_SIZE as usize).div_ceil(4)];
    let mut sid_len = SECURITY_MAX_SID_SIZE;
    let mut domain = [0u16; 256];
    let mut domain_len = domain.len() as u32;
    let mut use_type = 0;
    if unsafe { LookupAccountNameW(ptr::null(), account.as_ptr(), sid.as_mut_ptr().cast(), &mut sid_len, domain.as_mut_ptr(), &mut domain_len, &mut use_type) } == 0 {
        let error = io::Error::last_os_error();
        return if error.raw_os_error() == Some(ERROR_NONE_MAPPED as i32) { Ok(None) } else { Err(error) };
    }
    if use_type != SidTypeAlias || domain[..domain_len as usize] != computer[..len as usize] {
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, "sandbox group is not a local alias"));
    }
    Ok(Some(sid))
}

fn import_leaf(chain: &DirectoryChain, name: &std::ffi::OsStr, access: u32) -> io::Result<Token> {
    checked_leaf_with(chain, name, None, access, |handle| {
        if validate_directory_dacl_snapshot(handle, true).is_ok() {
            return Ok(());
        }
        let group = sandbox_group_sid()?;
        validate_directory_dacl_for_import(handle, true, group.as_deref())
    })
}

fn secure_backup(chain: &DirectoryChain) -> io::Result<()> {
    use windows_sys::Win32::{
        Security::{DACL_SECURITY_INFORMATION, PROTECTED_DACL_SECURITY_INFORMATION,
            Authorization::{SE_FILE_OBJECT, SetSecurityInfo}},
        Storage::FileSystem::WRITE_DAC,
    };
    let backup = import_leaf(chain, BACKUP.as_ref(), WRITE_DAC)?;
    if validate_directory_dacl_snapshot(backup.0, true).is_ok() {
        return Ok(());
    }
    // Only the import path tolerates the known RX ACE. Replace that DACL
    // inside the protected data parent before opening any database.
    let security = PrivateDirectorySecurity::new()?;
    let status = unsafe {
        SetSecurityInfo(backup.0, SE_FILE_OBJECT, DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            ptr::null_mut(), ptr::null_mut(), security.descriptor.Dacl, ptr::null())
    };
    if status != 0 {
        return Err(io::Error::from_raw_os_error(status as i32));
    }
    validate_directory_dacl_snapshot(backup.0, true)
}

fn rename_no_replace(source: &Token, destination: &Path) -> io::Result<()> {
    let name = wide(destination);
    let size = mem::offset_of!(FILE_RENAME_INFO, FileName) + name.len() * 2;
    let mut storage = vec![0usize; size.div_ceil(mem::size_of::<usize>())];
    unsafe {
        let info = storage.as_mut_ptr().cast::<FILE_RENAME_INFO>();
        (*info).FileNameLength = ((name.len() - 1) * 2) as u32;
        ptr::copy_nonoverlapping(name.as_ptr(), ptr::addr_of_mut!((*info).FileName).cast::<u16>(), name.len());
        if SetFileInformationByHandle(source.0, FileRenameInfoEx, info.cast(), size as u32) == 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

fn copy_database(source: &StateDirectory, dest: &StateDirectory, names: [&'static str; 4]) -> io::Result<()> {
    let mut present = false;
    for (index, name) in names.into_iter().enumerate() {
        let checked = match source.open_existing_private_file_checked_access(name, false, true, || Ok(())) {
            Ok(file) => file,
            Err(error) if error.raw_os_error() == Some(2) => continue,
            Err(error) => return Err(error),
        };
        if index != 0 && !present {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "SQLite sidecar without a database"));
        }
        // The final entry is SHM. SQLite recreates this cache from the WAL.
        if index == 3 {
            continue;
        }
        let mut input = mem::ManuallyDrop::new(unsafe { fs::File::from_raw_handle(checked._handle.0.cast()) });
        let mut output = fs::OpenOptions::new().write(true).create_new(true).open(dest.path.join(name))?;
        io::copy(&mut *input, &mut output)?;
        output.sync_all()?;
        present = true;
    }
    if present {
        let db = rusqlite::Connection::open_with_flags(dest.path.join(names[0]), rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)
            .map_err(io::Error::other)?;
        let check: String = db.query_row("PRAGMA integrity_check", [], |row| row.get(0)).map_err(io::Error::other)?;
        if check != "ok" {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "SQLite integrity check failed"));
        }
        let probe = if names[0] == "mindtrail.sqlite3" {
            "SELECT count(*) FROM events"
        } else {
            "SELECT count(*) FROM entries"
        };
        db.query_row(probe, [], |row| row.get::<_, i64>(0)).map_err(io::Error::other)?;
        db.close().map_err(|(_, error)| io::Error::other(error))?;
    }
    Ok(())
}

fn copy_state(source: &StateDirectory, dest: &StateDirectory, backup: &Path, staging: &Path) -> io::Result<()> {
    copy_database(source, dest, ["mindtrail.sqlite3", "mindtrail.sqlite3-wal", "mindtrail.sqlite3-journal", "mindtrail.sqlite3-shm"])?;
    let producers = backup.join("producers");
    if object(&producers)?.is_none() {
        return Ok(());
    }
    let _source_producers = open_directory(&producers)?;
    let _dest_producers = StateDirectory::acquire(&staging.join("producers"))?;
    for mode in fs::read_dir(&producers)? {
        let mode = mode?;
        if !matches!(mode.file_name().to_str(), Some("mcp" | "explicit")) {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "unknown producer mode"));
        }
        let source_mode = mode.path();
        let dest_mode = staging.join("producers").join(mode.file_name());
        let _source_mode = open_directory(&source_mode)?;
        let _dest_mode = StateDirectory::acquire(&dest_mode)?;
        for queue in fs::read_dir(&source_mode)? {
            let queue = queue?;
            let source_queue = open_directory(&queue.path())?;
            let dest_queue = StateDirectory::acquire(&dest_mode.join(queue.file_name()))?;
            copy_database(&source_queue, &dest_queue, ["queue.sqlite3", "queue.sqlite3-wal", "queue.sqlite3-journal", "queue.sqlite3-shm"])?;
        }
    }
    Ok(())
}

#[cfg(any(test, feature = "producer"))]
pub(crate) fn migrate_state(candidate: &Path, legacy: &Path) -> io::Result<()> {
    let data_parent = parent(candidate)?;
    let _guard = open_directory(data_parent)?;
    let chain = open_existing_directory_chain(data_parent)?;
    let lease = StateDirectory::acquire(&data_parent.join("migration-lock"))?;
    let _lock = lease.lock().map_err(|error| match error {
        FileLockError::Contended => io::Error::new(io::ErrorKind::WouldBlock, "another migration is running"),
        FileLockError::System(error) => error,
    })?;
    let backup = data_parent.join(BACKUP);
    if object(candidate)?.is_some() {
        return validate_state_selection(candidate, legacy);
    }
    if object(&backup)?.is_none() {
        if object(legacy)?.is_none() {
            return Ok(());
        }
        use windows_sys::Win32::Storage::FileSystem::DELETE;
        let legacy_chain = open_existing_directory_chain(parent(legacy)?)?;
        let source = import_leaf(&legacy_chain, name(legacy)?, DELETE)?;
        rename_no_replace(&source, &chain.path.join(BACKUP))?;
    }
    retired_marker(legacy, true)?;
    secure_backup(&chain)?;
    let source = open_directory(&backup)?;

    let mut random = [0u8; 16];
    getrandom::fill(&mut random).map_err(|_| io::Error::other("migration randomness unavailable"))?;
    let suffix: String = random.iter().map(|b| format!("{b:02x}")).collect();
    let stage_name = format!("migration-{suffix}");
    let staging = data_parent.join(&stage_name);
    drop(checked_private_leaf(&chain, stage_name.as_ref(), Some(false), false)?);
    let stage = open_directory(&staging)?;
    copy_state(&source, &stage, &backup, &staging)?;
    drop(stage);
    retired_marker(legacy, false)?;
    move_directory(&staging, &chain, name(candidate)?)
}

#[cfg(all(test, feature = "producer-test-fixture"))]
mod tests {
    use super::*;
    use crate::gateway::store::Store;

    fn add_sandbox_read_access(path: &Path, is_dir: bool) {
        use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
        use windows_sys::Win32::{
            Security::{ACL_REVISION, AddAccessAllowedAceEx, CONTAINER_INHERIT_ACE, DACL_SECURITY_INFORMATION,
                OBJECT_INHERIT_ACE, PROTECTED_DACL_SECURITY_INFORMATION, Authorization::{SE_FILE_OBJECT, SetSecurityInfo}},
            Storage::FileSystem::{FILE_FLAG_BACKUP_SEMANTICS, FILE_GENERIC_EXECUTE, FILE_GENERIC_READ, READ_CONTROL, WRITE_DAC},
        };
        let Some(group) = sandbox_group_sid().unwrap() else { return };
        let file = fs::OpenOptions::new().access_mode(READ_CONTROL | WRITE_DAC)
            .custom_flags(if is_dir { FILE_FLAG_BACKUP_SEMANTICS } else { 0 }).open(path).unwrap();
        let security = PrivateDirectorySecurity::new().unwrap();
        let flags = if is_dir { CONTAINER_INHERIT_ACE | OBJECT_INHERIT_ACE } else { 0 };
        unsafe {
            assert_ne!(AddAccessAllowedAceEx(security.descriptor.Dacl, ACL_REVISION, flags,
                FILE_GENERIC_READ | FILE_GENERIC_EXECUTE, group.as_ptr() as *mut _), 0);
            assert_eq!(SetSecurityInfo(file.as_raw_handle().cast(), SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION, ptr::null_mut(), ptr::null_mut(),
                security.descriptor.Dacl, ptr::null()), 0, "apply fixture sandbox ACE (directory={is_dir})");
        }
    }

    #[test]
    #[ignore = "creates isolated private directories under the interactive user's LocalAppData"]
    fn offline_migration_preserves_store_wal_and_pending_queue() {
        super::super::with_local_preflight_directory(|root| {
            let old = root.join(".path-tracker");
            let data = root.join("MindTrailData");
            let _data_guard = StateDirectory::acquire(&data).unwrap();
            let candidate = data.join("state");
            validate_state_selection(&candidate, &old).unwrap();
            let old_guard = StateDirectory::acquire(&old).unwrap();
            let store_path = old.join("mindtrail.sqlite3");
            let store_id = Store::open(&store_path).unwrap().store_id().to_owned();
            let conn = rusqlite::Connection::open(&store_path).unwrap();
            conn.set_db_config(rusqlite::config::DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, true).unwrap();
            conn.execute_batch("CREATE TABLE migration_probe (value TEXT); INSERT INTO migration_probe VALUES ('wal');").unwrap();
            drop(conn);
            assert!(old.join("mindtrail.sqlite3-wal").metadata().unwrap().len() > 0);
            crate::producer::queue::with_queue(&old, crate::producer::queue::QueueMode::Mcp, "codex", |queue| {
                queue.admit_mcp("migration-test", "first", "task.start", &serde_json::json!({
                    "title": "Migration", "goal": "Keep events", "project": "fixture"
                })).map(|_| ())
            }).unwrap();
            fs::write(old.join("endpoint.json"), b"obsolete").unwrap();
            assert!(validate_state_selection(&candidate, &old).is_err());
            let old_lock = old_guard.lock().ok().expect("lock old gateway");
            assert!(migrate_state(&candidate, &old).is_err(), "migration moved a live store");
            assert!(!candidate.exists());
            drop(old_lock);
            drop(old_guard);
            add_sandbox_read_access(&old, true);
            migrate_state(&candidate, &old).unwrap();
            add_sandbox_read_access(&old, false);
            migrate_state(&candidate, &old).unwrap();
            validate_state_selection(&candidate, &old).unwrap();
            assert!(StateDirectory::acquire(&old).is_err(), "old gateway could reopen the retired root");
            assert!(data.join(BACKUP).join("mindtrail.sqlite3").is_file());
            assert!(!candidate.join("endpoint.json").exists());
            let new_db = candidate.join("mindtrail.sqlite3");
            assert_eq!(Store::open(&new_db).unwrap().store_id(), store_id);
            let conn = rusqlite::Connection::open(&new_db).unwrap();
            let value: String = conn.query_row("SELECT value FROM migration_probe", [], |row| row.get(0)).unwrap();
            assert_eq!(value, "wal");
            crate::producer::queue::with_queue(&candidate, crate::producer::queue::QueueMode::Mcp, "codex", |queue| {
                assert_eq!(queue.get(1)?.unwrap().status, "pending");
                Ok(())
            }).unwrap();
        }).unwrap();
    }
}
