#[cfg(windows)]
use std::collections::HashMap;
use std::future::Future;
use std::sync::atomic::{AtomicU64, Ordering};
#[cfg(windows)]
use std::sync::{LazyLock, Mutex};

use serde::Serialize;

use crate::providers::{self, ALIBABA_PROVIDER, OPENAI_PROVIDER};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;

static REVISION: AtomicU64 = AtomicU64::new(0);

pub(crate) fn revision() -> u64 {
    REVISION.load(Ordering::Acquire)
}

fn bump_revision() {
    REVISION.fetch_add(1, Ordering::Release);
}

/// Run the complete synchronous keyring operation away from Tokio workers.
pub(crate) async fn blocking<T: Send + 'static>(
    operation: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tokio::task::spawn_blocking(operation)
        .await
        .map_err(|error| {
            format!("credentials.task_failed: Credential task exited unexpectedly: {error}")
        })?
}

/// Keep mutation locks and recovery alive if an HTTP request is dropped while
/// its non-cancellable blocking keyring operation is still running.
pub(crate) async fn finish_mutation<T: Send + 'static>(
    operation: impl Future<Output = T> + Send + 'static,
) -> Result<T, String> {
    tokio::spawn(operation).await.map_err(|error| {
        format!("credentials.task_failed: Credential mutation exited unexpectedly: {error}")
    })
}

pub(crate) async fn credential_status_async(
    profile_id: &str,
    provider: &str,
) -> Result<CredentialStatus, String> {
    let (profile_id, provider) = (profile_id.to_owned(), provider.to_owned());
    blocking(move || credential_status(&profile_id, &provider)).await
}

pub(crate) async fn credential_statuses_async(
    profiles: Vec<(String, String)>,
) -> Result<Vec<Result<CredentialStatus, String>>, String> {
    if profiles.is_empty() {
        return Ok(Vec::new());
    }
    blocking(move || Ok(credential_statuses(&profiles))).await
}

pub(crate) async fn read_credential_async(
    profile_id: &str,
    provider: &str,
) -> Result<Option<String>, String> {
    let (profile_id, provider) = (profile_id.to_owned(), provider.to_owned());
    blocking(move || read_credential(&profile_id, &provider)).await
}

pub(crate) async fn read_credential_for_use_async(
    profile_id: &str,
    provider: &str,
) -> Result<Option<String>, String> {
    let (profile_id, provider) = (profile_id.to_owned(), provider.to_owned());
    blocking(move || read_credential_for_use(&profile_id, &provider)).await
}

pub(crate) async fn read_profile_stored_for_use_async(
    profile_id: &str,
    provider: &str,
) -> Result<Option<String>, String> {
    let (profile_id, provider) = (profile_id.to_owned(), provider.to_owned());
    blocking(move || read_profile_stored_for_use(&profile_id, &provider)).await
}

pub(crate) async fn write_credential_async(
    profile_id: &str,
    provider: &str,
    value: &str,
) -> Result<(), String> {
    let (profile_id, provider, value) =
        (profile_id.to_owned(), provider.to_owned(), value.to_owned());
    blocking(move || write_credential(&profile_id, &provider, &value)).await
}

pub(crate) async fn delete_credential_async(
    profile_id: &str,
    provider: &str,
) -> Result<(), String> {
    let (profile_id, provider) = (profile_id.to_owned(), provider.to_owned());
    blocking(move || delete_credential(&profile_id, &provider)).await
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct CredentialStatus {
    pub configured: bool,
    pub stored_configured: bool,
    pub environment_override: bool,
    pub source: Option<&'static str>,
    pub storage_available: bool,
    pub reason_code: Option<&'static str>,
}

impl CredentialStatus {
    pub(crate) fn not_required() -> Self {
        Self {
            configured: false,
            stored_configured: false,
            environment_override: false,
            source: None,
            storage_available: true,
            reason_code: None,
        }
    }
}

const EXTERNAL_API_TARGET: &str = "VRCS/ExternalAPI/token";
const EXTERNAL_API_ENV: &str = "VRCS_EXTERNAL_API_TOKEN";
const MCP_TARGET: &str = "VRCS/MCP/token";
const MCP_ENV: &str = "VRCS_MCP_TOKEN";
const LAN_SERVER_TARGET: &str = "VRCS/LanServer/token";
const LAN_SERVER_ENV: &str = "VRCS_LAN_SERVER_TOKEN";
const LAN_DISPLAY_TARGET: &str = "VRCS/LanDisplay/secret";
const LAN_DISPLAY_ENV: &str = "VRCS_LAN_DISPLAY_TOKEN";
const VRCX_TARGET: &str = "VRCS/VRCXIntegration/token";
const VRCX_ENV: &str = "VRCS_VRCX_INTEGRATION_TOKEN";

fn integration_token_status(target_name: &str, env_name: &str) -> Result<CredentialStatus, String> {
    let environment_override = std::env::var(env_name).is_ok_and(|value| !value.trim().is_empty());
    Ok(status_from_storage(
        environment_override,
        stored_status(&[target_name.into()]),
    ))
}

fn read_integration_token(target_name: &str, env_name: &str) -> Result<Option<String>, String> {
    if let Ok(value) = std::env::var(env_name)
        && !value.trim().is_empty()
    {
        return Ok(Some(value));
    }
    read_stored(target_name)
}

fn read_integration_token_for_use(
    target_name: &str,
    env_name: &str,
) -> Result<Option<String>, String> {
    if let Ok(value) = std::env::var(env_name)
        && !value.trim().is_empty()
    {
        return Ok(Some(value));
    }
    read_stored_for_use(target_name)
}

fn write_integration_token(target_name: &str, label: &str, value: &str) -> Result<(), String> {
    let value = value.trim();
    if value.is_empty() || value.len() > 4096 {
        return Err(format!("{label} token length is invalid"));
    }
    write_stored(target_name, value)?;
    bump_revision();
    Ok(())
}

fn delete_integration_token(target_name: &str) -> Result<(), String> {
    delete_stored(target_name)?;
    bump_revision();
    Ok(())
}

pub fn external_api_token_status() -> Result<CredentialStatus, String> {
    integration_token_status(EXTERNAL_API_TARGET, EXTERNAL_API_ENV)
}

pub fn read_external_api_token() -> Result<Option<String>, String> {
    read_integration_token(EXTERNAL_API_TARGET, EXTERNAL_API_ENV)
}

pub fn write_external_api_token(value: &str) -> Result<(), String> {
    write_integration_token(EXTERNAL_API_TARGET, "External API", value)
}

pub fn delete_external_api_token() -> Result<(), String> {
    delete_integration_token(EXTERNAL_API_TARGET)
}

pub fn mcp_token_status() -> Result<CredentialStatus, String> {
    integration_token_status(MCP_TARGET, MCP_ENV)
}

pub fn read_mcp_token() -> Result<Option<String>, String> {
    read_integration_token(MCP_TARGET, MCP_ENV)
}

pub fn read_mcp_token_for_use() -> Result<Option<String>, String> {
    read_integration_token_for_use(MCP_TARGET, MCP_ENV)
}

pub(crate) fn read_stored_mcp_token_for_use() -> Result<Option<String>, String> {
    read_stored_for_use(MCP_TARGET)
}

pub fn write_mcp_token(value: &str) -> Result<(), String> {
    write_integration_token(MCP_TARGET, "MCP", value)
}

pub fn delete_mcp_token() -> Result<(), String> {
    delete_integration_token(MCP_TARGET)
}

pub fn lan_server_token_status() -> Result<CredentialStatus, String> {
    integration_token_status(LAN_SERVER_TARGET, LAN_SERVER_ENV)
}

pub fn read_lan_server_token() -> Result<Option<String>, String> {
    read_integration_token(LAN_SERVER_TARGET, LAN_SERVER_ENV)
}

pub(crate) fn read_stored_lan_server_token_for_use() -> Result<Option<String>, String> {
    read_stored_for_use(LAN_SERVER_TARGET)
}

pub fn write_lan_server_token(value: &str) -> Result<(), String> {
    write_integration_token(LAN_SERVER_TARGET, "LAN Server", value)
}

pub fn delete_lan_server_token() -> Result<(), String> {
    delete_integration_token(LAN_SERVER_TARGET)
}

pub fn lan_display_secret_status() -> Result<CredentialStatus, String> {
    integration_token_status(LAN_DISPLAY_TARGET, LAN_DISPLAY_ENV)
}

pub fn read_lan_display_secret() -> Result<Option<String>, String> {
    read_integration_token(LAN_DISPLAY_TARGET, LAN_DISPLAY_ENV)
}

pub fn write_lan_display_secret(value: &str) -> Result<(), String> {
    write_integration_token(LAN_DISPLAY_TARGET, "LAN Display", value)
}

pub fn vrcx_token_status() -> Result<CredentialStatus, String> {
    integration_token_status(VRCX_TARGET, VRCX_ENV)
}

pub fn read_vrcx_token() -> Result<Option<String>, String> {
    read_integration_token(VRCX_TARGET, VRCX_ENV)
}

pub fn write_vrcx_token(value: &str) -> Result<(), String> {
    write_integration_token(VRCX_TARGET, "VRCX-0", value)
}

pub fn delete_vrcx_token() -> Result<(), String> {
    delete_integration_token(VRCX_TARGET)
}

fn environment_variables(
    provider: &str,
) -> Result<(&'static [&'static str], &'static [&'static str]), String> {
    let definition = providers::definition(provider)
        .ok_or_else(|| format!("Unsupported API provider: {provider}"))?;
    Ok((
        definition.connection.environment_variables,
        definition.connection.legacy_environment_variables,
    ))
}

fn validate_provider(provider: &str) -> Result<(), String> {
    environment_variables(provider).map(|_| ())
}

pub fn credential_status(profile_id: &str, provider: &str) -> Result<CredentialStatus, String> {
    validate_provider(provider)?;
    let (primary, legacy) = environment_variables(provider)?;
    let environment_override = primary
        .iter()
        .chain(legacy)
        .any(|name| std::env::var(name).is_ok_and(|value| !value.trim().is_empty()));
    Ok(status_from_storage(
        environment_override,
        stored_status(&profile_targets(profile_id, provider)),
    ))
}

pub fn credential_statuses(profiles: &[(String, String)]) -> Vec<Result<CredentialStatus, String>> {
    credential_statuses_with(profiles, |name| std::env::var(name).ok(), stored_statuses)
}

fn credential_statuses_with(
    profiles: &[(String, String)],
    env_lookup: impl Fn(&str) -> Option<String>,
    lookup_stored: impl FnOnce(&[Vec<String>]) -> Vec<StoredStatus>,
) -> Vec<Result<CredentialStatus, String>> {
    if profiles.is_empty() {
        return Vec::new();
    }
    enum Entry {
        Valid { environment_override: bool },
        Invalid(String),
    }

    let mut entries = Vec::with_capacity(profiles.len());
    let mut target_batches = Vec::with_capacity(profiles.len());
    for (profile_id, provider) in profiles {
        match environment_variables(provider) {
            Ok((primary, legacy)) => {
                let environment_override = primary
                    .iter()
                    .chain(legacy)
                    .any(|name| env_lookup(name).is_some_and(|value| !value.trim().is_empty()));
                target_batches.push(profile_targets(profile_id, provider));
                entries.push(Entry::Valid {
                    environment_override,
                });
            }
            Err(error) => entries.push(Entry::Invalid(error)),
        }
    }

    let mut stored = if target_batches.is_empty() {
        Vec::new()
    } else {
        lookup_stored(&target_batches)
    }
    .into_iter();

    entries
        .into_iter()
        .map(|entry| match entry {
            Entry::Valid {
                environment_override,
            } => Ok(status_from_storage(
                environment_override,
                stored.next().expect("stored status for valid profile"),
            )),
            Entry::Invalid(error) => Err(error),
        })
        .collect()
}

pub fn read_credential(profile_id: &str, provider: &str) -> Result<Option<String>, String> {
    let (primary, legacy) = environment_variables(provider)?;
    for name in primary.iter().chain(legacy) {
        if let Ok(value) = std::env::var(name)
            && !value.trim().is_empty()
        {
            return Ok(Some(value));
        }
    }
    read_stored_credential(profile_id, provider)
}

pub(crate) fn read_stored_credential(
    profile_id: &str,
    provider: &str,
) -> Result<Option<String>, String> {
    read_profile_stored(profile_id, provider)
}

/// Read for a user-initiated operation; Linux may ask to unlock the keyring.
pub fn read_credential_for_use(profile_id: &str, provider: &str) -> Result<Option<String>, String> {
    let (primary, legacy) = environment_variables(provider)?;
    for name in primary.iter().chain(legacy) {
        if let Ok(value) = std::env::var(name)
            && !value.trim().is_empty()
        {
            return Ok(Some(value));
        }
    }
    read_profile_stored_for_use(profile_id, provider)
}

pub(crate) fn read_profile_stored_for_use(
    profile_id: &str,
    provider: &str,
) -> Result<Option<String>, String> {
    validate_provider(provider)?;
    for target in profile_targets(profile_id, provider) {
        if let Some(value) = read_stored_for_use(&target)? {
            return Ok(Some(value));
        }
    }
    Ok(None)
}

pub fn read_external_api_token_for_use() -> Result<Option<String>, String> {
    read_integration_token_for_use(EXTERNAL_API_TARGET, EXTERNAL_API_ENV)
}

pub(crate) fn read_stored_external_api_token_for_use() -> Result<Option<String>, String> {
    read_stored_for_use(EXTERNAL_API_TARGET)
}

pub fn read_vrcx_token_for_use() -> Result<Option<String>, String> {
    read_integration_token_for_use(VRCX_TARGET, VRCX_ENV)
}

pub fn write_credential(profile_id: &str, provider: &str, value: &str) -> Result<(), String> {
    validate_provider(provider)?;
    let value = value.trim();
    if value.is_empty() || value.len() > 4096 {
        return Err("API key length is invalid".into());
    }
    write_stored(&target(profile_id), value)?;
    bump_revision();
    Ok(())
}

pub fn delete_credential(profile_id: &str, provider: &str) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        linux::delete(&profile_targets(profile_id, provider))?;
        bump_revision();
        Ok(())
    }
    #[cfg(target_os = "macos")]
    {
        macos::delete(&profile_targets(profile_id, provider))?;
        bump_revision();
        Ok(())
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        delete_stored(&target(profile_id))?;
        delete_stored(&old_profile_target(profile_id))?;
        if let Some(target) = legacy_target(profile_id, provider) {
            delete_stored(&target)?;
        }
        bump_revision();
        Ok(())
    }
}

fn target(profile_id: &str) -> String {
    format!("VRCS/API/profile/{profile_id}")
}

fn old_profile_target(profile_id: &str) -> String {
    format!("VRCS/ASR/profile/{profile_id}")
}

fn legacy_target(profile_id: &str, provider: &str) -> Option<String> {
    match (profile_id, provider) {
        ("legacy-alibaba-cloud", ALIBABA_PROVIDER) => Some("VRCS/ASR/qwen".into()),
        ("legacy-openai", OPENAI_PROVIDER) => Some("VRCS/ASR/openai".into()),
        _ => None,
    }
}

fn profile_targets(profile_id: &str, provider: &str) -> Vec<String> {
    let mut targets = vec![target(profile_id), old_profile_target(profile_id)];
    if let Some(target) = legacy_target(profile_id, provider) {
        targets.push(target);
    }
    targets
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct StoredStatus {
    configured: bool,
    available: bool,
    reason_code: Option<&'static str>,
}

fn status_from_storage(environment_override: bool, stored: StoredStatus) -> CredentialStatus {
    CredentialStatus {
        configured: environment_override || stored.configured,
        stored_configured: stored.configured,
        environment_override,
        source: if environment_override {
            Some("environment")
        } else {
            stored.configured.then_some(if cfg!(target_os = "linux") {
                "secret_service"
            } else if cfg!(target_os = "macos") {
                "keychain"
            } else {
                "credential_manager"
            })
        },
        storage_available: stored.available,
        reason_code: stored.reason_code,
    }
}

/// Stable machine-readable reasons; never parse the platform's localized detail.
pub fn error_reason_code(error: &str) -> Option<&'static str> {
    [
        "credentials.not_set",
        "credentials.locked",
        "credentials.no_service",
        "credentials.cancelled",
        "credentials.read_failed",
        "credentials.write_failed",
        "credentials.rollback_failed",
        "credentials.task_failed",
        "credentials.unsupported",
    ]
    .into_iter()
    .find(|code| {
        error == *code
            || error
                .strip_prefix(*code)
                .is_some_and(|tail| tail.starts_with(':'))
    })
}

/// Probe only: never creates a collection, unlocks it or displays a prompt.
pub fn storage_capability() -> (bool, Option<&'static str>) {
    #[cfg(target_os = "linux")]
    return linux::capability();
    #[cfg(target_os = "macos")]
    return macos::capability();
    #[cfg(windows)]
    return (true, None);
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    return (false, Some("credentials.unsupported"));
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn stored_status_with_capability(
    targets: &[String],
    available: bool,
    reason_code: Option<&'static str>,
) -> StoredStatus {
    for target in targets {
        match read_stored(target) {
            Ok(Some(_)) => {
                return StoredStatus {
                    configured: true,
                    available,
                    reason_code,
                };
            }
            Ok(None) => (),
            Err(_) => {
                return StoredStatus {
                    configured: false,
                    available: false,
                    reason_code: Some("credentials.read_failed"),
                };
            }
        }
    }
    StoredStatus {
        configured: false,
        available,
        reason_code: reason_code.or(Some("credentials.not_set")),
    }
}

fn stored_status(targets: &[String]) -> StoredStatus {
    #[cfg(target_os = "linux")]
    return linux::status(targets);
    #[cfg(target_os = "macos")]
    return macos::status(targets);
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        let (available, reason_code) = storage_capability();
        stored_status_with_capability(targets, available, reason_code)
    }
}

fn stored_statuses(target_batches: &[Vec<String>]) -> Vec<StoredStatus> {
    if target_batches.is_empty() {
        return Vec::new();
    }
    #[cfg(target_os = "linux")]
    return linux::statuses(target_batches);
    #[cfg(target_os = "macos")]
    return macos::statuses(target_batches);
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        let (available, reason_code) = storage_capability();
        target_batches
            .iter()
            .map(|targets| stored_status_with_capability(targets, available, reason_code))
            .collect()
    }
}

fn read_stored_for_use(target: &str) -> Result<Option<String>, String> {
    #[cfg(target_os = "linux")]
    return linux::read(target, true);
    #[cfg(target_os = "macos")]
    return macos::read(target, true);
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    return read_stored(target);
}

fn read_profile_stored(profile_id: &str, provider: &str) -> Result<Option<String>, String> {
    for target in [target(profile_id), old_profile_target(profile_id)] {
        if let Some(value) = read_stored(&target)? {
            return Ok(Some(value));
        }
    }
    match legacy_target(profile_id, provider) {
        Some(target) => read_stored(&target),
        None => Ok(None),
    }
}

#[cfg(windows)]
fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(windows)]
fn stored_cache() -> &'static Mutex<HashMap<String, Option<String>>> {
    static STORED_CACHE: LazyLock<Mutex<HashMap<String, Option<String>>>> =
        LazyLock::new(|| Mutex::new(HashMap::new()));
    &STORED_CACHE
}

#[cfg(windows)]
fn read_stored(target_name: &str) -> Result<Option<String>, String> {
    use windows::Win32::Security::Credentials::{
        CRED_TYPE_GENERIC, CREDENTIALW, CredFree, CredReadW,
    };
    use windows::core::PCWSTR;

    if let Some(cached) = stored_cache()
        .lock()
        .expect("credential cache lock")
        .get(target_name)
    {
        return Ok(cached.clone());
    }

    let target = wide(target_name);
    let mut credential: *mut CREDENTIALW = std::ptr::null_mut();
    if let Err(error) = unsafe {
        CredReadW(
            PCWSTR(target.as_ptr()),
            CRED_TYPE_GENERIC,
            None,
            &mut credential,
        )
    } {
        if error.code().0 == 0x80070490u32 as i32 {
            stored_cache()
                .lock()
                .expect("credential cache lock")
                .insert(target_name.to_owned(), None);
            return Ok(None);
        }
        return Err(format!("Failed to read Windows credential: {error}"));
    }
    if credential.is_null() {
        stored_cache()
            .lock()
            .expect("credential cache lock")
            .insert(target_name.to_owned(), None);
        return Ok(None);
    }
    let result = unsafe {
        let credential = &*credential;
        let bytes = std::slice::from_raw_parts(
            credential.CredentialBlob,
            credential.CredentialBlobSize as usize,
        );
        String::from_utf8(bytes.to_vec())
            .map_err(|_| "Windows credential is not valid UTF-8".to_string())
    };
    unsafe { CredFree(credential.cast()) };
    let value = result?;
    stored_cache()
        .lock()
        .expect("credential cache lock")
        .insert(target_name.to_owned(), Some(value.clone()));
    Ok(Some(value))
}

#[cfg(windows)]
fn write_stored(target_name: &str, value: &str) -> Result<(), String> {
    use windows::Win32::Security::Credentials::{
        CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredWriteW,
    };
    use windows::core::PWSTR;

    let mut target = wide(target_name);
    let mut username = wide("VRCS");
    let mut blob = value.as_bytes().to_vec();
    let credential = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        TargetName: PWSTR(target.as_mut_ptr()),
        CredentialBlobSize: blob.len() as u32,
        CredentialBlob: blob.as_mut_ptr(),
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        UserName: PWSTR(username.as_mut_ptr()),
        ..Default::default()
    };
    unsafe { CredWriteW(&credential, 0) }
        .map_err(|error| format!("Failed to write Windows credential: {error}"))?;
    stored_cache()
        .lock()
        .expect("credential cache lock")
        .insert(target_name.to_owned(), Some(value.to_owned()));
    Ok(())
}

#[cfg(windows)]
fn delete_stored(target_name: &str) -> Result<(), String> {
    use windows::Win32::Security::Credentials::{CRED_TYPE_GENERIC, CredDeleteW};
    use windows::core::PCWSTR;

    let target = wide(target_name);
    match unsafe { CredDeleteW(PCWSTR(target.as_ptr()), CRED_TYPE_GENERIC, None) } {
        Ok(()) => {
            stored_cache()
                .lock()
                .expect("credential cache lock")
                .insert(target_name.to_owned(), None);
            Ok(())
        }
        Err(error) if error.code().0 == 0x80070490u32 as i32 => {
            stored_cache()
                .lock()
                .expect("credential cache lock")
                .insert(target_name.to_owned(), None);
            Ok(())
        }
        Err(error) => Err(format!("Failed to delete Windows credential: {error}")),
    }
}

#[cfg(target_os = "linux")]
fn read_stored(target_name: &str) -> Result<Option<String>, String> {
    linux::read(target_name, false)
}

#[cfg(target_os = "linux")]
fn write_stored(target_name: &str, value: &str) -> Result<(), String> {
    linux::write(target_name, value)
}

#[cfg(target_os = "linux")]
fn delete_stored(target_name: &str) -> Result<(), String> {
    linux::delete(&[target_name.to_owned()])
}

#[cfg(target_os = "macos")]
fn read_stored(target_name: &str) -> Result<Option<String>, String> {
    macos::read(target_name, false)
}

#[cfg(target_os = "macos")]
fn write_stored(target_name: &str, value: &str) -> Result<(), String> {
    macos::write(target_name, value)
}

#[cfg(target_os = "macos")]
fn delete_stored(target_name: &str) -> Result<(), String> {
    macos::delete(&[target_name.to_owned()])
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn read_stored(_target_name: &str) -> Result<Option<String>, String> {
    Ok(None)
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn write_stored(_target_name: &str, _value: &str) -> Result<(), String> {
    Err("credentials.unsupported: This platform only supports API keys through environment variables".into())
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn delete_stored(_target_name: &str) -> Result<(), String> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(flavor = "current_thread")]
    async fn cancelled_keyring_mutation_keeps_control_without_blocking_the_runtime() {
        let control = std::sync::Arc::new(tokio::sync::Mutex::new(()));
        let mutation_control = control.clone();
        let (started, ready) = tokio::sync::oneshot::channel();
        let (release, wait) = std::sync::mpsc::channel();
        let (done, completed) = tokio::sync::oneshot::channel();
        let request = tokio::spawn(finish_mutation(async move {
            let _control = mutation_control.lock().await;
            let result = blocking(move || {
                let _ = started.send(());
                wait.recv_timeout(std::time::Duration::from_secs(5))
                    .map_err(|error| error.to_string())
            })
            .await;
            let _ = done.send(result);
        }));
        ready.await.unwrap();
        // The sole runtime worker must reach this while keyring I/O is waiting.
        request.abort();
        let _ = request.await;
        assert!(control.try_lock().is_err());
        release.send(()).unwrap();
        completed.await.unwrap().unwrap();
        let _released = control.lock().await;
    }

    #[test]
    fn accepts_all_supported_providers() {
        for provider in providers::catalog() {
            assert!(credential_status("profile", provider.id).is_ok());
        }
        assert!(credential_status("profile", "unknown").is_err());
        assert!(write_credential("profile", ALIBABA_PROVIDER, " ").is_err());
    }

    #[test]
    fn brand_environment_variables_keep_the_compatible_fallback() {
        let (primary, legacy) = environment_variables(providers::GROQ_PROVIDER).unwrap();
        assert_eq!(primary, ["VRCS_GROQ_API_KEY", "GROQ_API_KEY"]);
        assert_eq!(legacy, ["VRCS_OPENAI_COMPATIBLE_API_KEY"]);
    }

    #[test]
    fn legacy_profiles_keep_the_previous_targets() {
        assert_eq!(
            legacy_target("legacy-alibaba-cloud", ALIBABA_PROVIDER).as_deref(),
            Some("VRCS/ASR/qwen")
        );
        assert!(legacy_target("new-profile", ALIBABA_PROVIDER).is_none());
    }

    #[test]
    fn integration_tokens_use_independent_credential_targets() {
        assert_eq!(EXTERNAL_API_TARGET, "VRCS/ExternalAPI/token");
        assert_eq!(MCP_TARGET, "VRCS/MCP/token");
        assert_eq!(VRCX_TARGET, "VRCS/VRCXIntegration/token");
        assert_ne!(EXTERNAL_API_TARGET, MCP_TARGET);
        assert_ne!(EXTERNAL_API_TARGET, VRCX_TARGET);
        assert_ne!(MCP_TARGET, VRCX_TARGET);
        assert_ne!(VRCX_TARGET, target("profile"));
        assert!(write_external_api_token(" ").is_err());
        assert!(write_mcp_token(" ").is_err());
        assert!(write_vrcx_token(" ").is_err());
    }

    #[test]
    fn not_required_status_is_ready_without_credentials() {
        assert_eq!(
            CredentialStatus::not_required(),
            CredentialStatus {
                configured: false,
                stored_configured: false,
                environment_override: false,
                source: None,
                storage_available: true,
                reason_code: None,
            }
        );
    }

    #[test]
    fn batched_credential_statuses_preserve_invalid_entries_env_override_and_locked_state() {
        let profiles = vec![
            ("openai-env".to_owned(), OPENAI_PROVIDER.to_owned()),
            ("bad-provider".to_owned(), "unknown-provider".to_owned()),
            (
                "groq-locked".to_owned(),
                providers::GROQ_PROVIDER.to_owned(),
            ),
            ("legacy-openai".to_owned(), OPENAI_PROVIDER.to_owned()),
        ];
        let mut batch_calls = 0usize;
        let mut requested_batches = Vec::new();

        let results = credential_statuses_with(
            &profiles,
            |name| (name == "OPENAI_API_KEY").then(|| "env-secret".to_owned()),
            |batches| {
                batch_calls += 1;
                requested_batches = batches.to_vec();
                vec![
                    StoredStatus {
                        configured: false,
                        available: true,
                        reason_code: Some("credentials.not_set"),
                    },
                    StoredStatus {
                        configured: false,
                        available: false,
                        reason_code: Some("credentials.locked"),
                    },
                    StoredStatus {
                        configured: true,
                        available: true,
                        reason_code: None,
                    },
                ]
            },
        );

        assert_eq!(batch_calls, 1);
        assert_eq!(requested_batches.len(), 3);
        assert_eq!(
            requested_batches[2],
            vec![
                "VRCS/API/profile/legacy-openai",
                "VRCS/ASR/profile/legacy-openai",
                "VRCS/ASR/openai",
            ]
        );

        let env_status = results[0].as_ref().unwrap();
        assert!(env_status.configured);
        assert!(!env_status.stored_configured);
        assert!(env_status.environment_override);
        assert_eq!(env_status.source, Some("environment"));
        assert!(env_status.storage_available);
        assert_eq!(env_status.reason_code, Some("credentials.not_set"));

        assert!(results[1].is_err());

        let locked_status = results[2].as_ref().unwrap();
        assert!(!locked_status.configured);
        assert!(!locked_status.stored_configured);
        assert!(!locked_status.environment_override);
        assert_eq!(locked_status.source, None);
        assert!(!locked_status.storage_available);
        assert_eq!(locked_status.reason_code, Some("credentials.locked"));

        let stored_override_status = results[3].as_ref().unwrap();
        assert!(stored_override_status.configured);
        assert!(stored_override_status.stored_configured);
        assert!(stored_override_status.environment_override);
        assert_eq!(stored_override_status.source, Some("environment"));
        assert!(stored_override_status.storage_available);
        assert_eq!(stored_override_status.reason_code, None);
    }

    #[test]
    fn batched_credential_statuses_skips_storage_when_all_providers_are_invalid() {
        let profiles = vec![("bad".to_owned(), "unknown-provider".to_owned())];
        let mut batch_calls = 0usize;
        let results = credential_statuses_with(
            &profiles,
            |_| None,
            |_| {
                batch_calls += 1;
                Vec::new()
            },
        );
        assert_eq!(batch_calls, 0);
        assert_eq!(results.len(), 1);
        assert!(results[0].is_err());
    }

    #[tokio::test(flavor = "current_thread")]
    async fn credential_statuses_async_short_circuits_empty_input() {
        let results = credential_statuses_async(Vec::new()).await.unwrap();
        assert!(results.is_empty());
    }
}
