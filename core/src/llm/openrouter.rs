//! OpenRouter catalog metadata and its normalized reasoning controls.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::sync::{Mutex, watch};
use tokio::time::Instant;

use super::{LlmError, http, openai_compatible};
use crate::config::ApiProfile;

pub use super::model_catalog::{ModelCatalog, ModelDetails, ReasoningOptions};

const FRESH_TTL: Duration = Duration::from_secs(300);
const ERROR_TTL: Duration = Duration::from_secs(60);
const MAX_STALE_AGE: Duration = Duration::from_secs(3600);

type FetchResult = Result<Arc<ModelCatalog>, LlmError>;

struct CacheEntry {
    profile: ApiProfile,
    catalog: Option<(Arc<ModelCatalog>, Instant)>,
    last_error: Option<(LlmError, Instant)>,
}

struct InFlightFetch {
    generation: u64,
    profile: ApiProfile,
    rx: watch::Receiver<Option<FetchResult>>,
}

#[derive(Default)]
struct CacheState {
    entries: BTreeMap<String, CacheEntry>,
    in_flight: BTreeMap<String, InFlightFetch>,
    next_generation: u64,
}

impl CacheState {
    fn next_generation(&mut self) -> u64 {
        self.next_generation = self.next_generation.wrapping_add(1);
        self.next_generation
    }
}

#[derive(Clone)]
pub(super) struct CatalogCache {
    state: Arc<Mutex<CacheState>>,
    fresh_ttl: Duration,
    error_ttl: Duration,
    max_stale_age: Duration,
}

impl Default for CatalogCache {
    fn default() -> Self {
        Self {
            state: Arc::new(Mutex::new(CacheState::default())),
            fresh_ttl: FRESH_TTL,
            error_ttl: ERROR_TTL,
            max_stale_age: MAX_STALE_AGE,
        }
    }
}

impl CatalogCache {
    #[cfg(test)]
    fn with_ttls(fresh_ttl: Duration, error_ttl: Duration, max_stale_age: Duration) -> Self {
        Self {
            state: Arc::new(Mutex::new(CacheState::default())),
            fresh_ttl,
            error_ttl,
            max_stale_age,
        }
    }

    pub async fn get(
        &self,
        http: &reqwest::Client,
        profile: &ApiProfile,
        api_key: &str,
    ) -> Result<Arc<ModelCatalog>, LlmError> {
        let (generation, mut rx) = {
            let mut state = self.state.lock().await;
            let now = Instant::now();

            if state
                .entries
                .get(&profile.id)
                .is_some_and(|entry| entry.profile != *profile)
            {
                state.entries.remove(&profile.id);
            }

            if let Some(entry) = state.entries.get(&profile.id) {
                let error_backoff_active = entry.last_error.as_ref().is_some_and(|(_, err_at)| {
                    now.saturating_duration_since(*err_at) < self.error_ttl
                });

                if let Some((catalog, fetched_at)) = &entry.catalog {
                    let age = now.saturating_duration_since(*fetched_at);
                    if age < self.fresh_ttl {
                        return Ok(Arc::clone(catalog));
                    }
                    if age < self.max_stale_age {
                        let stale_catalog = Arc::clone(catalog);
                        let has_matching_in_flight = state
                            .in_flight
                            .get(&profile.id)
                            .is_some_and(|flight| flight.profile == *profile);
                        if !error_backoff_active && !has_matching_in_flight {
                            let _ = self.spawn_fetch_locked(&mut state, http, profile, api_key);
                        }
                        return Ok(stale_catalog);
                    }
                }

                if error_backoff_active && let Some((error, _)) = &entry.last_error {
                    return Err(error.clone());
                }
            }

            if let Some(flight) = state
                .in_flight
                .get(&profile.id)
                .filter(|flight| flight.profile == *profile)
            {
                (flight.generation, flight.rx.clone())
            } else {
                self.spawn_fetch_locked(&mut state, http, profile, api_key)
            }
        };

        let waited = rx.wait_for(Option::is_some).await.map(|guard| {
            guard
                .as_ref()
                .expect("watch::Receiver::wait_for guarantees Some")
                .clone()
        });
        match waited {
            Ok(result) => result,
            Err(_) => {
                let mut state = self.state.lock().await;
                if state
                    .in_flight
                    .get(&profile.id)
                    .is_some_and(|flight| flight.generation == generation)
                {
                    state.in_flight.remove(&profile.id);
                }
                Err(LlmError {
                    code: "llm.request_failed",
                    detail: "OpenRouter model catalog refresh task terminated unexpectedly".into(),
                    retryable: true,
                    retry_after: None,
                })
            }
        }
    }

    fn spawn_fetch_locked(
        &self,
        state: &mut CacheState,
        http: &reqwest::Client,
        profile: &ApiProfile,
        api_key: &str,
    ) -> (u64, watch::Receiver<Option<FetchResult>>) {
        let generation = state.next_generation();
        let (tx, rx) = watch::channel(None);
        state.in_flight.insert(
            profile.id.clone(),
            InFlightFetch {
                generation,
                profile: profile.clone(),
                rx: rx.clone(),
            },
        );

        let shared_state = Arc::clone(&self.state);
        let http = http.clone();
        let profile = profile.clone();
        let api_key = api_key.to_owned();
        tokio::spawn(async move {
            let result = fetch_catalog(&http, &profile, &api_key)
                .await
                .map(|mut catalog| {
                    super::models_dev::supplement(&profile, &mut catalog);
                    Arc::new(catalog)
                });
            {
                let mut state = shared_state.lock().await;
                let is_current = state
                    .in_flight
                    .get(&profile.id)
                    .is_some_and(|flight| flight.generation == generation);
                if is_current {
                    state.in_flight.remove(&profile.id);
                    let now = Instant::now();
                    match &result {
                        Ok(catalog) => {
                            state.entries.insert(
                                profile.id.clone(),
                                CacheEntry {
                                    profile: profile.clone(),
                                    catalog: Some((Arc::clone(catalog), now)),
                                    last_error: None,
                                },
                            );
                        }
                        Err(error) => {
                            if let Some(entry) = state
                                .entries
                                .get_mut(&profile.id)
                                .filter(|entry| entry.profile == profile)
                            {
                                entry.last_error = Some((error.clone(), now));
                            } else {
                                state.entries.insert(
                                    profile.id.clone(),
                                    CacheEntry {
                                        profile: profile.clone(),
                                        catalog: None,
                                        last_error: Some((error.clone(), now)),
                                    },
                                );
                            }
                        }
                    }
                }
            }
            let _ = tx.send(Some(result));
        });

        (generation, rx)
    }
}

pub(super) async fn fetch_catalog(
    http: &reqwest::Client,
    profile: &ApiProfile,
    api_key: &str,
) -> Result<ModelCatalog, LlmError> {
    fetch_catalog_for_output(http, profile, api_key, "text").await
}

pub(crate) async fn fetch_transcription_catalog(
    http: &reqwest::Client,
    profile: &ApiProfile,
    api_key: &str,
) -> Result<ModelCatalog, LlmError> {
    fetch_catalog_for_output(http, profile, api_key, "transcription").await
}

async fn fetch_catalog_for_output(
    http: &reqwest::Client,
    profile: &ApiProfile,
    api_key: &str,
    output: &str,
) -> Result<ModelCatalog, LlmError> {
    let mut request = http.get(openai_compatible::models_url(profile)?);
    if output != "text" {
        request = request.query(&[("output_modalities", output)]);
    }
    let response = openai_compatible::apply_profile_request(request, profile, api_key)?
        .send()
        .await
        .map_err(http::network_error)?;
    let status = response.status();
    if !status.is_success() {
        return Err(http::response_status_error_for_provider(
            response,
            status,
            Some(&profile.provider),
        )
        .await);
    }
    let value = response.json().await.map_err(http::invalid_response)?;
    let catalog = parse_catalog_for_output(&value, output);
    if catalog.models.is_empty() {
        return Err(LlmError {
            code: "llm.invalid_response",
            detail: format!("OpenRouter did not return any models with {output} output"),
            retryable: false,
            retry_after: None,
        });
    }
    Ok(catalog)
}

#[cfg(test)]
pub(super) fn parse_catalog(value: &Value) -> ModelCatalog {
    parse_catalog_for_output(value, "text")
}

fn parse_catalog_for_output(value: &Value, output: &str) -> ModelCatalog {
    let mut details = BTreeMap::new();
    for entry in value
        .get("data")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if !entry
            .pointer("/architecture/output_modalities")
            .and_then(Value::as_array)
            .is_some_and(|modalities| modalities.iter().any(|modality| modality == output))
        {
            continue;
        }
        let Some(id) = entry
            .get("id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|id| !id.is_empty() && id.len() <= 200 && !id.ends_with(":batch"))
        else {
            continue;
        };
        let mut info = ModelDetails {
            reasoning: entry
                .get("reasoning")
                .filter(|value| !value.is_null())
                .map(|value| {
                    let mut options: ReasoningOptions =
                        serde_json::from_value(value.clone()).unwrap_or_default();
                    // Null accepts all gateway efforts; an absent field exposes no selector.
                    if value.get("supported_efforts").is_some_and(Value::is_null) {
                        options.supported_efforts = Some(
                            ["max", "xhigh", "high", "medium", "low", "minimal", "none"]
                                .map(str::to_owned)
                                .to_vec(),
                        );
                    }
                    options.supported = Some(true);
                    options.can_disable = options.mandatory.map(|mandatory| !mandatory);
                    if let Some(values) = &options.supported_efforts {
                        options
                            .controls
                            .push(super::model_catalog::ReasoningControl::Effort {
                                values: values.clone(),
                            });
                    }
                    if options.supports_max_tokens == Some(true) {
                        options.controls.push(
                            super::model_catalog::ReasoningControl::BudgetTokens {
                                min: Some(1),
                                max: None,
                            },
                        );
                    }
                    options
                }),
            ..ModelDetails::from_provider(entry)
        };
        if info.reasoning.is_some() {
            info.field_sources
                .insert("reasoning".into(), "provider_api".into());
            for field in [
                "can_disable",
                "supports_max_tokens",
                "supported_efforts",
                "controls",
            ] {
                info.field_sources
                    .insert(format!("reasoning.{field}"), "provider_api".into());
            }
        }
        details.insert(id.to_owned(), info);
    }
    let mut models = details.keys().cloned().collect::<Vec<_>>();
    models.sort_by_key(|model| model.to_ascii_lowercase());
    ModelCatalog {
        models,
        model_details: details,
    }
}

pub(super) fn apply_reasoning(body: &mut Value, details: Option<&ModelDetails>, enabled: bool) {
    let details = details.filter(|details| {
        !details.stale
            || details
                .field_sources
                .get("reasoning")
                .is_some_and(|s| s == "provider_api")
    });
    let mut reasoning = json!({"exclude": true});
    match details.and_then(|details| details.reasoning.as_ref()) {
        Some(options) if !enabled && options.mandatory == Some(false) => {
            reasoning["enabled"] = json!(false)
        }
        Some(options) if !enabled && options.mandatory == Some(true) => {
            if let Some(effort) = options
                .supported_efforts
                .as_ref()
                .filter(|_| {
                    details.is_none_or(|details| {
                        !details.stale
                            || details
                                .field_sources
                                .get("reasoning.supported_efforts")
                                .is_none_or(|source| source != "models_dev")
                    })
                })
                .and_then(|efforts| {
                    ["minimal", "low", "medium", "high", "xhigh", "max"]
                        .into_iter()
                        .find(|candidate| efforts.iter().any(|effort| effort == candidate))
                })
            {
                reasoning["effort"] = json!(effort);
            }
        }
        _ if enabled => reasoning["enabled"] = json!(true),
        _ => {}
    }
    if details
        .and_then(|details| details.reasoning.as_ref())
        .is_some_and(|options| options.supported == Some(false))
    {
        return;
    }
    body["reasoning"] = reasoning;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn openrouter_transcription_catalog_requests_and_filters_stt_models() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut request = Vec::new();
            loop {
                let mut buffer = [0; 4096];
                let length = stream.read(&mut buffer).await.unwrap();
                assert!(length > 0);
                request.extend_from_slice(&buffer[..length]);
                if request.windows(4).any(|value| value == b"\r\n\r\n") {
                    break;
                }
            }
            let body = json!({"data": [
                {"id": "new-provider/new-asr", "architecture": {"input_modalities": ["audio"], "output_modalities": ["transcription"]}},
                {"id": "openai/whisper-1", "architecture": {"input_modalities": ["audio"], "output_modalities": ["transcription"]}},
                {"id": "audio-chat", "architecture": {"input_modalities": ["audio"], "output_modalities": ["text"]}},
                {"id": "audio-output", "architecture": {"output_modalities": ["audio"]}},
                {"id": "unknown"},
                {"id": "new-provider/new-asr", "architecture": {"output_modalities": ["transcription"]}}
            ]}).to_string();
            stream.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes()).await.unwrap();
            String::from_utf8(request).unwrap()
        });
        let profile = ApiProfile {
            provider: crate::providers::OPENAI_COMPATIBLE_PROVIDER.into(),
            base_url: Some(format!("http://{address}/api/v1")),
            headers: vec![crate::config::HttpHeaderConfig {
                name: "X-Test".into(),
                value: "catalog".into(),
            }],
            ..ApiProfile::default()
        };
        let catalog = fetch_transcription_catalog(&crate::http_client(), &profile, "test-key")
            .await
            .unwrap();
        assert_eq!(catalog.models, ["new-provider/new-asr", "openai/whisper-1"]);
        assert_eq!(catalog.model_details.len(), 2);
        assert_eq!(
            catalog.model_details["openai/whisper-1"].input_modalities,
            ["audio"]
        );
        let request = server.await.unwrap();
        assert!(request.starts_with("GET /api/v1/models?output_modalities=transcription HTTP/1.1"));
        assert!(
            request
                .to_ascii_lowercase()
                .contains("authorization: bearer test-key")
        );
        assert!(request.contains("x-test: catalog"));
    }

    #[test]
    fn openrouter_transcription_models_do_not_enter_the_text_catalog() {
        let catalog = parse_catalog(&json!({"data": [
            {"id": "stt", "architecture": {"output_modalities": ["transcription"]}},
            {"id": "text", "architecture": {"output_modalities": ["text"]}}
        ]}));
        assert_eq!(catalog.models, ["text"]);
    }

    #[test]
    fn provider_limits_and_output_modalities_are_preserved() {
        let catalog = parse_catalog(&json!({"data": [{
            "id": "text", "context_length": 32000,
            "top_provider": {"max_completion_tokens": 2048},
            "architecture": {"input_modalities": ["text"], "output_modalities": ["text"]}
        }]}));
        let details = serde_json::to_value(&catalog.model_details["text"]).unwrap();
        assert_eq!(details["max_output_tokens"], 2048);
        assert_eq!(details["output_modalities"], json!(["text"]));
    }

    #[test]
    fn null_effort_options_accept_gateway_levels_but_missing_options_do_not() {
        let catalog = parse_catalog(&json!({"data": [
            {"id": "all", "architecture": {"output_modalities": ["text"]}, "reasoning": {"mandatory": true, "supported_efforts": null}},
            {"id": "missing", "architecture": {"output_modalities": ["text"]}, "reasoning": {"mandatory": true}}
        ]}));
        let mut body = json!({});
        apply_reasoning(&mut body, catalog.model_details.get("all"), false);
        assert_eq!(body["reasoning"]["effort"], "minimal");
        apply_reasoning(&mut body, catalog.model_details.get("missing"), false);
        assert!(body["reasoning"].get("effort").is_none());
    }

    #[test]
    fn metadata_filters_modalities_without_losing_reasoning_options() {
        let catalog = parse_catalog(&json!({"data": [
            {"id": "text", "architecture": {"input_modalities": ["text"], "output_modalities": ["text"]}},
            {"id": "vision", "architecture": {"input_modalities": ["text", "image"], "output_modalities": ["text"]}, "reasoning": {"mandatory": true, "supported_efforts": ["high", "low", "minimal"], "future_field": true}},
            {"id": "image-output", "architecture": {"output_modalities": ["image"]}},
            {"id": "text:batch", "architecture": {"output_modalities": ["text"]}}
        ]}));
        assert_eq!(catalog.models, ["text", "vision"]);
        assert_eq!(
            catalog.model_details["vision"].input_modalities,
            ["text", "image"]
        );
        let mut body = json!({"max_tokens": 256});
        apply_reasoning(&mut body, catalog.model_details.get("vision"), false);
        assert_eq!(
            body["reasoning"],
            json!({"exclude": true, "effort": "minimal"})
        );
        assert_eq!(body["max_tokens"], 256);
    }

    #[test]
    fn only_explicitly_optional_reasoning_is_disabled() {
        let optional = ModelDetails {
            reasoning: Some(ReasoningOptions {
                mandatory: Some(false),
                ..Default::default()
            }),
            ..Default::default()
        };
        let mut body = json!({});
        apply_reasoning(&mut body, Some(&optional), false);
        assert_eq!(
            body["reasoning"],
            json!({"exclude": true, "enabled": false})
        );
        apply_reasoning(&mut body, None, false);
        assert_eq!(body["reasoning"], json!({"exclude": true}));
        apply_reasoning(&mut body, Some(&optional), true);
        assert_eq!(body["reasoning"], json!({"exclude": true, "enabled": true}));
    }

    fn test_profile(id: &str, base_url: String) -> ApiProfile {
        ApiProfile {
            id: id.into(),
            provider: crate::providers::OPENAI_COMPATIBLE_PROVIDER.into(),
            base_url: Some(base_url),
            ..ApiProfile::default()
        }
    }

    fn catalog_response(model_id: &str) -> Value {
        json!({
            "data": [{
                "id": model_id,
                "architecture": {
                    "input_modalities": ["text"],
                    "output_modalities": ["text"]
                }
            }]
        })
    }

    fn test_http_client() -> reqwest::Client {
        crate::http_client_builder().build().unwrap()
    }

    async fn advance_clock(duration: Duration) {
        // Keep TCP exchanges on real time so reqwest's per-request timeout cannot fire
        // via Tokio's paused-clock auto-advance while waiting on loopback I/O.
        tokio::time::pause();
        tokio::time::advance(duration).await;
        tokio::time::resume();
    }

    async fn wait_for_in_flight_clear(cache: &CatalogCache, profile_id: &str) {
        for _ in 0..1000 {
            if !cache.state.lock().await.in_flight.contains_key(profile_id) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        panic!("timed out waiting for in-flight catalog refresh to finish");
    }

    #[tokio::test]
    async fn concurrent_cold_start_coalesces_into_single_models_request() {
        use axum::{Json, Router, routing::get};
        use std::sync::atomic::{AtomicUsize, Ordering};
        use tokio::sync::Notify;

        let requests = Arc::new(AtomicUsize::new(0));
        let request_started = Arc::new(Notify::new());
        let release_response = Arc::new(Notify::new());

        let app = {
            let requests = Arc::clone(&requests);
            let request_started = Arc::clone(&request_started);
            let release_response = Arc::clone(&release_response);
            Router::new().route(
                "/api/v1/models",
                get(move || {
                    let requests = Arc::clone(&requests);
                    let request_started = Arc::clone(&request_started);
                    let release_response = Arc::clone(&release_response);
                    async move {
                        requests.fetch_add(1, Ordering::SeqCst);
                        request_started.notify_one();
                        release_response.notified().await;
                        Json(catalog_response("openrouter/cold-model"))
                    }
                }),
            )
        };
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let cache = CatalogCache::default();
        let http = test_http_client();
        let profile = test_profile("openrouter-cold", format!("http://{address}/api/v1"));

        const CALLERS: usize = 8;
        let mut handles = Vec::with_capacity(CALLERS);
        for _ in 0..CALLERS {
            let cache = cache.clone();
            let http = http.clone();
            let profile = profile.clone();
            handles.push(tokio::spawn(async move {
                cache.get(&http, &profile, "test-key").await
            }));
        }

        request_started.notified().await;
        tokio::time::sleep(Duration::from_millis(25)).await;
        assert_eq!(requests.load(Ordering::SeqCst), 1);

        release_response.notify_waiters();
        let mut catalogs = Vec::with_capacity(CALLERS);
        for handle in handles {
            catalogs.push(handle.await.unwrap().unwrap());
        }

        server.abort();
        assert_eq!(requests.load(Ordering::SeqCst), 1);
        for catalog in &catalogs {
            assert_eq!(catalog.models, ["openrouter/cold-model"]);
            assert!(Arc::ptr_eq(&catalogs[0], catalog));
        }
    }

    #[tokio::test]
    async fn stale_while_revalidate_returns_immediately_and_refreshes_once_in_background() {
        use axum::{Json, Router, routing::get};
        use std::sync::atomic::{AtomicUsize, Ordering};
        use tokio::sync::Notify;

        let requests = Arc::new(AtomicUsize::new(0));
        let refresh_started = Arc::new(Notify::new());
        let release_refresh = Arc::new(Notify::new());

        let app = {
            let requests = Arc::clone(&requests);
            let refresh_started = Arc::clone(&refresh_started);
            let release_refresh = Arc::clone(&release_refresh);
            Router::new().route(
                "/api/v1/models",
                get(move || {
                    let requests = Arc::clone(&requests);
                    let refresh_started = Arc::clone(&refresh_started);
                    let release_refresh = Arc::clone(&release_refresh);
                    async move {
                        let count = requests.fetch_add(1, Ordering::SeqCst) + 1;
                        if count == 1 {
                            Json(catalog_response("openrouter/model-v1"))
                        } else {
                            refresh_started.notify_one();
                            release_refresh.notified().await;
                            Json(catalog_response("openrouter/model-v2"))
                        }
                    }
                }),
            )
        };
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let cache = CatalogCache::default();
        let http = test_http_client();
        let profile = test_profile("openrouter-swr", format!("http://{address}/api/v1"));

        let initial = cache.get(&http, &profile, "test-key").await.unwrap();
        assert_eq!(initial.models, ["openrouter/model-v1"]);
        assert_eq!(requests.load(Ordering::SeqCst), 1);

        // Advance past the 300-second fresh TTL while staying within the bounded stale window.
        advance_clock(Duration::from_secs(301)).await;

        let mut stale_results = Vec::new();
        for _ in 0..4 {
            let result = cache.get(&http, &profile, "test-key").await.unwrap();
            stale_results.push(result);
        }
        for stale in &stale_results {
            assert_eq!(stale.models, ["openrouter/model-v1"]);
            assert!(Arc::ptr_eq(&initial, stale));
        }

        // Wait until the single background refresh reaches the server.
        refresh_started.notified().await;
        assert_eq!(requests.load(Ordering::SeqCst), 2);

        release_refresh.notify_waiters();
        wait_for_in_flight_clear(&cache, &profile.id).await;

        let refreshed = cache.get(&http, &profile, "test-key").await.unwrap();
        server.abort();
        assert_eq!(refreshed.models, ["openrouter/model-v2"]);
        assert_eq!(requests.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn background_refresh_failure_keeps_stale_catalog_with_error_backoff_until_hard_limit() {
        use axum::{Json, Router, http::StatusCode, response::IntoResponse, routing::get};
        use std::sync::atomic::{AtomicUsize, Ordering};

        let requests = Arc::new(AtomicUsize::new(0));
        let app = {
            let requests = Arc::clone(&requests);
            Router::new().route(
                "/api/v1/models",
                get(move || {
                    let requests = Arc::clone(&requests);
                    async move {
                        let count = requests.fetch_add(1, Ordering::SeqCst) + 1;
                        match count {
                            1 => (StatusCode::OK, Json(catalog_response("openrouter/v1")))
                                .into_response(),
                            2 => (StatusCode::INTERNAL_SERVER_ERROR, "upstream error")
                                .into_response(),
                            3 => (StatusCode::OK, Json(catalog_response("openrouter/v2")))
                                .into_response(),
                            _ => (StatusCode::OK, Json(catalog_response("openrouter/v3")))
                                .into_response(),
                        }
                    }
                }),
            )
        };
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let cache = CatalogCache::default();
        let http = test_http_client();
        let profile = test_profile("openrouter-backoff", format!("http://{address}/api/v1"));

        let v1 = cache.get(&http, &profile, "test-key").await.unwrap();
        assert_eq!(v1.models, ["openrouter/v1"]);
        assert_eq!(requests.load(Ordering::SeqCst), 1);

        // Enter stale window; background refresh #2 fails with HTTP 500.
        advance_clock(Duration::from_secs(301)).await;
        let stale = cache.get(&http, &profile, "test-key").await.unwrap();
        assert_eq!(stale.models, ["openrouter/v1"]);
        wait_for_in_flight_clear(&cache, &profile.id).await;
        assert_eq!(requests.load(Ordering::SeqCst), 2);

        // During the 60-second error backoff, stale Ok catalog is still served with no new fetch.
        advance_clock(Duration::from_secs(30)).await;
        let still_stale = cache.get(&http, &profile, "test-key").await.unwrap();
        assert_eq!(still_stale.models, ["openrouter/v1"]);
        assert_eq!(requests.load(Ordering::SeqCst), 2);

        // Once error backoff expires (30 + 31 = 61s), a new background refresh succeeds with v2.
        advance_clock(Duration::from_secs(31)).await;
        let triggering_retry = cache.get(&http, &profile, "test-key").await.unwrap();
        assert_eq!(triggering_retry.models, ["openrouter/v1"]);
        wait_for_in_flight_clear(&cache, &profile.id).await;
        assert_eq!(requests.load(Ordering::SeqCst), 3);

        let v2 = cache.get(&http, &profile, "test-key").await.unwrap();
        assert_eq!(v2.models, ["openrouter/v2"]);

        // Once the hard stale limit expires, callers coalesce onto a foreground fetch for v3.
        advance_clock(MAX_STALE_AGE + Duration::from_secs(1)).await;
        let v3 = cache.get(&http, &profile, "test-key").await.unwrap();
        server.abort();
        assert_eq!(v3.models, ["openrouter/v3"]);
        assert_eq!(requests.load(Ordering::SeqCst), 4);
    }

    #[tokio::test]
    async fn dropping_one_waiting_caller_allows_remaining_callers_to_complete() {
        use axum::{Json, Router, routing::get};
        use std::sync::atomic::{AtomicUsize, Ordering};
        use tokio::sync::Notify;

        let requests = Arc::new(AtomicUsize::new(0));
        let request_started = Arc::new(Notify::new());
        let release_response = Arc::new(Notify::new());

        let app = {
            let requests = Arc::clone(&requests);
            let request_started = Arc::clone(&request_started);
            let release_response = Arc::clone(&release_response);
            Router::new().route(
                "/api/v1/models",
                get(move || {
                    let requests = Arc::clone(&requests);
                    let request_started = Arc::clone(&request_started);
                    let release_response = Arc::clone(&release_response);
                    async move {
                        requests.fetch_add(1, Ordering::SeqCst);
                        request_started.notify_one();
                        release_response.notified().await;
                        Json(catalog_response("openrouter/cancel-safe"))
                    }
                }),
            )
        };
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let cache = CatalogCache::default();
        let http = test_http_client();
        let profile = test_profile("openrouter-cancel", format!("http://{address}/api/v1"));

        // Caller 1 initiates the cold fetch but times out (simulating VisionService timeout).
        let caller1 = {
            let cache = cache.clone();
            let http = http.clone();
            let profile = profile.clone();
            tokio::spawn(async move {
                tokio::time::timeout(
                    Duration::from_millis(40),
                    cache.get(&http, &profile, "test-key"),
                )
                .await
            })
        };

        request_started.notified().await;

        let caller2 = {
            let cache = cache.clone();
            let http = http.clone();
            let profile = profile.clone();
            tokio::spawn(async move { cache.get(&http, &profile, "test-key").await })
        };
        let caller3 = {
            let cache = cache.clone();
            let http = http.clone();
            let profile = profile.clone();
            tokio::spawn(async move { cache.get(&http, &profile, "test-key").await })
        };

        // Ensure caller 1 has timed out and been dropped before releasing the server response.
        assert!(caller1.await.unwrap().is_err());

        release_response.notify_waiters();
        let result2 = caller2.await.unwrap().unwrap();
        let result3 = caller3.await.unwrap().unwrap();
        let cached = cache.get(&http, &profile, "test-key").await.unwrap();

        server.abort();
        assert_eq!(requests.load(Ordering::SeqCst), 1);
        assert_eq!(result2.models, ["openrouter/cancel-safe"]);
        assert!(Arc::ptr_eq(&result2, &result3));
        assert!(Arc::ptr_eq(&result2, &cached));
    }

    #[tokio::test]
    async fn profile_change_invalidates_cache_and_ignores_superseded_in_flight_fetch() {
        use axum::{Json, Router, routing::get};
        use std::sync::atomic::{AtomicUsize, Ordering};
        use tokio::sync::Notify;

        let v1_requests = Arc::new(AtomicUsize::new(0));
        let v2_requests = Arc::new(AtomicUsize::new(0));
        let v1_started = Arc::new(Notify::new());
        let release_v1 = Arc::new(Notify::new());

        let app = {
            let v1_requests = Arc::clone(&v1_requests);
            let v2_requests = Arc::clone(&v2_requests);
            let v1_started = Arc::clone(&v1_started);
            let release_v1 = Arc::clone(&release_v1);
            Router::new()
                .route(
                    "/v1/models",
                    get(move || {
                        let v1_requests = Arc::clone(&v1_requests);
                        let v1_started = Arc::clone(&v1_started);
                        let release_v1 = Arc::clone(&release_v1);
                        async move {
                            let count = v1_requests.fetch_add(1, Ordering::SeqCst) + 1;
                            if count == 2 {
                                v1_started.notify_one();
                                release_v1.notified().await;
                            }
                            Json(catalog_response("openrouter/profile-v1"))
                        }
                    }),
                )
                .route(
                    "/v2/models",
                    get(move || {
                        let v2_requests = Arc::clone(&v2_requests);
                        async move {
                            v2_requests.fetch_add(1, Ordering::SeqCst);
                            Json(catalog_response("openrouter/profile-v2"))
                        }
                    }),
                )
        };
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let cache = CatalogCache::with_ttls(
            Duration::from_millis(20),
            Duration::from_secs(60),
            Duration::from_secs(60),
        );
        let http = test_http_client();
        let profile_v1 = test_profile("shared-profile", format!("http://{address}/v1"));
        let profile_v2 = test_profile("shared-profile", format!("http://{address}/v2"));

        // Populate fresh cache for profile_v1, then switch to profile_v2 while v1 is still fresh.
        let first = cache.get(&http, &profile_v1, "test-key").await.unwrap();
        assert_eq!(first.models, ["openrouter/profile-v1"]);

        let switched = cache.get(&http, &profile_v2, "test-key").await.unwrap();
        assert_eq!(switched.models, ["openrouter/profile-v2"]);
        assert_eq!(v1_requests.load(Ordering::SeqCst), 1);
        assert_eq!(v2_requests.load(Ordering::SeqCst), 1);

        // Now start a gated in-flight fetch for profile_v1, supersede it with profile_v2,
        // and verify releasing profile_v1 does not overwrite profile_v2's cached entry.
        let v1_task = {
            let cache = cache.clone();
            let http = http.clone();
            let profile_v1 = profile_v1.clone();
            tokio::spawn(async move { cache.get(&http, &profile_v1, "test-key").await })
        };
        v1_started.notified().await;

        let v2_after_supersede = cache.get(&http, &profile_v2, "test-key").await.unwrap();
        assert_eq!(v2_after_supersede.models, ["openrouter/profile-v2"]);

        release_v1.notify_waiters();
        let _ = v1_task.await.unwrap();

        let still_v2 = cache.get(&http, &profile_v2, "test-key").await.unwrap();
        server.abort();
        assert_eq!(still_v2.models, ["openrouter/profile-v2"]);
        assert_eq!(v2_requests.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn benchmark_singleflight_and_swr_outperform_baseline_requests_and_wait_latency() {
        use axum::{Json, Router, routing::get};
        use std::sync::atomic::{AtomicUsize, Ordering};

        // Pre-fix baseline cache: drops Mutex on miss/expiry with no coalescing or SWR.
        type BaselineEntry = (ApiProfile, Instant, FetchResult);
        #[derive(Clone, Default)]
        struct BaselineCache(Arc<Mutex<BTreeMap<String, BaselineEntry>>>);

        impl BaselineCache {
            async fn get(
                &self,
                http: &reqwest::Client,
                profile: &ApiProfile,
                api_key: &str,
                fresh_ttl: Duration,
            ) -> FetchResult {
                {
                    let cache = self.0.lock().await;
                    if let Some((saved_profile, updated, result)) = cache.get(&profile.id)
                        && saved_profile == profile
                        && updated.elapsed() < fresh_ttl
                    {
                        return result.clone();
                    }
                }
                let result = fetch_catalog(http, profile, api_key)
                    .await
                    .map(|mut catalog| {
                        crate::llm::models_dev::supplement(profile, &mut catalog);
                        Arc::new(catalog)
                    });
                self.0.lock().await.insert(
                    profile.id.clone(),
                    (profile.clone(), Instant::now(), result.clone()),
                );
                result
            }
        }

        const SERVER_DELAY: Duration = Duration::from_millis(120);
        const COLD_CALLERS: usize = 6;
        const WARM_CALLERS: usize = 4;
        const SHORT_FRESH_TTL: Duration = Duration::from_millis(30);

        let requests = Arc::new(AtomicUsize::new(0));
        let app = {
            let requests = Arc::clone(&requests);
            Router::new().route(
                "/api/v1/models",
                get(move || {
                    let requests = Arc::clone(&requests);
                    async move {
                        requests.fetch_add(1, Ordering::SeqCst);
                        tokio::time::sleep(SERVER_DELAY).await;
                        Json(catalog_response("openrouter/bench-model"))
                    }
                }),
            )
        };
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let http = test_http_client();
        let profile = test_profile("openrouter-bench", format!("http://{address}/api/v1"));

        // 1. Cold-start concurrent fan-out: baseline vs post-fix.
        let baseline = BaselineCache::default();
        let mut handles = Vec::with_capacity(COLD_CALLERS);
        for _ in 0..COLD_CALLERS {
            let baseline = baseline.clone();
            let http = http.clone();
            let profile = profile.clone();
            handles.push(tokio::spawn(async move {
                baseline
                    .get(&http, &profile, "test-key", SHORT_FRESH_TTL)
                    .await
            }));
        }
        for handle in handles {
            handle.await.unwrap().unwrap();
        }
        let baseline_cold_requests = requests.swap(0, Ordering::SeqCst);

        let cache = CatalogCache::with_ttls(
            SHORT_FRESH_TTL,
            Duration::from_secs(60),
            Duration::from_secs(60),
        );
        let mut handles = Vec::with_capacity(COLD_CALLERS);
        for _ in 0..COLD_CALLERS {
            let cache = cache.clone();
            let http = http.clone();
            let profile = profile.clone();
            handles.push(tokio::spawn(async move {
                cache.get(&http, &profile, "test-key").await
            }));
        }
        for handle in handles {
            handle.await.unwrap().unwrap();
        }
        let post_fix_cold_requests = requests.swap(0, Ordering::SeqCst);

        assert_eq!(baseline_cold_requests, COLD_CALLERS);
        assert_eq!(post_fix_cold_requests, 1);

        // 2. Warm-expiry wait latency and request count: baseline vs post-fix.
        tokio::time::sleep(SHORT_FRESH_TTL + Duration::from_millis(15)).await;

        let baseline_started = std::time::Instant::now();
        let mut handles = Vec::with_capacity(WARM_CALLERS);
        for _ in 0..WARM_CALLERS {
            let baseline = baseline.clone();
            let http = http.clone();
            let profile = profile.clone();
            handles.push(tokio::spawn(async move {
                baseline
                    .get(&http, &profile, "test-key", SHORT_FRESH_TTL)
                    .await
            }));
        }
        for handle in handles {
            handle.await.unwrap().unwrap();
        }
        let baseline_warm_latency = baseline_started.elapsed();
        let baseline_warm_requests = requests.swap(0, Ordering::SeqCst);

        let post_fix_started = std::time::Instant::now();
        let mut handles = Vec::with_capacity(WARM_CALLERS);
        for _ in 0..WARM_CALLERS {
            let cache = cache.clone();
            let http = http.clone();
            let profile = profile.clone();
            handles.push(tokio::spawn(async move {
                cache.get(&http, &profile, "test-key").await
            }));
        }
        for handle in handles {
            handle.await.unwrap().unwrap();
        }
        let post_fix_warm_latency = post_fix_started.elapsed();
        wait_for_in_flight_clear(&cache, &profile.id).await;
        let post_fix_warm_requests = requests.swap(0, Ordering::SeqCst);

        server.abort();
        assert_eq!(baseline_warm_requests, WARM_CALLERS);
        assert_eq!(post_fix_warm_requests, 1);
        assert!(
            baseline_warm_latency >= SERVER_DELAY,
            "expected baseline warm expiry to block on server ({baseline_warm_latency:?})"
        );
        assert!(
            post_fix_warm_latency < SERVER_DELAY / 2,
            "expected post-fix warm expiry to return immediately via SWR ({post_fix_warm_latency:?} vs {baseline_warm_latency:?})"
        );
    }
}
