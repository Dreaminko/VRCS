//! macOS Keychain credential backend using Security.framework generic passwords.

use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::{Mutex, OnceLock};

use core_foundation::base::TCFType;
use core_foundation::boolean::CFBoolean;
use core_foundation::data::CFData;
use core_foundation::dictionary::CFMutableDictionary;
use core_foundation::string::CFString;
use core_foundation_sys::base::{CFGetTypeID, CFRelease, CFTypeRef, OSStatus};
use core_foundation_sys::data::{CFDataGetBytePtr, CFDataGetLength, CFDataGetTypeID};
use core_foundation_sys::string::CFStringRef;
use security_framework_sys::base::{
    SecKeychainRef, errSecAuthFailed, errSecDuplicateItem, errSecItemNotFound, errSecSuccess,
};
use security_framework_sys::item::{
    kSecAttrAccount, kSecAttrService, kSecClass, kSecClassGenericPassword, kSecMatchLimit,
    kSecReturnAttributes, kSecReturnData, kSecUseAuthenticationUI, kSecValueData,
};
use security_framework_sys::keychain::SecKeychainCopyDefault;
use security_framework_sys::keychain_item::{
    SecItemAdd, SecItemCopyMatching, SecItemDelete, SecItemUpdate,
};
use zeroize::Zeroizing;

use super::StoredStatus;

const SERVICE_NAME: &str = "app.vrcs.desktop";
const READ_FAILED: &str = "credentials.read_failed";
const WRITE_FAILED: &str = "credentials.write_failed";

const ERR_SEC_SUCCESS: OSStatus = errSecSuccess;
const ERR_SEC_AUTH_FAILED: OSStatus = errSecAuthFailed;
const ERR_SEC_ITEM_NOT_FOUND: OSStatus = errSecItemNotFound;
const ERR_SEC_USER_CANCELED: OSStatus = -128;
const ERR_SEC_NOT_AVAILABLE: OSStatus = -25291;
const ERR_SEC_NO_SUCH_KEYCHAIN: OSStatus = -25294;
const ERR_SEC_INTERACTION_NOT_ALLOWED: OSStatus = -25308;
const K_SEC_UNLOCK_STATE_STATUS: u32 = 1;

unsafe extern "C" {
    static kSecMatchLimitOne: CFStringRef;
    static kSecUseAuthenticationUIFail: CFStringRef;
    fn SecKeychainGetStatus(keychain: SecKeychainRef, keychainStatus: *mut u32) -> OSStatus;
}

static CACHE: OnceLock<Mutex<HashMap<String, Zeroizing<String>>>> = OnceLock::new();

fn cache() -> &'static Mutex<HashMap<String, Zeroizing<String>>> {
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

struct CfReleaseGuard(CFTypeRef);

impl Drop for CfReleaseGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { CFRelease(self.0) };
        }
    }
}

fn map_osstatus(status: OSStatus, operation: &'static str) -> String {
    let reason = match status {
        ERR_SEC_INTERACTION_NOT_ALLOWED | ERR_SEC_AUTH_FAILED => "credentials.locked",
        ERR_SEC_USER_CANCELED => "credentials.cancelled",
        ERR_SEC_NO_SUCH_KEYCHAIN | ERR_SEC_NOT_AVAILABLE => "credentials.no_service",
        _ => operation,
    };
    format!("{reason}: macOS Keychain error (OSStatus {status})")
}

fn base_query(target: &str) -> CFMutableDictionary<*const c_void, *const c_void> {
    let mut dict = CFMutableDictionary::new();
    let service = CFString::new(SERVICE_NAME);
    let account = CFString::new(target);
    unsafe {
        dict.set(
            kSecClass as *const c_void,
            kSecClassGenericPassword as *const c_void,
        );
        dict.set(kSecAttrService as *const c_void, service.as_CFTypeRef());
        dict.set(kSecAttrAccount as *const c_void, account.as_CFTypeRef());
    }
    dict
}

/// Probe Keychain availability without presenting UI or unlocking anything.
pub(super) fn capability() -> (bool, Option<&'static str>) {
    let mut keychain: SecKeychainRef = std::ptr::null_mut();
    #[allow(deprecated)]
    let copy_status = unsafe { SecKeychainCopyDefault(&mut keychain) };
    let _guard = CfReleaseGuard(keychain.cast());
    if copy_status != errSecSuccess || keychain.is_null() {
        let err = map_osstatus(
            if copy_status == errSecSuccess {
                ERR_SEC_NO_SUCH_KEYCHAIN
            } else {
                copy_status
            },
            READ_FAILED,
        );
        return (false, super::error_reason_code(&err));
    }

    let mut keychain_status = 0u32;
    let status = unsafe { SecKeychainGetStatus(keychain, &mut keychain_status) };
    if status != errSecSuccess {
        let err = map_osstatus(status, READ_FAILED);
        return (false, super::error_reason_code(&err));
    }
    if (keychain_status & K_SEC_UNLOCK_STATE_STATUS) == 0 {
        return (false, Some("credentials.locked"));
    }
    (true, None)
}

fn probe_targets(targets: &[String]) -> Option<StoredStatus> {
    for target in targets {
        let mut query = base_query(target);
        unsafe {
            query.set(
                kSecMatchLimit as *const c_void,
                kSecMatchLimitOne as *const c_void,
            );
            query.set(
                kSecReturnAttributes as *const c_void,
                CFBoolean::true_value().as_CFTypeRef(),
            );
            query.set(
                kSecUseAuthenticationUI as *const c_void,
                kSecUseAuthenticationUIFail as *const c_void,
            );
        }
        let mut result: CFTypeRef = std::ptr::null();
        let status = unsafe { SecItemCopyMatching(query.as_concrete_TypeRef(), &mut result) };
        let _guard = CfReleaseGuard(result);
        match status {
            ERR_SEC_SUCCESS => {
                return Some(StoredStatus {
                    configured: true,
                    available: true,
                    reason_code: None,
                });
            }
            ERR_SEC_INTERACTION_NOT_ALLOWED => {
                return Some(StoredStatus {
                    configured: true,
                    available: false,
                    reason_code: Some("credentials.locked"),
                });
            }
            ERR_SEC_ITEM_NOT_FOUND => continue,
            other => {
                let err = map_osstatus(other, READ_FAILED);
                return Some(StoredStatus {
                    configured: false,
                    available: false,
                    reason_code: super::error_reason_code(&err),
                });
            }
        }
    }
    None
}

fn statuses_with(
    target_batches: &[Vec<String>],
    cached_hits: &[bool],
    mut probe: impl FnMut(&[String]) -> Option<StoredStatus>,
    mut check_capability: impl FnMut() -> (bool, Option<&'static str>),
) -> Vec<StoredStatus> {
    if target_batches.is_empty() {
        return Vec::new();
    }
    let mut resolved = Vec::with_capacity(target_batches.len());
    let mut has_miss = false;
    for (targets, cached) in target_batches.iter().zip(cached_hits.iter().copied()) {
        if cached {
            resolved.push(Some(StoredStatus {
                configured: true,
                available: true,
                reason_code: None,
            }));
        } else {
            let status = probe(targets);
            if status.is_none() {
                has_miss = true;
            }
            resolved.push(status);
        }
    }

    let miss_status = if has_miss {
        let (available, reason_code) = check_capability();
        Some(StoredStatus {
            configured: false,
            available,
            reason_code: if available {
                Some("credentials.not_set")
            } else {
                reason_code
            },
        })
    } else {
        None
    };

    resolved
        .into_iter()
        .map(|slot| slot.unwrap_or_else(|| miss_status.clone().expect("miss status")))
        .collect()
}

pub(super) fn status(targets: &[String]) -> StoredStatus {
    let cached = cache()
        .lock()
        .ok()
        .is_some_and(|guard| targets.iter().any(|target| guard.contains_key(target)));
    if cached {
        return StoredStatus {
            configured: true,
            available: true,
            reason_code: None,
        };
    }
    if let Some(found) = probe_targets(targets) {
        return found;
    }
    let (available, reason_code) = capability();
    StoredStatus {
        configured: false,
        available,
        reason_code: if available {
            Some("credentials.not_set")
        } else {
            reason_code
        },
    }
}

pub(super) fn statuses(target_batches: &[Vec<String>]) -> Vec<StoredStatus> {
    if target_batches.is_empty() {
        return Vec::new();
    }
    let cached_hits: Vec<bool> = match cache().lock() {
        Ok(guard) => target_batches
            .iter()
            .map(|targets| targets.iter().any(|target| guard.contains_key(target)))
            .collect(),
        Err(_) => vec![false; target_batches.len()],
    };
    statuses_with(target_batches, &cached_hits, probe_targets, capability)
}

pub(super) fn read(target: &str, authorize: bool) -> Result<Option<String>, String> {
    if let Some(cached) = cache().lock().expect("keychain cache lock").get(target) {
        return Ok(Some(cached.as_str().to_owned()));
    }

    let mut query = base_query(target);
    unsafe {
        query.set(
            kSecMatchLimit as *const c_void,
            kSecMatchLimitOne as *const c_void,
        );
        query.set(
            kSecReturnData as *const c_void,
            CFBoolean::true_value().as_CFTypeRef(),
        );
        if !authorize {
            query.set(
                kSecUseAuthenticationUI as *const c_void,
                kSecUseAuthenticationUIFail as *const c_void,
            );
        }
    }

    let mut result: CFTypeRef = std::ptr::null();
    let status = unsafe { SecItemCopyMatching(query.as_concrete_TypeRef(), &mut result) };
    let _guard = CfReleaseGuard(result);
    if status == errSecItemNotFound {
        return Ok(None);
    }
    if status != errSecSuccess {
        return Err(map_osstatus(status, READ_FAILED));
    }
    if result.is_null() || unsafe { CFGetTypeID(result) != CFDataGetTypeID() } {
        return Err(format!(
            "{READ_FAILED}: macOS Keychain returned unexpected item payload"
        ));
    }
    let data_ref = result as core_foundation_sys::data::CFDataRef;
    let len = unsafe { CFDataGetLength(data_ref) };
    let bytes = if len <= 0 {
        Zeroizing::new(Vec::new())
    } else {
        let ptr = unsafe { CFDataGetBytePtr(data_ref) };
        if ptr.is_null() {
            return Err(format!(
                "{READ_FAILED}: macOS Keychain data pointer is null"
            ));
        }
        Zeroizing::new(unsafe { std::slice::from_raw_parts(ptr, len as usize) }.to_vec())
    };
    let value = std::str::from_utf8(&bytes)
        .map(str::to_owned)
        .map_err(|_| format!("{READ_FAILED}: Keychain credential is not valid UTF-8"))?;
    cache()
        .lock()
        .expect("keychain cache lock")
        .insert(target.to_owned(), Zeroizing::new(value.clone()));
    Ok(Some(value))
}

pub(super) fn write(target: &str, value: &str) -> Result<(), String> {
    cache().lock().expect("keychain cache lock").remove(target);

    let query = base_query(target);
    let data = CFData::from_buffer(value.as_bytes());
    let mut update = CFMutableDictionary::new();
    unsafe {
        update.set(kSecValueData as *const c_void, data.as_CFTypeRef());
    }

    let mut status =
        unsafe { SecItemUpdate(query.as_concrete_TypeRef(), update.as_concrete_TypeRef()) };
    if status == errSecItemNotFound {
        let mut add = base_query(target);
        unsafe {
            add.set(kSecValueData as *const c_void, data.as_CFTypeRef());
        }
        status = unsafe { SecItemAdd(add.as_concrete_TypeRef(), std::ptr::null_mut()) };
        if status == errSecDuplicateItem {
            status =
                unsafe { SecItemUpdate(query.as_concrete_TypeRef(), update.as_concrete_TypeRef()) };
        }
    }

    if status != errSecSuccess {
        return Err(map_osstatus(status, WRITE_FAILED));
    }

    cache()
        .lock()
        .expect("keychain cache lock")
        .insert(target.to_owned(), Zeroizing::new(value.to_owned()));
    Ok(())
}

pub(super) fn delete(targets: &[String]) -> Result<(), String> {
    {
        let mut guard = cache().lock().expect("keychain cache lock");
        for target in targets {
            guard.remove(target);
        }
    }

    for target in targets {
        let query = base_query(target);
        let status = unsafe { SecItemDelete(query.as_concrete_TypeRef()) };
        if status != errSecSuccess && status != errSecItemNotFound {
            return Err(map_osstatus(status, WRITE_FAILED));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_keychain_osstatus_to_stable_reason_codes() {
        let locked = map_osstatus(ERR_SEC_INTERACTION_NOT_ALLOWED, READ_FAILED);
        assert_eq!(
            super::super::error_reason_code(&locked),
            Some("credentials.locked")
        );

        let auth_failed = map_osstatus(errSecAuthFailed, READ_FAILED);
        assert_eq!(
            super::super::error_reason_code(&auth_failed),
            Some("credentials.locked")
        );

        let cancelled = map_osstatus(ERR_SEC_USER_CANCELED, WRITE_FAILED);
        assert_eq!(
            super::super::error_reason_code(&cancelled),
            Some("credentials.cancelled")
        );

        let missing = map_osstatus(ERR_SEC_NO_SUCH_KEYCHAIN, READ_FAILED);
        assert_eq!(
            super::super::error_reason_code(&missing),
            Some("credentials.no_service")
        );

        let generic = map_osstatus(-50, WRITE_FAILED);
        assert_eq!(
            super::super::error_reason_code(&generic),
            Some("credentials.write_failed")
        );
    }

    #[test]
    fn batch_statuses_calls_capability_once_for_multiple_misses() {
        let batches = vec![
            vec!["VRCS/API/profile/cached".to_owned()],
            vec!["VRCS/API/profile/found".to_owned()],
            vec!["VRCS/API/profile/missing-a".to_owned()],
            vec!["VRCS/API/profile/missing-b".to_owned()],
        ];
        let mut probe_calls = 0usize;
        let mut capability_calls = 0usize;

        let results = statuses_with(
            &batches,
            &[true, false, false, false],
            |targets| {
                probe_calls += 1;
                (targets[0] == "VRCS/API/profile/found").then_some(StoredStatus {
                    configured: true,
                    available: true,
                    reason_code: None,
                })
            },
            || {
                capability_calls += 1;
                (false, Some("credentials.locked"))
            },
        );

        assert_eq!(probe_calls, 3);
        assert_eq!(capability_calls, 1);
        assert_eq!(
            results,
            vec![
                StoredStatus {
                    configured: true,
                    available: true,
                    reason_code: None,
                },
                StoredStatus {
                    configured: true,
                    available: true,
                    reason_code: None,
                },
                StoredStatus {
                    configured: false,
                    available: false,
                    reason_code: Some("credentials.locked"),
                },
                StoredStatus {
                    configured: false,
                    available: false,
                    reason_code: Some("credentials.locked"),
                },
            ]
        );
    }

    #[test]
    fn batch_statuses_skips_capability_when_no_profile_misses() {
        let batches = vec![
            vec!["VRCS/API/profile/a".to_owned()],
            vec!["VRCS/API/profile/b".to_owned()],
        ];
        let mut capability_calls = 0usize;
        let results = statuses_with(
            &batches,
            &[false, true],
            |_| {
                Some(StoredStatus {
                    configured: true,
                    available: true,
                    reason_code: None,
                })
            },
            || {
                capability_calls += 1;
                (true, None)
            },
        );
        assert_eq!(capability_calls, 0);
        assert!(
            results
                .iter()
                .all(|status| status.configured && status.available)
        );
    }

    #[test]
    #[ignore = "touches login Keychain"]
    fn keychain_round_trip_writes_reads_and_deletes_ephemeral_item() {
        let account = format!("VRCS/test/{}", uuid::Uuid::new_v4());
        let secret = "vrcs-macos-keychain-roundtrip-secret";
        write(&account, secret).unwrap();
        assert_eq!(read(&account, false).unwrap().as_deref(), Some(secret));
        let targets = [account];
        let state = status(&targets);
        assert!(state.configured);
        assert!(state.available);
        assert_eq!(state.reason_code, None);
        delete(&targets).unwrap();
        assert_eq!(read(&targets[0], false).unwrap(), None);
    }
}
