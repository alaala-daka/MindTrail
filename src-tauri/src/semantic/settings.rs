use serde::{Deserialize, Serialize};
use super::{openai_compatible, service::ProviderConfig, types::SemanticError};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredSettings { base_url: String, model: String, api_key: String }

#[derive(Serialize)]
pub(crate) struct SettingsView { base_url: String, model: String, has_saved_key: bool }

fn decode(bytes: &[u8]) -> Result<StoredSettings, &'static str> {
    let settings: StoredSettings = serde_json::from_slice(bytes).map_err(|_| "storage_error")?;
    openai_compatible::parse_config(&settings.base_url, &settings.model, &settings.api_key, false).map_err(|_| "storage_error")?;
    Ok(settings)
}

pub(crate) fn view() -> Result<Option<SettingsView>, &'static str> {
    Ok(read()?.map(|s| SettingsView { base_url: s.base_url, model: s.model, has_saved_key: true }))
}

pub(crate) fn load() -> Result<Option<ProviderConfig>, SemanticError> {
    read().map_err(|_| SemanticError::InvalidConfig)?.map(|s| openai_compatible::parse_config(&s.base_url, &s.model, &s.api_key, false)).transpose()
}

pub(crate) fn save(base: &str, model: &str, key: &str) -> Result<ProviderConfig, &'static str> {
    let base = base.trim();
    let model = model.trim();
    let old = if key.is_empty() { read()? } else { None };
    let key = if key.is_empty() {
        let old = old.as_ref().ok_or("key_required")?;
        // Never silently send an existing secret to a different endpoint.
        if old.base_url != base { return Err("key_required_for_new_address"); }
        old.api_key.as_str()
    } else { key };
    let config = openai_compatible::parse_config(base, model, key, false).map_err(|_| "invalid_config")?;
    let bytes = serde_json::to_vec(&StoredSettings { base_url: base.into(), model: model.into(), api_key: key.into() }).map_err(|_| "storage_error")?;
    write(&bytes)?;
    Ok(config)
}

#[cfg(windows)]
mod windows {
    use std::{ffi::c_void, ptr};
    use windows_sys::Win32::Foundation::{GetLastError, ERROR_NOT_FOUND};
    use windows_sys::Win32::Security::Credentials::{CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC};
    use super::{decode, StoredSettings};

    const TARGET: &str = "MindTrail/ModelSettings/v1";
    fn target() -> Vec<u16> { TARGET.encode_utf16().chain(Some(0)).collect() }

    pub(super) fn read() -> Result<Option<StoredSettings>, &'static str> {
        let mut credential: *mut CREDENTIALW = ptr::null_mut();
        let ok = unsafe { CredReadW(target().as_ptr(), CRED_TYPE_GENERIC, 0, &mut credential) };
        if ok == 0 {
            return if unsafe { GetLastError() } == ERROR_NOT_FOUND { Ok(None) } else { Err("storage_error") };
        }
        let result = unsafe {
            let c = &*credential;
            if c.CredentialBlobSize == 0 || c.CredentialBlobSize > 5120 || c.CredentialBlob.is_null() {
                Err("storage_error")
            } else {
                decode(std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize)).map(Some)
            }
        };
        unsafe { CredFree(credential as *const c_void) };
        result
    }

    pub(super) fn write(bytes: &[u8]) -> Result<(), &'static str> {
        if bytes.len() > 5120 { return Err("config_too_large"); }
        let mut name = target();
        let mut credential: CREDENTIALW = unsafe { std::mem::zeroed() };
        credential.Type = CRED_TYPE_GENERIC;
        credential.TargetName = name.as_mut_ptr();
        credential.CredentialBlobSize = bytes.len() as u32;
        credential.CredentialBlob = bytes.as_ptr() as *mut u8;
        credential.Persist = CRED_PERSIST_LOCAL_MACHINE;
        if unsafe { CredWriteW(&credential, 0) } == 0 { Err("storage_error") } else { Ok(()) }
    }
}

#[cfg(windows)]
use windows::{read, write};
#[cfg(not(windows))]
fn read() -> Result<Option<StoredSettings>, &'static str> { Ok(None) }
#[cfg(not(windows))]
fn write(_: &[u8]) -> Result<(), &'static str> { Err("unsupported_platform") }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stored_settings_validate_before_use() {
        assert!(decode(br#"{"base_url":"https://example.com/v1","model":"model","api_key":"secret"}"#).is_ok());
        assert!(decode(br#"{"base_url":"http://example.com","model":"model","api_key":"secret"}"#).is_err());
        assert!(decode(br#"{"base_url":"https://example.com","model":"model","api_key":"secret","extra":true}"#).is_err());
    }
}
