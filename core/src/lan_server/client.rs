use std::collections::BTreeMap;
use std::time::Duration;

use base64::Engine as _;
use futures_util::StreamExt;
use serde::Deserialize;

use crate::asr::{Transcription, encode_wav};
use crate::config::{ApiProfile, GlossaryCategory};
use crate::glossary::ResolvedGlossaryRule;
use crate::llm::model_catalog::{ModelCatalog, ModelDetails, ReasoningControl, ReasoningOptions};
use crate::llm::{LlmError, LlmProgress, LlmRequest};
use crate::providers::{CAPABILITY_IMAGE_UNDERSTANDING, VRCS_LAN_PLAMO_MODEL_ID};
use crate::translation::{
    RoomSpeakerRef, RoomTranslationContext, TranslationContextEntry, TranslationError,
};

use super::tls::pinned_http_client;
use super::{
    LanAsrResponse, LanCatalogResponse, LanChatRequest, LanGlossaryRule, LanPlamoRequest,
    LanRoomContext, LanRoomSpeaker, LanTranslationContextEntry,
};

fn profile_origin(profile: &ApiProfile) -> Result<String, String> {
    let raw = profile
        .base_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "LAN server Base URL is required".to_string())?;
    let url = reqwest::Url::parse(raw).map_err(|_| "LAN server Base URL is invalid".to_string())?;
    if url.scheme() != "https" {
        return Err("LAN server Base URL must use HTTPS".into());
    }
    Ok(raw.trim_end_matches('/').to_owned())
}

fn client_for(
    profile: &ApiProfile,
    timeout_override: Option<Duration>,
) -> Result<reqwest::Client, String> {
    let fp = profile
        .tls_cert_sha256
        .as_deref()
        .ok_or_else(|| "LAN server TLS certificate fingerprint is required".to_string())?;
    let timeout = timeout_override
        .unwrap_or_else(|| Duration::from_millis(profile.timeout_ms.clamp(1_000, 120_000)));
    pinned_http_client(fp, timeout)
}

fn format_reqwest_error(err: &reqwest::Error) -> String {
    let mut parts = vec![err.to_string()];
    let mut current = std::error::Error::source(err);
    while let Some(source) = current {
        let text = source.to_string();
        if !text.is_empty() && parts.last().is_none_or(|prev| prev != &text) {
            parts.push(text);
        }
        current = source.source();
    }
    parts.join(": ")
}

pub(crate) async fn fetch_catalog(
    profile: &ApiProfile,
    api_key: &str,
) -> Result<LanCatalogResponse, LlmError> {
    let origin =
        profile_origin(profile).map_err(|detail| llm_err("llm.request_failed", detail, false))?;
    let client = client_for(profile, Some(Duration::from_secs(10)))
        .map_err(|detail| llm_err("llm.request_failed", detail, false))?;
    let response = client
        .get(format!("{origin}/v1/lan/catalog"))
        .bearer_auth(api_key)
        .send()
        .await
        .map_err(|e| llm_err("llm.network_error", format_reqwest_error(&e), true))?;
    if !response.status().is_success() {
        return Err(parse_http_llm_error(response).await);
    }
    response
        .json::<LanCatalogResponse>()
        .await
        .map_err(|e| llm_err("llm.invalid_response", e.to_string(), false))
}

pub(crate) async fn fetch_model_catalog(
    profile: &ApiProfile,
    api_key: &str,
) -> Result<ModelCatalog, LlmError> {
    let catalog = fetch_catalog(profile, api_key).await?;
    let mut models = Vec::new();
    let mut model_details = BTreeMap::new();

    if catalog.plamo.available {
        models.push(VRCS_LAN_PLAMO_MODEL_ID.to_owned());
        model_details.insert(
            VRCS_LAN_PLAMO_MODEL_ID.to_owned(),
            ModelDetails {
                input_modalities: vec!["text".into()],
                output_modalities: vec!["text".into()],
                context_tokens: Some(4096),
                max_output_tokens: Some(1024),
                reasoning: Some(ReasoningOptions {
                    supported: Some(false),
                    mandatory: Some(false),
                    can_disable: Some(true),
                    ..Default::default()
                }),
                field_sources: BTreeMap::from([("input_modalities".into(), "provider_api".into())]),
                ..Default::default()
            },
        );
    }
    for item in catalog.llama_models {
        let mut modalities = vec!["text".to_owned()];
        if item.has_vision
            || item
                .capabilities
                .iter()
                .any(|c| c == CAPABILITY_IMAGE_UNDERSTANDING)
        {
            modalities.push("image".to_owned());
        }
        let details = ModelDetails {
            input_modalities: modalities,
            output_modalities: vec!["text".into()],
            context_tokens: Some(item.ctx_size),
            reasoning: Some(ReasoningOptions {
                supported: Some(true),
                mandatory: Some(false),
                can_disable: Some(true),
                controls: vec![ReasoningControl::Toggle],
                ..Default::default()
            }),
            field_sources: BTreeMap::from([("input_modalities".into(), "provider_api".into())]),
            ..Default::default()
        };
        model_details.insert(item.id.clone(), details);
        models.push(item.id);
    }
    Ok(ModelCatalog {
        models,
        model_details,
    })
}

pub(crate) async fn transcribe(
    profile: &ApiProfile,
    api_key: &str,
    language: &str,
    samples: &[f32],
) -> Result<Transcription, String> {
    let origin = profile_origin(profile)?;
    let client = client_for(
        profile,
        Some(Duration::from_millis(profile.timeout_ms.max(30_000))),
    )?;
    let wav = encode_wav(samples);
    let response = client
        .post(format!("{origin}/v1/lan/asr/transcriptions"))
        .query(&[("language", language)])
        .bearer_auth(api_key)
        .header(reqwest::header::CONTENT_TYPE, "audio/wav")
        .body(wav)
        .send()
        .await
        .map_err(|e| format!("LAN ASR request failed: {}", format_reqwest_error(&e)))?;
    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        return Err(format!("LAN ASR returned HTTP {}: {body}", status.as_u16()));
    }
    let parsed = response
        .json::<LanAsrResponse>()
        .await
        .map_err(|e| format!("Invalid LAN ASR response: {e}"))?;
    Ok(Transcription {
        text: parsed.text,
        language: parsed.language,
    })
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn translate_plamo(
    profile: &ApiProfile,
    api_key: &str,
    text: &str,
    source_language: Option<&str>,
    target_language: &str,
    context: &[TranslationContextEntry],
    glossary: &[ResolvedGlossaryRule],
    max_chars: usize,
    room_context: Option<&RoomTranslationContext>,
    on_progress: Option<&LlmProgress>,
) -> Result<String, TranslationError> {
    let origin = profile_origin(profile)
        .map_err(|detail| trans_err("translation.invalid_configuration", detail, false))?;
    let client = client_for(profile, None)
        .map_err(|detail| trans_err("translation.invalid_configuration", detail, false))?;
    let payload = LanPlamoRequest {
        text: text.to_owned(),
        source_language: source_language.map(str::to_owned),
        target_language: target_language.to_owned(),
        context: context
            .iter()
            .map(LanTranslationContextEntry::from)
            .collect(),
        glossary: glossary.iter().map(LanGlossaryRule::from).collect(),
        max_chars,
        room_context: room_context.map(LanRoomContext::from),
        stream: on_progress.is_some(),
    };
    let response = client
        .post(format!("{origin}/v1/lan/plamo/translate"))
        .bearer_auth(api_key)
        .json(&payload)
        .send()
        .await
        .map_err(|e| {
            trans_err(
                "translation.provider_unavailable",
                format_reqwest_error(&e),
                true,
            )
        })?;
    if !response.status().is_success() {
        let err = parse_http_llm_error(response).await;
        return Err(trans_err(err.code, err.detail, err.retryable));
    }
    if payload.stream {
        read_sse_result(response, on_progress)
            .await
            .map_err(|err| trans_err(err.code, err.detail, err.retryable))
    } else {
        let body = response
            .json::<SseEvent>()
            .await
            .map_err(|e| trans_err("translation.invalid_response", e.to_string(), false))?;
        if let Some(err) = body.error {
            return Err(trans_err(leak_code(&err.code), err.detail, err.retryable));
        }
        Ok(body.text.unwrap_or_default())
    }
}

pub(crate) async fn chat_completion(
    profile: &ApiProfile,
    api_key: &str,
    capability: &str,
    request: LlmRequest<'_>,
    image: Option<&[u8]>,
    on_progress: Option<&LlmProgress>,
) -> Result<String, LlmError> {
    let origin =
        profile_origin(profile).map_err(|detail| llm_err("llm.request_failed", detail, false))?;
    let client =
        client_for(profile, None).map_err(|detail| llm_err("llm.request_failed", detail, false))?;
    let payload = LanChatRequest {
        capability: capability.to_owned(),
        model: request.model.to_owned(),
        instructions: request.instructions.to_owned(),
        input: request.input.to_owned(),
        image_png_base64: image.map(|bytes| crate::base64_standard().encode(bytes)),
        max_output_tokens: request.max_output_tokens,
        thinking_enabled: request.thinking_enabled,
        reasoning_control: request.reasoning_control,
        stream: on_progress.is_some(),
    };
    let response = client
        .post(format!("{origin}/v1/lan/llm/chat/completions"))
        .bearer_auth(api_key)
        .json(&payload)
        .send()
        .await
        .map_err(|e| llm_err("llm.network_error", format_reqwest_error(&e), true))?;
    if !response.status().is_success() {
        return Err(parse_http_llm_error(response).await);
    }
    if payload.stream {
        read_sse_result(response, on_progress).await
    } else {
        let body = response
            .json::<SseEvent>()
            .await
            .map_err(|e| llm_err("llm.invalid_response", e.to_string(), false))?;
        if let Some(err) = body.error {
            return Err(llm_err(leak_code(&err.code), err.detail, err.retryable));
        }
        Ok(body.text.unwrap_or_default())
    }
}

#[derive(Deserialize)]
struct SseError {
    code: String,
    detail: String,
    #[serde(default)]
    retryable: bool,
}

#[derive(Deserialize)]
struct SseEvent {
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    done: bool,
    #[serde(default)]
    error: Option<SseError>,
}

async fn read_sse_result(
    response: reqwest::Response,
    on_progress: Option<&LlmProgress>,
) -> Result<String, LlmError> {
    let mut stream = response.bytes_stream();
    let mut buf = Vec::new();
    let mut latest = String::new();
    let mut completed = false;
    while let Some(chunk) = stream.next().await {
        let chunk =
            chunk.map_err(|e| llm_err("llm.network_error", format_reqwest_error(&e), true))?;
        buf.extend_from_slice(&chunk);
        while let Some(pos) = buf.iter().position(|b| *b == b'\n') {
            let line = buf.drain(..=pos).collect::<Vec<_>>();
            let line = std::str::from_utf8(&line)
                .map_err(|_| llm_err("llm.invalid_response", "Invalid UTF-8 in SSE stream", false))?
                .trim();
            let Some(data) = line.strip_prefix("data:") else {
                continue;
            };
            let data = data.trim();
            if data.is_empty() {
                continue;
            }
            let event: SseEvent = serde_json::from_str(data).map_err(|e| {
                llm_err(
                    "llm.invalid_response",
                    format!("Invalid SSE event: {e}"),
                    false,
                )
            })?;
            if let Some(err) = event.error {
                return Err(llm_err(leak_code(&err.code), err.detail, err.retryable));
            }
            if let Some(text) = event.text {
                if !event.done
                    && let Some(cb) = on_progress
                {
                    cb(&text);
                }
                latest = text;
            }
            if event.done {
                completed = true;
            }
        }
    }
    if !completed {
        return Err(llm_err(
            "llm.network_error",
            "LAN server stream ended unexpectedly",
            true,
        ));
    }
    Ok(latest)
}

async fn parse_http_llm_error(response: reqwest::Response) -> LlmError {
    let status = response.status();
    let body = response.text().await.unwrap_or_default();
    if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&body)
        && let Some(detail) = parsed
            .get("detail")
            .or_else(|| parsed.get("error"))
            .and_then(|v| v.as_str())
    {
        let code = parsed
            .get("code")
            .and_then(|v| v.as_str())
            .map(leak_code)
            .unwrap_or_else(|| status_code(status));
        let retryable = parsed
            .get("retryable")
            .and_then(|v| v.as_bool())
            .unwrap_or_else(|| status.is_server_error() || status.as_u16() == 429);
        return llm_err(code, detail.to_owned(), retryable);
    }
    llm_err(
        status_code(status),
        format!("LAN server returned HTTP {}: {body}", status.as_u16()),
        status.is_server_error() || status.as_u16() == 429,
    )
}

fn status_code(status: reqwest::StatusCode) -> &'static str {
    match status.as_u16() {
        401 | 403 => "llm.auth_failed",
        429 => "llm.rate_limited",
        408 | 504 => "llm.timeout",
        _ => "llm.request_failed",
    }
}

fn leak_code(code: &str) -> &'static str {
    match code {
        "llm.auth_failed" => "llm.auth_failed",
        "llm.rate_limited" => "llm.rate_limited",
        "llm.timeout" => "llm.timeout",
        "llm.network_error" => "llm.network_error",
        "llm.invalid_response" => "llm.invalid_response",
        "llm.unsupported_provider" => "llm.unsupported_provider",
        "translation.invalid_target_language" => "translation.invalid_target_language",
        "translation.invalid_text" => "translation.invalid_text",
        "translation.local_runtime_unavailable" => "translation.local_runtime_unavailable",
        "translation.local_queue_full" => "translation.local_queue_full",
        "translation.timeout" => "translation.timeout",
        "translation.empty_result" => "translation.empty_result",
        _ => "llm.request_failed",
    }
}

fn llm_err(code: &'static str, detail: impl Into<String>, retryable: bool) -> LlmError {
    LlmError {
        code,
        detail: detail.into(),
        retryable,
        retry_after: None,
    }
}

fn trans_err(code: &'static str, detail: impl Into<String>, retryable: bool) -> TranslationError {
    TranslationError {
        code,
        detail: detail.into(),
        retryable,
        retry_after: None,
    }
}

impl From<&TranslationContextEntry> for LanTranslationContextEntry {
    fn from(entry: &TranslationContextEntry) -> Self {
        Self {
            source: entry.source.clone(),
            text: entry.text.clone(),
            created_at: entry.created_at.clone(),
            speaker: entry.speaker.clone(),
        }
    }
}

impl From<LanTranslationContextEntry> for TranslationContextEntry {
    fn from(entry: LanTranslationContextEntry) -> Self {
        Self {
            source: entry.source,
            text: entry.text,
            created_at: entry.created_at,
            speaker: entry.speaker,
        }
    }
}

impl From<&ResolvedGlossaryRule> for LanGlossaryRule {
    fn from(rule: &ResolvedGlossaryRule) -> Self {
        Self {
            source: rule.source.clone(),
            target: rule.target.clone(),
            case_sensitive: rule.case_sensitive,
        }
    }
}

impl From<LanGlossaryRule> for ResolvedGlossaryRule {
    fn from(rule: LanGlossaryRule) -> Self {
        Self {
            source: rule.source,
            target: rule.target,
            category: GlossaryCategory::Custom,
            case_sensitive: rule.case_sensitive,
            note: None,
        }
    }
}

impl From<&RoomTranslationContext> for LanRoomContext {
    fn from(ctx: &RoomTranslationContext) -> Self {
        Self {
            world_name: ctx.world_name.clone(),
            current_speaker: ctx.current_speaker.as_ref().map(|s| LanRoomSpeaker {
                label: s.label.clone(),
                display_name: s.display_name.clone(),
            }),
            participants: ctx
                .participants
                .iter()
                .map(|s| LanRoomSpeaker {
                    label: s.label.clone(),
                    display_name: s.display_name.clone(),
                })
                .collect(),
            speaker_labels: ctx.speaker_labels.clone(),
        }
    }
}

impl From<LanRoomContext> for RoomTranslationContext {
    fn from(ctx: LanRoomContext) -> Self {
        Self {
            world_name: ctx.world_name,
            current_speaker: ctx.current_speaker.map(|s| RoomSpeakerRef {
                label: s.label,
                display_name: s.display_name,
            }),
            participants: ctx
                .participants
                .into_iter()
                .map(|s| RoomSpeakerRef {
                    label: s.label,
                    display_name: s.display_name,
                })
                .collect(),
            speaker_labels: ctx.speaker_labels,
        }
    }
}

fn prepare_pairing_client(
    base_url: &str,
    tls_cert_sha256: &str,
) -> Result<(String, reqwest::Client), (axum::http::StatusCode, String, String)> {
    use axum::http::StatusCode;
    let raw = base_url.trim();
    let url = reqwest::Url::parse(raw)
        .ok()
        .filter(|u| u.scheme() == "https")
        .ok_or_else(|| {
            (
                StatusCode::UNPROCESSABLE_ENTITY,
                "lan_pair.invalid_url".to_string(),
                "LAN server Base URL must use HTTPS".to_string(),
            )
        })?;
    let origin = url.as_str().trim_end_matches('/').to_owned();
    let client =
        pinned_http_client(tls_cert_sha256, Duration::from_secs(10)).map_err(|detail| {
            (
                StatusCode::UNPROCESSABLE_ENTITY,
                "lan_pair.invalid_fingerprint".to_string(),
                detail,
            )
        })?;
    Ok((origin, client))
}

async fn parse_pairing_error(
    response: reqwest::Response,
) -> (axum::http::StatusCode, String, String) {
    use axum::http::StatusCode;
    let status = response.status();
    let http_status = StatusCode::from_u16(status.as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
    let body: serde_json::Value = response.json().await.unwrap_or_default();
    let code = body
        .get("code")
        .and_then(|v| v.as_str())
        .or_else(|| body.pointer("/error/code").and_then(|v| v.as_str()))
        .unwrap_or("lan_pair.failed")
        .to_owned();
    let message = body
        .get("detail")
        .and_then(|v| v.as_str())
        .or_else(|| body.pointer("/error/message").and_then(|v| v.as_str()))
        .unwrap_or("Pairing failed")
        .to_owned();
    (http_status, code, message)
}

pub(crate) async fn request_pairing_pin(
    base_url: &str,
    tls_cert_sha256: &str,
    client_name: Option<&str>,
) -> Result<super::LanPairRequestResponse, (axum::http::StatusCode, String, String)> {
    use axum::http::StatusCode;
    let (origin, client) = prepare_pairing_client(base_url, tls_cert_sha256)?;
    let response = client
        .post(format!("{origin}/v1/lan/pair/request"))
        .json(&super::LanPairRequestBody {
            client_name: client_name.map(str::to_owned),
        })
        .send()
        .await
        .map_err(|e| {
            (
                StatusCode::BAD_GATEWAY,
                "lan_pair.unreachable".to_string(),
                format!("Failed to reach LAN server: {}", format_reqwest_error(&e)),
            )
        })?;
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Err((
            StatusCode::NOT_IMPLEMENTED,
            "lan_pair.request_unsupported".to_string(),
            "The LAN server does not support remote PIN requests; generate a PIN manually on the server".to_string(),
        ));
    }
    if !response.status().is_success() {
        return Err(parse_pairing_error(response).await);
    }
    response.json().await.map_err(|e| {
        (
            StatusCode::BAD_GATEWAY,
            "lan_pair.invalid_response".to_string(),
            format!("Invalid pairing request response from LAN server: {e}"),
        )
    })
}

pub(crate) async fn claim_pairing_pin(
    base_url: &str,
    tls_cert_sha256: &str,
    pin: &str,
) -> Result<super::LanPairClaimResponse, (axum::http::StatusCode, String, String)> {
    use axum::http::StatusCode;
    let (origin, client) = prepare_pairing_client(base_url, tls_cert_sha256)?;
    let response = client
        .post(format!("{origin}/v1/lan/pair/claim"))
        .json(&super::LanPairClaimRequest {
            pin: pin.to_owned(),
        })
        .send()
        .await
        .map_err(|e| {
            (
                StatusCode::BAD_GATEWAY,
                "lan_pair.unreachable".to_string(),
                format!("Failed to reach LAN server: {}", format_reqwest_error(&e)),
            )
        })?;
    if !response.status().is_success() {
        return Err(parse_pairing_error(response).await);
    }
    response.json().await.map_err(|e| {
        (
            StatusCode::BAD_GATEWAY,
            "lan_pair.invalid_response".to_string(),
            format!("Invalid pairing response from LAN server: {e}"),
        )
    })
}
