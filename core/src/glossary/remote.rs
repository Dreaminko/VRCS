use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt;
use reqwest::header::{ETAG, IF_MODIFIED_SINCE, IF_NONE_MATCH, LAST_MODIFIED};
use serde::Deserialize;

use crate::config::{
    GlossaryCategory, GlossaryEntry, MAX_STORED_GLOSSARY_ENTRIES, is_glossary_loopback_url,
    is_safe_glossary_ip, normalize_v1_glossary_entry, validate_glossary_entries,
    validate_glossary_source_url, validate_glossary_target_url,
};

use super::rules::canonicalize_entries;
use super::types::{GlossaryRefreshError, matching_state_mut, subscription_error};
use super::{GlossaryStore, build_snapshot, now};

const MAX_SOURCE_BYTES: usize = 1024 * 1024;

#[derive(Debug, Deserialize)]
struct RemoteGlossaryHeader {
    version: u32,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RemoteGlossaryV1 {
    #[allow(dead_code)]
    version: u32,
    #[serde(default)]
    name: Option<String>,
    entries: Vec<RemoteGlossaryEntryV1>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RemoteGlossaryEntryV1 {
    source: String,
    #[serde(default)]
    target: Option<String>,
    #[serde(default)]
    category: GlossaryCategory,
    #[serde(default)]
    case_sensitive: bool,
}

#[derive(Debug, Deserialize)]
struct RemoteGlossaryV2 {
    #[allow(dead_code)]
    version: u32,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    description: Option<String>,
    entries: Vec<GlossaryEntry>,
}

pub(super) enum FetchResult {
    NotModified,
    Updated {
        source_name: Option<String>,
        entries: Vec<GlossaryEntry>,
        etag: Option<String>,
        last_modified: Option<String>,
    },
}

pub(super) struct SafeDnsResolver {
    pub(super) allow_loopback: bool,
    pub(super) allow_active_proxy_host: bool,
}

impl reqwest::dns::Resolve for SafeDnsResolver {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let allow_loopback = self.allow_loopback;
        let allow_active_proxy_host = self.allow_active_proxy_host;
        Box::pin(async move {
            let host = name.as_str().to_owned();
            let addrs: Vec<SocketAddr> = tokio::net::lookup_host((host.as_str(), 0))
                .await
                .map_err(|error| Box::new(error) as Box<dyn std::error::Error + Send + Sync>)?
                .collect();
            let bypass_for_proxy =
                allow_active_proxy_host && crate::proxy::is_active_proxy_host(&host);
            if addrs.is_empty()
                || (!bypass_for_proxy
                    && addrs
                        .iter()
                        .any(|addr| !is_safe_glossary_ip(addr.ip(), allow_loopback)))
            {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    format!("Glossary host resolves to a blocked address: {host}"),
                )
                .into());
            }
            Ok(Box::new(addrs.into_iter()) as reqwest::dns::Addrs)
        })
    }
}

pub(super) fn glossary_redirect_policy(allow_loopback: bool) -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(move |attempt| {
        if attempt.previous().len() >= 3 {
            return attempt.error(std::io::Error::other(
                "Glossary source exceeded maximum redirects",
            ));
        }
        if let Err(detail) = validate_glossary_target_url(attempt.url(), allow_loopback) {
            return attempt.error(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                detail,
            ));
        }
        attempt.follow()
    })
}

pub(super) fn build_glossary_http_client(allow_loopback: bool) -> Result<reqwest::Client, String> {
    let mut builder = crate::http_client_builder()
        .timeout(Duration::from_secs(10))
        .dns_resolver(Arc::new(SafeDnsResolver {
            allow_loopback,
            allow_active_proxy_host: !allow_loopback,
        }))
        .redirect(glossary_redirect_policy(allow_loopback));
    if allow_loopback {
        builder = builder.no_proxy();
    }
    builder
        .build()
        .map_err(|error| format!("Failed to create glossary HTTP client: {error}"))
}

pub(super) async fn fetch_remote(
    remote_client: &reqwest::Client,
    loopback_client: &reqwest::Client,
    url: &str,
    etag: Option<&str>,
    last_modified: Option<&str>,
) -> Result<FetchResult, GlossaryRefreshError> {
    let url = url.trim();
    validate_glossary_source_url(url)
        .map_err(|detail| subscription_error("glossary_subscription.invalid_url", detail))?;
    let parsed_url = reqwest::Url::parse(url).map_err(|_| {
        subscription_error(
            "glossary_subscription.invalid_url",
            "Glossary source URL is invalid",
        )
    })?;
    let allow_loopback = is_glossary_loopback_url(&parsed_url);
    let client = if allow_loopback {
        loopback_client
    } else {
        remote_client
    };
    let mut request = client.get(parsed_url);
    if let Some(etag) = etag {
        request = request.header(IF_NONE_MATCH, etag);
    }
    if let Some(last_modified) = last_modified {
        request = request.header(IF_MODIFIED_SINCE, last_modified);
    }
    let response = request.send().await.map_err(|error| {
        let code = if error.is_redirect() {
            "glossary_subscription.invalid_redirect"
        } else {
            "glossary_subscription.fetch_failed"
        };
        subscription_error(code, error.to_string())
    })?;
    validate_glossary_target_url(response.url(), allow_loopback)
        .map_err(|detail| subscription_error("glossary_subscription.invalid_redirect", detail))?;
    if response.status() == reqwest::StatusCode::NOT_MODIFIED {
        return Ok(FetchResult::NotModified);
    }
    if !response.status().is_success() {
        return Err(subscription_error(
            "glossary_subscription.http_error",
            format!("Glossary source returned HTTP {}", response.status()),
        ));
    }
    if response
        .content_length()
        .is_some_and(|length| length > MAX_SOURCE_BYTES as u64)
    {
        return Err(subscription_error(
            "glossary_subscription.too_large",
            "Glossary source exceeds 1 MiB",
        ));
    }
    let headers = response.headers().clone();
    let mut body = Vec::new();
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|error| {
            subscription_error("glossary_subscription.fetch_failed", error.to_string())
        })?;
        if body.len() + chunk.len() > MAX_SOURCE_BYTES {
            return Err(subscription_error(
                "glossary_subscription.too_large",
                "Glossary source exceeds 1 MiB",
            ));
        }
        body.extend_from_slice(&chunk);
    }
    let header: RemoteGlossaryHeader = serde_json::from_slice(&body).map_err(|error| {
        subscription_error(
            "glossary_subscription.invalid_json",
            format!("Glossary JSON is invalid: {error}"),
        )
    })?;
    let (raw_name, mut entries) = match header.version {
        1 => {
            let document: RemoteGlossaryV1 = serde_json::from_slice(&body).map_err(|error| {
                subscription_error(
                    "glossary_subscription.invalid_json",
                    format!("Glossary JSON is invalid: {error}"),
                )
            })?;
            let entries = document
                .entries
                .into_iter()
                .map(|entry| {
                    let mut item = GlossaryEntry {
                        source: entry.source,
                        target: entry.target,
                        category: entry.category,
                        case_sensitive: entry.case_sensitive,
                        ..Default::default()
                    };
                    normalize_v1_glossary_entry(&mut item);
                    item
                })
                .collect();
            (document.name, entries)
        }
        2 => {
            let document: RemoteGlossaryV2 = serde_json::from_slice(&body).map_err(|error| {
                subscription_error(
                    "glossary_subscription.invalid_json",
                    format!("Glossary JSON is invalid: {error}"),
                )
            })?;
            if document
                .description
                .as_deref()
                .is_some_and(|desc| desc.trim().chars().count() > 300)
            {
                return Err(subscription_error(
                    "glossary_subscription.invalid_json",
                    "Glossary description cannot exceed 300 characters",
                ));
            }
            (document.name, document.entries)
        }
        other => {
            return Err(subscription_error(
                "glossary_subscription.unsupported_version",
                format!("Unsupported glossary version: {other}"),
            ));
        }
    };
    validate_remote_entries(&entries)?;
    canonicalize_entries(&mut entries);
    let source_name = raw_name
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty());
    if source_name
        .as_ref()
        .is_some_and(|name| name.chars().count() > 100)
    {
        return Err(subscription_error(
            "glossary_subscription.invalid_json",
            "Glossary name cannot exceed 100 characters",
        ));
    }
    Ok(FetchResult::Updated {
        source_name,
        entries,
        etag: header_text(&headers, ETAG),
        last_modified: header_text(&headers, LAST_MODIFIED),
    })
}

pub(super) fn validate_remote_entries(
    entries: &[GlossaryEntry],
) -> Result<(), GlossaryRefreshError> {
    if entries.len() > MAX_STORED_GLOSSARY_ENTRIES {
        return Err(subscription_error(
            "glossary_subscription.too_many_entries",
            format!("Glossary source cannot exceed {MAX_STORED_GLOSSARY_ENTRIES} entries"),
        ));
    }
    validate_glossary_entries(entries, "Glossary source").map_err(|detail| {
        if detail.contains("duplicate source term") {
            subscription_error("glossary_subscription.duplicate_entry", detail)
        } else {
            subscription_error("glossary_subscription.invalid_entry", detail)
        }
    })
}

fn header_text(
    headers: &reqwest::header::HeaderMap,
    name: reqwest::header::HeaderName,
) -> Option<String> {
    headers
        .get(name)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned)
}

impl GlossaryStore {
    pub async fn refresh(&self, id: &str) -> Result<bool, GlossaryRefreshError> {
        let lock = self.subscription_refresh_lock(id);
        let _refresh = lock.lock().await;
        let (url, etag, last_modified) = {
            let mut state = self.state.write().expect("glossary state lock");
            let Some(sub) = state.subscriptions.iter_mut().find(|sub| sub.id == id) else {
                return Err(subscription_error(
                    "glossary_subscription.not_found",
                    format!("Glossary subscription was not found: {id}"),
                ));
            };
            if !sub.enabled {
                return Err(subscription_error(
                    "glossary_subscription.disabled",
                    format!("Glossary subscription is disabled: {id}"),
                ));
            }
            sub.state = "refreshing".into();
            sub.last_attempt_at = Some(now());
            sub.error_code = None;
            sub.detail = None;
            (sub.url.clone(), sub.etag.clone(), sub.last_modified.clone())
        };
        self.rebuild_snapshot();
        struct RefreshResetGuard<'a> {
            store: &'a GlossaryStore,
            id: &'a str,
            url: &'a str,
            armed: bool,
        }
        impl Drop for RefreshResetGuard<'_> {
            fn drop(&mut self) {
                if self.armed
                    && let Ok(mut state) = self.store.state.write()
                    && let Some(sub) =
                        matching_state_mut(&mut state.subscriptions, self.id, self.url)
                    && sub.state == "refreshing"
                {
                    sub.state = if sub.last_success_at.is_some() {
                        "ready".into()
                    } else {
                        "idle".into()
                    };
                    let current_snapshot = self.store.snapshot();
                    let snap = Arc::new(build_snapshot(&state, Some(&current_snapshot)));
                    drop(state);
                    self.store.commit_snapshot(snap);
                }
            }
        }
        let mut reset_guard = RefreshResetGuard {
            store: self,
            id,
            url: &url,
            armed: true,
        };
        let result = fetch_remote(
            &self.remote_client,
            &self.loopback_client,
            &url,
            etag.as_deref(),
            last_modified.as_deref(),
        )
        .await;
        reset_guard.armed = false;
        match result {
            Ok(FetchResult::NotModified) => {
                let updated = {
                    let mut state = self.state.write().expect("glossary state lock");
                    if let Some(sub) = matching_state_mut(&mut state.subscriptions, id, &url)
                        .filter(|sub| sub.enabled)
                    {
                        sub.state = "ready".into();
                        sub.last_success_at = Some(now());
                        true
                    } else {
                        false
                    }
                };
                if updated {
                    self.rebuild_snapshot();
                    self.save_cache_async().await;
                }
                Ok(false)
            }
            Ok(FetchResult::Updated {
                source_name,
                entries,
                etag,
                last_modified,
            }) => {
                let entries_changed = {
                    let mut state = self.state.write().expect("glossary state lock");
                    if let Some(sub) = matching_state_mut(&mut state.subscriptions, id, &url)
                        .filter(|sub| sub.enabled)
                    {
                        let entries_changed = sub.entries != entries;
                        sub.source_name = source_name;
                        sub.entries = entries;
                        sub.etag = etag;
                        sub.last_modified = last_modified;
                        sub.state = "ready".into();
                        sub.last_success_at = Some(now());
                        Some(entries_changed)
                    } else {
                        None
                    }
                };
                let Some(entries_changed) = entries_changed else {
                    return Ok(false);
                };
                self.rebuild_snapshot();
                self.save_cache_async().await;
                Ok(entries_changed)
            }
            Err(error) => {
                {
                    let mut state = self.state.write().expect("glossary state lock");
                    let Some(sub) = matching_state_mut(&mut state.subscriptions, id, &url)
                        .filter(|sub| sub.enabled)
                    else {
                        return Ok(false);
                    };
                    sub.state = if sub.last_success_at.is_some() {
                        "stale".into()
                    } else {
                        "error".into()
                    };
                    sub.error_code = Some(error.code.into());
                    sub.detail = Some(error.detail.clone());
                }
                self.rebuild_snapshot();
                Err(error)
            }
        }
    }

    pub async fn refresh_all(&self) -> bool {
        let ids = self
            .state
            .read()
            .expect("glossary state lock")
            .subscriptions
            .iter()
            .filter(|sub| sub.enabled)
            .map(|sub| sub.id.clone())
            .collect::<Vec<_>>();
        self.refresh_ids(&ids).await
    }

    pub async fn refresh_ids(&self, ids: &[String]) -> bool {
        let results = futures_util::future::join_all(ids.iter().map(|id| async move {
            match self.refresh(id).await {
                Ok(updated) => updated,
                Err(error) => {
                    tracing::warn!(subscription_id = %id, code = error.code, detail = %error.detail, "glossary subscription refresh failed");
                    false
                }
            }
        }))
        .await;
        results.into_iter().any(|updated| updated)
    }
}
