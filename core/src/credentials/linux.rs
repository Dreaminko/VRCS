use std::collections::{HashMap, HashSet};
use std::sync::{OnceLock, mpsc};
use std::time::Duration;

use secret_service::blocking::{Item, SecretService};
use secret_service::{EncryptionType, Error};
use zeroize::Zeroizing;

use super::StoredStatus;

const READ_FAILED: &str = "credentials.read_failed";
const WRITE_FAILED: &str = "credentials.write_failed";
const NON_INTERACTIVE_TIMEOUT: Duration = Duration::from_secs(5);
const INTERACTIVE_TIMEOUT: Duration = Duration::from_secs(60);

fn attributes(target: &str) -> HashMap<&str, &str> {
    HashMap::from([("application", "VRCS"), ("target", target)])
}

fn is_persistent_item(item: &Item<'_>) -> bool {
    !item
        .item_path
        .as_str()
        .starts_with("/org/freedesktop/secrets/collection/session/")
}

fn is_transport_error(error: &Error) -> bool {
    match error {
        Error::PromptDisconnected => true,
        Error::Zbus(zbus_err) => {
            let detail = zbus_err.to_string();
            !detail.contains("org.freedesktop.Secret.Error.IsLocked")
                && !detail.contains("org.freedesktop.DBus.Error.ServiceUnknown")
                && !detail.contains("org.freedesktop.DBus.Error.NameHasNoOwner")
                && !detail.contains("org.freedesktop.DBus.Error.Spawn.ServiceNotFound")
        }
        _ => false,
    }
}

fn failure(error: Error, operation: &'static str) -> String {
    let detail = error.to_string();
    let is_zbus = matches!(error, Error::Zbus(_));
    let reason = match error {
        Error::Locked => "credentials.locked",
        Error::Prompt => "credentials.cancelled",
        Error::Unavailable => "credentials.no_service",
        _ if detail.contains("org.freedesktop.Secret.Error.IsLocked") => "credentials.locked",
        _ if detail.contains("org.freedesktop.DBus.Error.ServiceUnknown")
            || detail.contains("org.freedesktop.DBus.Error.NameHasNoOwner")
            || detail.contains("org.freedesktop.DBus.Error.Spawn.ServiceNotFound")
            || detail.contains("session bus")
            || detail.contains("DBUS_SESSION_BUS_ADDRESS")
            || detail.contains("Cannot autolaunch D-Bus")
            || (is_zbus && detail.contains("No such file or directory")) =>
        {
            "credentials.no_service"
        }
        _ => operation,
    };
    format!("{reason}: {detail}")
}

enum Request {
    Capability(mpsc::SyncSender<(bool, Option<&'static str>)>),
    Status {
        targets: Vec<String>,
        reply: mpsc::SyncSender<StoredStatus>,
    },
    Statuses {
        target_batches: Vec<Vec<String>>,
        reply: mpsc::SyncSender<Vec<StoredStatus>>,
    },
    Read {
        target: String,
        authorize: bool,
        reply: mpsc::SyncSender<Result<Option<String>, String>>,
    },
    Write {
        target: String,
        value: Zeroizing<String>,
        reply: mpsc::SyncSender<Result<(), String>>,
    },
    Delete {
        targets: Vec<String>,
        reply: mpsc::SyncSender<Result<(), String>>,
    },
}

#[derive(Default)]
struct KeyringWorker {
    service: Option<SecretService<'static>>,
    cache: HashMap<String, Zeroizing<String>>,
}

impl KeyringWorker {
    fn run_with_service<T>(
        &mut self,
        operation: &'static str,
        mut f: impl FnMut(&SecretService<'static>) -> Result<T, Error>,
    ) -> Result<T, String> {
        for attempt in 0..2 {
            if self.service.is_none() {
                self.service = Some(
                    SecretService::connect(EncryptionType::Dh)
                        .map_err(|err| failure(err, operation))?,
                );
            }
            let service = self.service.as_ref().expect("connected SecretService");
            match f(service) {
                Ok(value) => return Ok(value),
                Err(error) if attempt == 0 && is_transport_error(&error) => {
                    self.service = None;
                }
                Err(error) => return Err(failure(error, operation)),
            }
        }
        unreachable!("loop returns on second attempt")
    }

    fn capability(&mut self) -> (bool, Option<&'static str>) {
        let result = self.run_with_service(READ_FAILED, |service| {
            match service.get_default_collection() {
                Ok(collection) => collection.ensure_unlocked(),
                Err(Error::NoResult) => Ok(()),
                Err(error) => Err(error),
            }
        });
        match result {
            Ok(()) => (true, None),
            Err(error) => (false, super::error_reason_code(&error)),
        }
    }

    fn status(&mut self, targets: &[String]) -> StoredStatus {
        if targets.iter().any(|target| self.cache.contains_key(target)) {
            return StoredStatus {
                configured: true,
                available: true,
                reason_code: None,
            };
        }
        let result = self.run_with_service(READ_FAILED, |service| {
            for target in targets {
                let items = service.search_items(attributes(target))?;
                if items.unlocked.iter().any(is_persistent_item) {
                    return Ok(StoredStatus {
                        configured: true,
                        available: true,
                        reason_code: None,
                    });
                }
                if items.locked.iter().any(is_persistent_item) {
                    return Ok(StoredStatus {
                        configured: true,
                        available: false,
                        reason_code: Some("credentials.locked"),
                    });
                }
            }
            match service.get_default_collection() {
                Ok(collection) => collection.ensure_unlocked()?,
                Err(Error::NoResult) => (),
                Err(error) => return Err(error),
            }
            Ok(StoredStatus {
                configured: false,
                available: true,
                reason_code: Some("credentials.not_set"),
            })
        });
        result.unwrap_or_else(|error| StoredStatus {
            configured: false,
            available: false,
            reason_code: super::error_reason_code(&error),
        })
    }

    fn statuses(&mut self, target_batches: &[Vec<String>]) -> Vec<StoredStatus> {
        if target_batches.is_empty() {
            return Vec::new();
        }
        let cache = &self.cache;
        let cached_matches: Vec<bool> = target_batches
            .iter()
            .map(|targets| targets.iter().any(|target| cache.contains_key(target)))
            .collect();
        if cached_matches.iter().all(|hit| *hit) {
            return vec![
                StoredStatus {
                    configured: true,
                    available: true,
                    reason_code: None,
                };
                target_batches.len()
            ];
        }
        let mut results: Vec<Option<StoredStatus>> = cached_matches
            .into_iter()
            .map(|hit| {
                hit.then_some(StoredStatus {
                    configured: true,
                    available: true,
                    reason_code: None,
                })
            })
            .collect();

        let service_result = self.run_with_service(READ_FAILED, |service| {
            resolve_uncached_statuses(
                target_batches,
                &results,
                || search_vrcs_targets(service),
                || check_default_collection_unlocked(service),
            )
        });

        match service_result {
            Ok(resolved) => resolved,
            Err(error) => {
                let fallback = StoredStatus {
                    configured: false,
                    available: false,
                    reason_code: super::error_reason_code(&error),
                };
                for slot in &mut results {
                    if slot.is_none() {
                        *slot = Some(fallback.clone());
                    }
                }
                results
                    .into_iter()
                    .map(|slot| slot.expect("resolved status"))
                    .collect()
            }
        }
    }

    fn read(&mut self, target: &str, authorize: bool) -> Result<Option<String>, String> {
        if let Some(cached) = self.cache.get(target) {
            return Ok(Some(cached.as_str().to_owned()));
        }
        let secret = self.run_with_service(READ_FAILED, |service| {
            let mut items = service.search_items(attributes(target))?;
            if !items.unlocked.iter().any(is_persistent_item)
                && !items.locked.iter().any(is_persistent_item)
                && unlock_default_if_locked(service, authorize)?
            {
                items = service.search_items(attributes(target))?;
            }
            let item = if let Some(item) = items.unlocked.into_iter().find(is_persistent_item) {
                item
            } else if let Some(item) = items.locked.into_iter().find(is_persistent_item) {
                if !authorize {
                    return Err(Error::Locked);
                }
                item.unlock()?;
                item
            } else {
                return Ok(None);
            };
            item.ensure_unlocked()?;
            item.get_secret().map(|bytes| Some(Zeroizing::new(bytes)))
        })?;
        let Some(bytes) = secret else {
            return Ok(None);
        };
        let value = std::str::from_utf8(&bytes)
            .map(str::to_owned)
            .map_err(|_| format!("{READ_FAILED}: Secret Service credential is not valid UTF-8"))?;
        self.cache
            .insert(target.to_owned(), Zeroizing::new(value.clone()));
        Ok(Some(value))
    }

    fn write(&mut self, target: &str, value: Zeroizing<String>) -> Result<(), String> {
        self.cache.remove(target);
        self.run_with_service(WRITE_FAILED, |service| {
            let collection = match service.get_default_collection() {
                Ok(collection) => collection,
                Err(Error::NoResult) => service.create_collection("VRCS", "default")?,
                Err(error) => return Err(error),
            };
            if collection.is_locked()? {
                collection.unlock()?;
            }
            collection.ensure_unlocked()?;
            collection.create_item(
                target,
                attributes(target),
                value.as_bytes(),
                true,
                "text/plain; charset=utf-8",
            )?;
            Ok(())
        })?;
        self.cache.insert(target.to_owned(), value);
        Ok(())
    }

    fn delete(&mut self, targets: &[String]) -> Result<(), String> {
        let mut previous_cache = Vec::new();
        for target in targets {
            if let Some(value) = self.cache.remove(target) {
                previous_cache.push((target.clone(), value));
            }
        }
        let mut deleted_items: Vec<(String, Zeroizing<Vec<u8>>)> = Vec::new();
        let result = self.run_with_service(WRITE_FAILED, |service| {
            let mut to_delete = Vec::new();
            for target in targets {
                let items = service.search_items(attributes(target))?;
                let found = items.unlocked.into_iter().chain(items.locked);
                for item in found.filter(is_persistent_item) {
                    to_delete.push((target.clone(), item));
                }
            }
            for (target, item) in to_delete {
                if item.is_locked()? {
                    item.unlock()?;
                }
                item.ensure_unlocked()?;
                let secret = item.get_secret().map(Zeroizing::new)?;
                item.delete()?;
                deleted_items.push((target, secret));
            }
            Ok(())
        });
        if result.is_err() {
            for (target, value) in previous_cache {
                self.cache.insert(target, value);
            }
            if !deleted_items.is_empty()
                && let Err(rollback_error) = self.run_with_service(WRITE_FAILED, |service| {
                    let collection = match service.get_default_collection() {
                        Ok(collection) => collection,
                        Err(Error::NoResult) => service.create_collection("VRCS", "default")?,
                        Err(error) => return Err(error),
                    };
                    if collection.is_locked()? {
                        collection.unlock()?;
                    }
                    collection.ensure_unlocked()?;
                    for (target, secret) in &deleted_items {
                        collection.create_item(
                            target,
                            attributes(target),
                            secret.as_slice(),
                            false,
                            "text/plain; charset=utf-8",
                        )?;
                    }
                    Ok(())
                })
            {
                tracing::warn!(
                    error = %rollback_error,
                    count = deleted_items.len(),
                    "Failed to restore deleted keyring items after partial delete error"
                );
            }
        }
        result
    }
}

fn search_vrcs_targets(
    service: &SecretService<'_>,
) -> Result<(HashSet<String>, HashSet<String>), Error> {
    let items = service.search_items(HashMap::from([("application", "VRCS")]))?;
    let mut unlocked_targets = HashSet::new();
    for item in items
        .unlocked
        .iter()
        .filter(|item| is_persistent_item(item))
    {
        if let Some(target) = item.get_attributes()?.remove("target") {
            unlocked_targets.insert(target);
        }
    }
    let mut locked_targets = HashSet::new();
    for item in items.locked.iter().filter(|item| is_persistent_item(item)) {
        if let Some(target) = item.get_attributes()?.remove("target") {
            locked_targets.insert(target);
        }
    }
    Ok((unlocked_targets, locked_targets))
}

fn check_default_collection_unlocked(service: &SecretService<'_>) -> Result<(), Error> {
    match service.get_default_collection() {
        Ok(collection) => collection.ensure_unlocked(),
        Err(Error::NoResult) => Ok(()),
        Err(error) => Err(error),
    }
}

fn resolve_uncached_statuses(
    target_batches: &[Vec<String>],
    cached_results: &[Option<StoredStatus>],
    mut search_all: impl FnMut() -> Result<(HashSet<String>, HashSet<String>), Error>,
    mut check_default_unlocked: impl FnMut() -> Result<(), Error>,
) -> Result<Vec<StoredStatus>, Error> {
    let (unlocked_targets, locked_targets) = search_all()?;
    let mut resolved = cached_results.to_vec();
    let mut has_miss = false;
    for (targets, slot) in target_batches.iter().zip(resolved.iter_mut()) {
        if slot.is_some() {
            continue;
        }
        let found = targets.iter().find_map(|target| {
            if unlocked_targets.contains(target) {
                Some(StoredStatus {
                    configured: true,
                    available: true,
                    reason_code: None,
                })
            } else if locked_targets.contains(target) {
                Some(StoredStatus {
                    configured: true,
                    available: false,
                    reason_code: Some("credentials.locked"),
                })
            } else {
                None
            }
        });
        if let Some(status) = found {
            *slot = Some(status);
        } else {
            has_miss = true;
        }
    }

    let miss_status = if has_miss {
        match check_default_unlocked() {
            Ok(()) => StoredStatus {
                configured: false,
                available: true,
                reason_code: Some("credentials.not_set"),
            },
            Err(error) if is_transport_error(&error) => return Err(error),
            Err(error) => {
                let message = failure(error, READ_FAILED);
                StoredStatus {
                    configured: false,
                    available: false,
                    reason_code: super::error_reason_code(&message),
                }
            }
        }
    } else {
        StoredStatus {
            configured: false,
            available: true,
            reason_code: Some("credentials.not_set"),
        }
    };

    Ok(resolved
        .into_iter()
        .map(|slot| slot.unwrap_or_else(|| miss_status.clone()))
        .collect())
}

fn unlock_default_if_locked(service: &SecretService<'_>, authorize: bool) -> Result<bool, Error> {
    let collection = match service.get_default_collection() {
        Ok(collection) => collection,
        Err(Error::NoResult) => return Ok(false),
        Err(error) => return Err(error),
    };
    if !collection.is_locked()? {
        return Ok(false);
    }
    if !authorize {
        return Err(Error::Locked);
    }
    collection.unlock()?;
    collection.ensure_unlocked()?;
    Ok(true)
}

fn worker_sender() -> &'static mpsc::Sender<Request> {
    static SENDER: OnceLock<mpsc::Sender<Request>> = OnceLock::new();
    SENDER.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<Request>();
        std::thread::Builder::new()
            .name("vrcs-keyring".into())
            .spawn(move || {
                let mut worker = KeyringWorker::default();
                while let Ok(request) = rx.recv() {
                    match request {
                        Request::Capability(reply) => {
                            let _ = reply.send(worker.capability());
                        }
                        Request::Status { targets, reply } => {
                            let _ = reply.send(worker.status(&targets));
                        }
                        Request::Statuses {
                            target_batches,
                            reply,
                        } => {
                            let _ = reply.send(worker.statuses(&target_batches));
                        }
                        Request::Read {
                            target,
                            authorize,
                            reply,
                        } => {
                            let _ = reply.send(worker.read(&target, authorize));
                        }
                        Request::Write {
                            target,
                            value,
                            reply,
                        } => {
                            let _ = reply.send(worker.write(&target, value));
                        }
                        Request::Delete { targets, reply } => {
                            let _ = reply.send(worker.delete(&targets));
                        }
                    }
                }
            })
            .expect("spawn vrcs-keyring thread");
        tx
    })
}

#[derive(Clone, Copy)]
enum RequestError {
    Timeout,
    Disconnected,
}

impl RequestError {
    fn detail(self) -> &'static str {
        match self {
            Self::Timeout => "Secret Service request timed out",
            Self::Disconnected => "Secret Service worker disconnected",
        }
    }
}

fn send_request<T>(
    timeout: Duration,
    build: impl FnOnce(mpsc::SyncSender<T>) -> Request,
    on_error: impl FnOnce(RequestError) -> T,
) -> T {
    let (reply_tx, reply_rx) = mpsc::sync_channel(1);
    if worker_sender().send(build(reply_tx)).is_err() {
        tracing::error!("Linux keyring worker disconnected");
        return on_error(RequestError::Disconnected);
    }
    match reply_rx.recv_timeout(timeout) {
        Ok(reply) => reply,
        Err(mpsc::RecvTimeoutError::Timeout) => on_error(RequestError::Timeout),
        Err(mpsc::RecvTimeoutError::Disconnected) => {
            tracing::error!("Linux keyring worker disconnected");
            on_error(RequestError::Disconnected)
        }
    }
}

pub(super) fn capability() -> (bool, Option<&'static str>) {
    send_request(NON_INTERACTIVE_TIMEOUT, Request::Capability, |_| {
        (false, Some("credentials.read_failed"))
    })
}

pub(super) fn status(targets: &[String]) -> StoredStatus {
    let owned = targets.to_vec();
    send_request(
        NON_INTERACTIVE_TIMEOUT,
        |reply| Request::Status {
            targets: owned,
            reply,
        },
        |_| StoredStatus {
            configured: false,
            available: false,
            reason_code: Some("credentials.read_failed"),
        },
    )
}

pub(super) fn statuses(target_batches: &[Vec<String>]) -> Vec<StoredStatus> {
    if target_batches.is_empty() {
        return Vec::new();
    }
    let count = target_batches.len();
    let owned = target_batches.to_vec();
    send_request(
        NON_INTERACTIVE_TIMEOUT,
        |reply| Request::Statuses {
            target_batches: owned,
            reply,
        },
        |_| {
            vec![
                StoredStatus {
                    configured: false,
                    available: false,
                    reason_code: Some("credentials.read_failed"),
                };
                count
            ]
        },
    )
}

pub(super) fn read(target: &str, authorize: bool) -> Result<Option<String>, String> {
    let timeout = if authorize {
        INTERACTIVE_TIMEOUT
    } else {
        NON_INTERACTIVE_TIMEOUT
    };
    let owned = target.to_owned();
    send_request(
        timeout,
        |reply| Request::Read {
            target: owned,
            authorize,
            reply,
        },
        |error| Err(format!("{READ_FAILED}: {}", error.detail())),
    )
}

pub(super) fn write(target: &str, value: &str) -> Result<(), String> {
    let owned_target = target.to_owned();
    let owned_value = Zeroizing::new(value.to_owned());
    send_request(
        INTERACTIVE_TIMEOUT,
        |reply| Request::Write {
            target: owned_target,
            value: owned_value,
            reply,
        },
        |error| Err(format!("{WRITE_FAILED}: {}", error.detail())),
    )
}

pub(super) fn delete(targets: &[String]) -> Result<(), String> {
    let owned = targets.to_vec();
    send_request(
        INTERACTIVE_TIMEOUT,
        |reply| Request::Delete {
            targets: owned,
            reply,
        },
        |error| Err(format!("{WRITE_FAILED}: {}", error.detail())),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_transport_and_lock_errors_accurately() {
        assert!(is_transport_error(&Error::PromptDisconnected));
        assert!(!is_transport_error(&Error::Locked));
        assert!(!is_transport_error(&Error::Prompt));
        assert_eq!(
            failure(Error::Locked, READ_FAILED),
            format!("credentials.locked: {}", Error::Locked)
        );
    }

    #[test]
    fn batch_status_searches_once_and_checks_default_collection_at_most_once() {
        let target_batches = vec![
            vec!["VRCS/API/profile/cached".to_owned()],
            vec!["VRCS/API/profile/unlocked".to_owned()],
            vec!["VRCS/API/profile/locked".to_owned()],
            vec![
                "VRCS/API/profile/missing-a".to_owned(),
                "VRCS/ASR/profile/missing-a".to_owned(),
            ],
            vec![
                "VRCS/API/profile/missing-b".to_owned(),
                "VRCS/ASR/profile/missing-b".to_owned(),
            ],
        ];
        let cached_results = vec![
            Some(StoredStatus {
                configured: true,
                available: true,
                reason_code: None,
            }),
            None,
            None,
            None,
            None,
        ];
        let mut search_calls = 0usize;
        let mut default_checks = 0usize;

        let statuses = resolve_uncached_statuses(
            &target_batches,
            &cached_results,
            || {
                search_calls += 1;
                Ok((
                    HashSet::from(["VRCS/API/profile/unlocked".to_owned()]),
                    HashSet::from(["VRCS/API/profile/locked".to_owned()]),
                ))
            },
            || {
                default_checks += 1;
                Ok(())
            },
        )
        .unwrap();

        assert_eq!(search_calls, 1);
        assert_eq!(default_checks, 1);
        assert_eq!(
            statuses,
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
                    configured: true,
                    available: false,
                    reason_code: Some("credentials.locked"),
                },
                StoredStatus {
                    configured: false,
                    available: true,
                    reason_code: Some("credentials.not_set"),
                },
                StoredStatus {
                    configured: false,
                    available: true,
                    reason_code: Some("credentials.not_set"),
                },
            ]
        );
    }

    #[test]
    fn batch_status_skips_default_collection_check_when_all_profiles_hit() {
        let target_batches = vec![
            vec!["VRCS/API/profile/one".to_owned()],
            vec!["VRCS/API/profile/two".to_owned()],
        ];
        let mut search_calls = 0usize;
        let mut default_checks = 0usize;

        let statuses = resolve_uncached_statuses(
            &target_batches,
            &[None, None],
            || {
                search_calls += 1;
                Ok((
                    HashSet::from([
                        "VRCS/API/profile/one".to_owned(),
                        "VRCS/API/profile/two".to_owned(),
                    ]),
                    HashSet::new(),
                ))
            },
            || {
                default_checks += 1;
                Ok(())
            },
        )
        .unwrap();

        assert_eq!(search_calls, 1);
        assert_eq!(default_checks, 0);
        assert!(
            statuses
                .iter()
                .all(|status| status.configured && status.available)
        );
    }

    #[test]
    fn batch_status_reports_locked_keyring_for_misses_while_preserving_hits() {
        let target_batches = vec![
            vec!["VRCS/API/profile/hit".to_owned()],
            vec!["VRCS/API/profile/miss-a".to_owned()],
            vec!["VRCS/API/profile/miss-b".to_owned()],
        ];
        let mut default_checks = 0usize;

        let statuses = resolve_uncached_statuses(
            &target_batches,
            &[None, None, None],
            || {
                Ok((
                    HashSet::from(["VRCS/API/profile/hit".to_owned()]),
                    HashSet::new(),
                ))
            },
            || {
                default_checks += 1;
                Err(Error::Locked)
            },
        )
        .unwrap();

        assert_eq!(default_checks, 1);
        assert_eq!(
            statuses[0],
            StoredStatus {
                configured: true,
                available: true,
                reason_code: None,
            }
        );
        for missed in &statuses[1..] {
            assert_eq!(
                *missed,
                StoredStatus {
                    configured: false,
                    available: false,
                    reason_code: Some("credentials.locked"),
                }
            );
        }
    }

    #[test]
    fn worker_statuses_skips_dbus_when_all_targets_are_cached() {
        let mut worker = KeyringWorker::default();
        worker.cache.insert(
            "VRCS/API/profile/cached".to_owned(),
            Zeroizing::new("secret".to_owned()),
        );
        let statuses = worker.statuses(&[vec!["VRCS/API/profile/cached".to_owned()]]);
        assert_eq!(
            statuses,
            vec![StoredStatus {
                configured: true,
                available: true,
                reason_code: None,
            }]
        );
    }
}
