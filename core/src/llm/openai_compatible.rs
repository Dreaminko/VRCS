use std::time::Duration;

use base64::Engine as _;
use futures_util::StreamExt;
use reqwest::header;
use serde_json::{Value, json};

use crate::config::ApiProfile;
use crate::providers::{self, OPENROUTER_PROVIDER, OpenAiProtocolBehavior};

use super::http::{
    completion_error, invalid_response, network_error, response_status_error_for_provider,
};
use super::reasoning::{self, InlineReasoningFilter};
use super::{LlmCacheHints, LlmError, LlmProgress, LlmRequest};

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct SamplingOverrides {
    pub temperature: Option<f64>,
    pub top_p: Option<f64>,
    pub top_k: Option<u32>,
    pub repeat_penalty: Option<f64>,
}

impl SamplingOverrides {
    pub(crate) const fn greedy() -> Self {
        Self {
            temperature: Some(0.0),
            top_p: None,
            top_k: None,
            repeat_penalty: None,
        }
    }

    pub(crate) const fn hunyuan_mt() -> Self {
        Self {
            temperature: Some(0.7),
            top_p: Some(0.6),
            top_k: Some(20),
            repeat_penalty: Some(1.05),
        }
    }

    fn apply(self, body: &mut Value) {
        if let Some(temperature) = self.temperature {
            body["temperature"] = json!(temperature);
        }
        if let Some(top_p) = self.top_p {
            body["top_p"] = json!(top_p);
        }
        if let Some(top_k) = self.top_k {
            body["top_k"] = json!(top_k);
        }
        if let Some(repeat_penalty) = self.repeat_penalty {
            body["repeat_penalty"] = json!(repeat_penalty);
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn generate_with_sampling(
    http: &reqwest::Client,
    profile: &ApiProfile,
    api_key: &str,
    request: LlmRequest<'_>,
    provider_name: &str,
    behavior: OpenAiProtocolBehavior,
    model_details: Option<&super::openrouter::ModelDetails>,
    sampling: Option<SamplingOverrides>,
    on_progress: Option<&LlmProgress>,
) -> Result<String, LlmError> {
    generate_chat_completion_with_sampling(
        http,
        chat_completions_url(profile)?,
        api_key,
        request,
        provider_name,
        behavior,
        profile,
        on_progress,
        None,
        model_details,
        sampling,
        LlmCacheHints::default(),
    )
    .await
}

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub(super) async fn generate(
    http: &reqwest::Client,
    profile: &ApiProfile,
    api_key: &str,
    request: LlmRequest<'_>,
    provider_name: &str,
    behavior: OpenAiProtocolBehavior,
    model_details: Option<&super::openrouter::ModelDetails>,
    on_progress: Option<&LlmProgress>,
) -> Result<String, LlmError> {
    generate_with_cache(
        http,
        profile,
        api_key,
        request,
        provider_name,
        behavior,
        model_details,
        LlmCacheHints::default(),
        on_progress,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn generate_with_cache(
    http: &reqwest::Client,
    profile: &ApiProfile,
    api_key: &str,
    request: LlmRequest<'_>,
    provider_name: &str,
    behavior: OpenAiProtocolBehavior,
    model_details: Option<&super::openrouter::ModelDetails>,
    cache_hints: LlmCacheHints<'_>,
    on_progress: Option<&LlmProgress>,
) -> Result<String, LlmError> {
    generate_chat_completion_with_sampling(
        http,
        chat_completions_url(profile)?,
        api_key,
        request,
        provider_name,
        behavior,
        profile,
        on_progress,
        None,
        model_details,
        None,
        cache_hints,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn generate_with_image(
    http: &reqwest::Client,
    profile: &ApiProfile,
    api_key: &str,
    request: LlmRequest<'_>,
    image: &[u8],
    provider_name: &str,
    behavior: OpenAiProtocolBehavior,
    model_details: Option<&super::openrouter::ModelDetails>,
    on_progress: Option<&LlmProgress>,
) -> Result<String, LlmError> {
    generate_chat_completion(
        http,
        chat_completions_url(profile)?,
        api_key,
        request,
        provider_name,
        behavior,
        profile,
        on_progress,
        Some(image),
        model_details,
    )
    .await
}

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub(super) async fn generate_standard(
    http: &reqwest::Client,
    profile: &ApiProfile,
    endpoint: String,
    api_key: &str,
    request: LlmRequest<'_>,
    provider_name: &str,
    behavior: OpenAiProtocolBehavior,
    on_progress: Option<&LlmProgress>,
) -> Result<String, LlmError> {
    generate_standard_with_cache(
        http,
        profile,
        endpoint,
        api_key,
        request,
        provider_name,
        behavior,
        LlmCacheHints::default(),
        on_progress,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn generate_standard_with_cache(
    http: &reqwest::Client,
    profile: &ApiProfile,
    endpoint: String,
    api_key: &str,
    request: LlmRequest<'_>,
    provider_name: &str,
    behavior: OpenAiProtocolBehavior,
    cache_hints: LlmCacheHints<'_>,
    on_progress: Option<&LlmProgress>,
) -> Result<String, LlmError> {
    generate_chat_completion_with_sampling(
        http,
        endpoint,
        api_key,
        request,
        provider_name,
        behavior,
        profile,
        on_progress,
        None,
        None,
        None,
        cache_hints,
    )
    .await
}

pub(super) async fn list_models(
    http: &reqwest::Client,
    profile: &ApiProfile,
    api_key: &str,
) -> Result<Vec<String>, LlmError> {
    list_model_catalog(http, profile, api_key)
        .await
        .map(|catalog| catalog.models)
}

pub(super) async fn list_model_catalog(
    http: &reqwest::Client,
    profile: &ApiProfile,
    api_key: &str,
) -> Result<super::model_catalog::ModelCatalog, LlmError> {
    if profile.provider == OPENROUTER_PROVIDER {
        return super::openrouter::fetch_catalog(http, profile, api_key).await;
    }
    let request = apply_profile_request(http.get(models_url(profile)?), profile, api_key)?;
    super::http::list_model_catalog(request, &profile.provider).await
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn test_streaming(
    http: &reqwest::Client,
    profile: &ApiProfile,
    api_key: &str,
    request: LlmRequest<'_>,
    provider_name: &str,
    behavior: OpenAiProtocolBehavior,
    model_details: Option<&super::openrouter::ModelDetails>,
    on_progress: &LlmProgress,
) -> Result<String, LlmError> {
    let mut body = chat_completion_body(&request, behavior, true);
    if profile.provider == OPENROUTER_PROVIDER {
        super::openrouter::apply_reasoning(&mut body, model_details, request.thinking_enabled);
    }
    apply_profile_thinking_mode(&mut body, profile);
    let fallback_details = super::models_dev::model_details(profile, request.model);
    if let Some(details) = &fallback_details {
        details.apply_request(&mut body, &profile.provider, request.thinking_enabled);
    }
    reasoning::apply_explicit_control(
        &mut body,
        &profile.provider,
        &request,
        model_details.or(fallback_details.as_ref()),
    )?;
    let endpoint = chat_completions_url(profile)?;
    check_request_size(&profile.provider, &endpoint, &body)?;
    let timeout = Duration::from_millis(profile.timeout_ms);
    let builder = apply_profile_request_with_timeout(
        http.post(endpoint).json(&body),
        profile,
        api_key,
        None,
    )?;
    let response = send_with_timeout(builder, timeout, provider_name).await?;
    let status = response.status();
    if !status.is_success() {
        let error = tokio::time::timeout(
            timeout,
            response_status_error_for_provider(response, status, Some(&profile.provider)),
        )
        .await
        .map_err(|_| timeout_error(provider_name, "reading error response", timeout))?;
        return Err(error);
    }
    if !is_event_stream(&response) {
        return Err(LlmError {
            code: "llm.sse_incompatible",
            detail: "The service did not return a text/event-stream response".into(),
            retryable: false,
            retry_after: None,
        });
    }
    stream_chat_completion(
        response,
        on_progress,
        provider_name,
        behavior,
        request.model,
        timeout,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn generate_chat_completion(
    http: &reqwest::Client,
    endpoint: String,
    api_key: &str,
    request: LlmRequest<'_>,
    provider_name: &str,
    behavior: OpenAiProtocolBehavior,
    profile: &ApiProfile,
    on_progress: Option<&LlmProgress>,
    image: Option<&[u8]>,
    model_details: Option<&super::openrouter::ModelDetails>,
) -> Result<String, LlmError> {
    generate_chat_completion_with_sampling(
        http,
        endpoint,
        api_key,
        request,
        provider_name,
        behavior,
        profile,
        on_progress,
        image,
        model_details,
        None,
        LlmCacheHints::default(),
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn generate_chat_completion_with_sampling(
    http: &reqwest::Client,
    endpoint: String,
    api_key: &str,
    request: LlmRequest<'_>,
    provider_name: &str,
    behavior: OpenAiProtocolBehavior,
    profile: &ApiProfile,
    on_progress: Option<&LlmProgress>,
    image: Option<&[u8]>,
    model_details: Option<&super::openrouter::ModelDetails>,
    sampling: Option<SamplingOverrides>,
    cache_hints: LlmCacheHints<'_>,
) -> Result<String, LlmError> {
    let mut body = chat_completion_body(&request, behavior, on_progress.is_some());
    apply_explicit_cache_control(&mut body, profile, &request, cache_hints);
    apply_streaming_usage_options(&mut body, profile, behavior, on_progress.is_some());
    if profile.provider == OPENROUTER_PROVIDER {
        super::openrouter::apply_reasoning(&mut body, model_details, request.thinking_enabled);
    }
    apply_profile_thinking_mode(&mut body, profile);
    let fallback_details = super::models_dev::model_details(profile, request.model);
    if let Some(details) = &fallback_details {
        details.apply_request(&mut body, &profile.provider, request.thinking_enabled);
    }
    if let Some(details) = model_details {
        details.apply_request(&mut body, &profile.provider, request.thinking_enabled);
    }
    reasoning::apply_explicit_control(
        &mut body,
        &profile.provider,
        &request,
        model_details.or(fallback_details.as_ref()),
    )?;
    if let Some(sampling) = sampling {
        sampling.apply(&mut body);
    }
    if let Some(image) = image
        && let Some(user_message) = body["messages"].as_array_mut().and_then(|m| m.last_mut())
    {
        user_message["content"] = json!([
            { "type": "text", "text": request.input },
            {
                "type": "image_url",
                "image_url": { "url": format!("data:image/png;base64,{}", crate::base64_standard().encode(image)) }
            }
        ]);
    }
    check_request_size(&profile.provider, &endpoint, &body)?;
    let timeout = Duration::from_millis(profile.timeout_ms);
    let streaming = on_progress.is_some();
    let builder = http.post(endpoint).json(&body);
    let response = if streaming {
        let builder = apply_profile_request_with_timeout(builder, profile, api_key, None)?;
        send_with_timeout(builder, timeout, provider_name).await?
    } else {
        let builder = apply_profile_request(builder, profile, api_key)?;
        builder.send().await.map_err(network_error)?
    };
    let status = response.status();
    if !status.is_success() {
        let error = if streaming {
            tokio::time::timeout(
                timeout,
                response_status_error_for_provider(response, status, Some(&profile.provider)),
            )
            .await
            .map_err(|_| timeout_error(provider_name, "reading error response", timeout))?
        } else {
            response_status_error_for_provider(response, status, Some(&profile.provider)).await
        };
        return Err(error);
    }
    if let Some(progress) = on_progress.filter(|_| is_event_stream(&response)) {
        return stream_chat_completion(
            response,
            progress,
            provider_name,
            behavior,
            request.model,
            timeout,
        )
        .await;
    }
    let value: Value = if streaming {
        tokio::time::timeout(timeout, response.json())
            .await
            .map_err(|_| timeout_error(provider_name, "reading response body", timeout))?
            .map_err(invalid_response)?
    } else {
        response.json().await.map_err(invalid_response)?
    };
    trace_usage(&value, provider_name, request.model);
    check_completion_status(&value, provider_name)?;
    let text = extract_text(&value).ok_or_else(|| LlmError {
        code: "llm.invalid_response",
        detail: format!("{provider_name} response did not contain text"),
        retryable: false,
        retry_after: None,
    })?;
    let text = reasoning::sanitize_response_text(behavior, request.model, &text);
    if text.is_empty() {
        return Err(LlmError {
            code: "llm.invalid_response",
            detail: format!("{provider_name} response did not contain final answer text"),
            retryable: false,
            retry_after: None,
        });
    }
    if let Some(progress) = on_progress {
        progress(&text);
    }
    Ok(text)
}

fn chat_completion_body(
    request: &LlmRequest<'_>,
    behavior: OpenAiProtocolBehavior,
    stream: bool,
) -> Value {
    let messages = if request.instructions.trim().is_empty() {
        json!([
            { "role": "user", "content": request.input }
        ])
    } else {
        json!([
            { "role": "system", "content": request.instructions },
            { "role": "user", "content": request.input }
        ])
    };
    let mut body = json!({
        "model": request.model,
        "messages": messages,
        "stream": stream
    });
    if let Some(limit) = request.max_output_tokens {
        let field = providers::llm_hooks_for_behavior(behavior).max_tokens_field;
        body[field] = json!(limit);
    }
    reasoning::apply_chat_completion_reasoning(
        &mut body,
        behavior,
        request.model,
        request.thinking_enabled,
        stream,
    );
    body
}

fn apply_explicit_cache_control(
    body: &mut Value,
    profile: &ApiProfile,
    request: &LlmRequest<'_>,
    cache_hints: LlmCacheHints<'_>,
) {
    let prefix_len = cache_hints.static_prefix_len;
    if prefix_len == 0
        || prefix_len > request.instructions.len()
        || !request.instructions.is_char_boundary(prefix_len)
    {
        return;
    }
    let model = request.model.trim().to_ascii_lowercase();
    let is_openrouter_anthropic = profile.provider == OPENROUTER_PROVIDER
        && (model.starts_with("anthropic/") || model.starts_with("claude-"));
    if !is_openrouter_anthropic {
        return;
    }
    let static_part = request.instructions[..prefix_len].trim_end();
    let min_tokens = if model.contains("haiku") {
        2_048
    } else {
        1_024
    };
    if estimated_min_tokens(static_part) < min_tokens {
        return;
    }
    let dynamic_part = request.instructions[prefix_len..].trim_start();
    let blocks = if dynamic_part.is_empty() {
        json!([
            {
                "type": "text",
                "text": static_part,
                "cache_control": { "type": "ephemeral" }
            }
        ])
    } else {
        json!([
            {
                "type": "text",
                "text": static_part,
                "cache_control": { "type": "ephemeral" }
            },
            {
                "type": "text",
                "text": dynamic_part
            }
        ])
    };
    if let Some(system_msg) = body["messages"]
        .as_array_mut()
        .and_then(|messages| messages.first_mut())
        .filter(|msg| msg["role"] == "system")
    {
        system_msg["content"] = blocks;
    }
}

fn estimated_min_tokens(text: &str) -> usize {
    let mut ascii_bytes = 0usize;
    let mut non_ascii_chars = 0usize;
    for ch in text.chars() {
        if ch.is_ascii() {
            ascii_bytes += 1;
        } else {
            non_ascii_chars += 1;
        }
    }
    ascii_bytes / 4 + non_ascii_chars
}

fn apply_streaming_usage_options(
    body: &mut Value,
    profile: &ApiProfile,
    behavior: OpenAiProtocolBehavior,
    stream: bool,
) {
    if !stream || body.get("stream_options").is_some() {
        return;
    }
    if profile.provider == OPENROUTER_PROVIDER
        || matches!(
            behavior,
            OpenAiProtocolBehavior::Alibaba
                | OpenAiProtocolBehavior::DeepSeek
                | OpenAiProtocolBehavior::Mimo
        )
    {
        body["stream_options"] = json!({ "include_usage": true });
    }
}

fn apply_profile_thinking_mode(body: &mut Value, profile: &ApiProfile) {
    if !providers::endpoint(&profile.provider).is_some_and(|spec| spec.supports_thinking_mode()) {
        return;
    }
    match profile.thinking_mode.as_deref() {
        Some("disabled") => {
            body["reasoning_effort"] = json!("none");
        }
        Some("enabled") => {
            body["reasoning_effort"] = json!("medium");
        }
        _ => {}
    }
}

pub(super) fn apply_profile_request(
    builder: reqwest::RequestBuilder,
    profile: &ApiProfile,
    api_key: &str,
) -> Result<reqwest::RequestBuilder, LlmError> {
    apply_profile_request_with_timeout(
        builder,
        profile,
        api_key,
        Some(Duration::from_millis(profile.timeout_ms)),
    )
}

fn apply_profile_request_with_timeout(
    mut builder: reqwest::RequestBuilder,
    profile: &ApiProfile,
    api_key: &str,
    timeout: Option<Duration>,
) -> Result<reqwest::RequestBuilder, LlmError> {
    if let Some(timeout) = timeout {
        builder = builder.timeout(timeout);
    }
    if let Some(user_agent) = providers::llm_hooks(&profile.provider).user_agent {
        builder = builder.header(reqwest::header::USER_AGENT, user_agent);
    }
    if profile.requires_api_key() {
        builder = builder.bearer_auth(api_key);
    }
    for custom in &profile.headers {
        let name = reqwest::header::HeaderName::from_bytes(custom.name.trim().as_bytes()).map_err(
            |error| LlmError {
                code: "llm.invalid_profile",
                detail: error.to_string(),
                retryable: false,
                retry_after: None,
            },
        )?;
        let value =
            reqwest::header::HeaderValue::from_str(&custom.value).map_err(|error| LlmError {
                code: "llm.invalid_profile",
                detail: error.to_string(),
                retryable: false,
                retry_after: None,
            })?;
        builder = builder.header(name, value);
    }
    Ok(builder)
}

async fn send_with_timeout(
    builder: reqwest::RequestBuilder,
    timeout: Duration,
    provider_name: &str,
) -> Result<reqwest::Response, LlmError> {
    tokio::time::timeout(timeout, builder.send())
        .await
        .map_err(|_| timeout_error(provider_name, "waiting for response headers", timeout))?
        .map_err(network_error)
}

fn timeout_error(provider_name: &str, stage: &str, timeout: Duration) -> LlmError {
    LlmError {
        code: "llm.timeout",
        detail: format!(
            "{provider_name} request timed out after {}ms while {stage}",
            timeout.as_millis()
        ),
        retryable: true,
        retry_after: None,
    }
}

async fn stream_chat_completion(
    response: reqwest::Response,
    on_progress: &LlmProgress,
    provider_name: &str,
    behavior: OpenAiProtocolBehavior,
    model: &str,
    idle_timeout: Duration,
) -> Result<String, LlmError> {
    let mut chunks = response.bytes_stream();
    let mut buffer = Vec::<u8>::new();
    let mut output = String::new();
    let mut event = Vec::new();
    let mut finished = false;
    let mut filter = reasoning::should_filter_inline_reasoning(behavior, model)
        .then(InlineReasoningFilter::default);
    while let Some(chunk) = tokio::time::timeout(idle_timeout, chunks.next())
        .await
        .map_err(|_| timeout_error(provider_name, "waiting for next stream chunk", idle_timeout))?
    {
        buffer.extend_from_slice(&chunk.map_err(network_error)?);
        let mut cursor = 0usize;
        while let Some(rel) = buffer[cursor..].iter().position(|byte| *byte == b'\n') {
            let end = cursor + rel + 1;
            let line = &buffer[cursor..end];
            cursor = end;
            if line.iter().all(|byte| matches!(byte, b'\r' | b'\n')) {
                if process_sse_event(
                    &event,
                    &mut output,
                    filter.as_mut(),
                    on_progress,
                    provider_name,
                    model,
                    &mut finished,
                )? {
                    return completed_filtered_stream(output, filter, on_progress, provider_name);
                }
                event.clear();
            } else {
                event.extend_from_slice(line);
            }
        }
        if cursor > 0 {
            buffer.drain(..cursor);
        }
    }
    event.extend_from_slice(&buffer);
    if !event.is_empty() {
        finished |= process_sse_event(
            &event,
            &mut output,
            filter.as_mut(),
            on_progress,
            provider_name,
            model,
            &mut finished,
        )?;
    }
    if !finished {
        return Err(LlmError {
            code: "llm.provider_unavailable",
            detail: format!("{provider_name} stream ended before completion"),
            retryable: true,
            retry_after: None,
        });
    }
    completed_filtered_stream(output, filter, on_progress, provider_name)
}

#[allow(clippy::too_many_arguments)]
fn process_sse_event(
    event: &[u8],
    output: &mut String,
    filter: Option<&mut InlineReasoningFilter>,
    on_progress: &LlmProgress,
    provider_name: &str,
    model: &str,
    finished: &mut bool,
) -> Result<bool, LlmError> {
    let event = std::str::from_utf8(event).map_err(|error| LlmError {
        code: "llm.invalid_response",
        detail: error.to_string(),
        retryable: false,
        retry_after: None,
    })?;
    let data = event
        .lines()
        .filter_map(|line| line.strip_prefix("data:").map(str::trim_start))
        .collect::<Vec<_>>()
        .join("\n");
    if data.is_empty() {
        return Ok(false);
    }
    process_sse_data(
        data.trim(),
        output,
        filter,
        on_progress,
        provider_name,
        model,
        finished,
    )
}

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
fn process_sse_line(
    line: &[u8],
    output: &mut String,
    filter: Option<&mut InlineReasoningFilter>,
    on_progress: &LlmProgress,
    provider_name: &str,
    model: &str,
    finished: &mut bool,
) -> Result<bool, LlmError> {
    let line = std::str::from_utf8(line).map_err(|error| LlmError {
        code: "llm.invalid_response",
        detail: error.to_string(),
        retryable: false,
        retry_after: None,
    })?;
    let Some(data) = line.trim().strip_prefix("data:").map(str::trim) else {
        return Ok(false);
    };
    process_sse_data(
        data,
        output,
        filter,
        on_progress,
        provider_name,
        model,
        finished,
    )
}

#[allow(clippy::too_many_arguments)]
fn process_sse_data(
    data: &str,
    output: &mut String,
    filter: Option<&mut InlineReasoningFilter>,
    on_progress: &LlmProgress,
    provider_name: &str,
    model: &str,
    finished: &mut bool,
) -> Result<bool, LlmError> {
    if data == "[DONE]" {
        return Ok(true);
    }
    let value: Value = serde_json::from_str(data).map_err(|error| LlmError {
        code: "llm.invalid_response",
        detail: error.to_string(),
        retryable: false,
        retry_after: None,
    })?;
    trace_usage(&value, provider_name, model);
    check_completion_status(&value, provider_name)?;
    *finished |= value
        .pointer("/choices/0/finish_reason")
        .and_then(Value::as_str)
        == Some("stop");
    if let Some(delta) = extract_delta(&value) {
        let delta = match filter {
            Some(filter) => filter.push(&delta),
            None => delta,
        };
        if !delta.is_empty() {
            output.push_str(&delta);
            on_progress(output);
        }
    }
    Ok(false)
}

fn check_completion_status(value: &Value, provider_name: &str) -> Result<(), LlmError> {
    if let Some(error) = completion_error(value) {
        return Err(error);
    }
    if let Some(reason) = value
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|choices| {
            choices
                .iter()
                .filter_map(|choice| choice.get("finish_reason").and_then(Value::as_str))
                .find(|reason| matches!(*reason, "error" | "content_filter"))
        })
    {
        return Err(LlmError {
            code: "llm.request_failed",
            detail: format!("{provider_name} response failed (finish_reason={reason})"),
            retryable: false,
            retry_after: None,
        });
    }
    if value
        .get("choices")
        .and_then(Value::as_array)
        .is_some_and(|choices| {
            choices
                .iter()
                .any(|choice| choice.get("finish_reason").and_then(Value::as_str) == Some("length"))
        })
    {
        return Err(LlmError {
            code: "llm.request_failed",
            detail: format!(
                "{provider_name} response was incomplete: output token limit reached (finish_reason=length). Increase the output token limit or disable thinking."
            ),
            retryable: false,
            retry_after: None,
        });
    }
    Ok(())
}

fn completed_filtered_stream(
    mut output: String,
    filter: Option<InlineReasoningFilter>,
    on_progress: &LlmProgress,
    provider_name: &str,
) -> Result<String, LlmError> {
    if let Some(mut filter) = filter {
        let remaining = filter.finish();
        if !remaining.is_empty() {
            output.push_str(&remaining);
            on_progress(&output);
        }
    }
    completed_stream(output, provider_name)
}

fn completed_stream(output: String, provider_name: &str) -> Result<String, LlmError> {
    let output = output.trim().to_owned();
    if output.is_empty() {
        return Err(LlmError {
            code: "llm.invalid_response",
            detail: format!("{provider_name} stream did not contain text"),
            retryable: false,
            retry_after: None,
        });
    }
    Ok(output)
}

fn is_event_stream(response: &reqwest::Response) -> bool {
    response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.contains("text/event-stream"))
}

fn check_request_size(provider: &str, endpoint: &str, body: &Value) -> Result<(), LlmError> {
    if let Some(check) = providers::llm_hooks(provider).check_request_size {
        check(endpoint, body).map_err(|detail| LlmError {
            code: "llm.request_failed",
            detail,
            retryable: false,
            retry_after: None,
        })?;
    }
    Ok(())
}

fn chat_completions_url(profile: &ApiProfile) -> Result<String, LlmError> {
    let base_url = if let Some(resolve) =
        providers::endpoint(&profile.provider).and_then(|spec| spec.resolve_chat_base_url)
    {
        resolve(profile).map_err(invalid_profile)?
    } else {
        providers::effective_base_url(profile).map_err(invalid_profile)?
    };
    let base_url = base_url.trim_end_matches('/');
    if base_url.ends_with("/chat/completions") {
        Ok(base_url.into())
    } else {
        Ok(format!("{base_url}/chat/completions"))
    }
}

pub(super) fn models_url(profile: &ApiProfile) -> Result<String, LlmError> {
    let base_url = providers::effective_base_url(profile).map_err(invalid_profile)?;
    let base_url = base_url.trim_end_matches('/');
    let base_url = base_url
        .strip_suffix("/chat/completions")
        .or_else(|| base_url.strip_suffix("/audio/transcriptions"))
        .unwrap_or(base_url)
        .trim_end_matches('/');
    if base_url.ends_with("/models") {
        Ok(base_url.into())
    } else {
        Ok(format!("{base_url}/models"))
    }
}

fn invalid_profile(detail: String) -> LlmError {
    LlmError {
        code: "llm.invalid_profile",
        detail,
        retryable: false,
        retry_after: None,
    }
}

#[cfg(test)]
fn extract_openrouter_models(value: &Value) -> Vec<String> {
    super::openrouter::parse_catalog(value).models
}

fn extract_text(value: &Value) -> Option<String> {
    let content = value.pointer("/choices/0/message/content")?;
    if let Some(text) = content.as_str() {
        return Some(text.trim().to_owned()).filter(|text| !text.is_empty());
    }
    let text = content
        .as_array()?
        .iter()
        .filter_map(|part| part.get("text").and_then(Value::as_str))
        .collect::<String>()
        .trim()
        .to_owned();
    Some(text).filter(|text| !text.is_empty())
}

fn extract_delta(value: &Value) -> Option<String> {
    let content = value.pointer("/choices/0/delta/content")?;
    if let Some(text) = content.as_str() {
        return Some(text.to_owned()).filter(|text| !text.is_empty());
    }
    let text = content
        .as_array()?
        .iter()
        .filter_map(|part| part.get("text").and_then(Value::as_str))
        .collect::<String>();
    Some(text).filter(|text| !text.is_empty())
}

fn trace_usage(value: &Value, provider_name: &str, model: &str) {
    let finish_reason = value
        .pointer("/choices/0/finish_reason")
        .and_then(Value::as_str)
        .filter(|reason| {
            matches!(
                *reason,
                "stop" | "length" | "error" | "content_filter" | "tool_calls"
            )
        });
    if value.get("usage").is_none() && finish_reason.is_none() {
        return;
    }
    let usage = &value["usage"];
    let generation_id = value.get("id").and_then(Value::as_str).filter(|id| {
        id.len() <= 128
            && id
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    });
    let prompt_tokens = usage
        .get("prompt_tokens")
        .or_else(|| usage.get("input_tokens"))
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let completion_tokens = usage
        .get("completion_tokens")
        .or_else(|| usage.get("output_tokens"))
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let reasoning_tokens = usage
        .pointer("/completion_tokens_details/reasoning_tokens")
        .or_else(|| usage.pointer("/output_tokens_details/reasoning_tokens"))
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let prompt_cache_hit_tokens = usage
        .get("prompt_cache_hit_tokens")
        .or_else(|| usage.pointer("/prompt_tokens_details/cached_tokens"))
        .or_else(|| usage.pointer("/input_tokens_details/cached_tokens"))
        .or_else(|| usage.get("cache_read_input_tokens"))
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let prompt_cache_write_tokens = usage
        .pointer("/prompt_tokens_details/cache_write_tokens")
        .or_else(|| usage.get("cache_creation_input_tokens"))
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let prompt_cache_miss_tokens = usage
        .get("prompt_cache_miss_tokens")
        .and_then(Value::as_u64)
        .unwrap_or_else(|| prompt_tokens.saturating_sub(prompt_cache_hit_tokens));
    tracing::info!(
        provider = provider_name,
        model,
        finish_reason,
        generation_id,
        prompt_tokens,
        completion_tokens,
        reasoning_tokens,
        prompt_cache_hit_tokens,
        prompt_cache_miss_tokens,
        prompt_cache_write_tokens,
        "LLM token usage"
    );
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;
    use crate::config::{ApiAuthMode, HttpHeaderConfig};
    use crate::providers::{GROQ_PROVIDER, OPENAI_COMPATIBLE_PROVIDER};

    #[tokio::test]
    async fn openrouter_wire_request_excludes_reasoning_and_preserves_image_budget() {
        use axum::{Json, Router, routing::post};
        let (sender, mut receiver) = tokio::sync::mpsc::unbounded_channel();
        let app = Router::new().route("/chat/completions", post(move |Json(body): Json<Value>| async move {
            sender.send(body).unwrap();
            Json(json!({"choices": [{"finish_reason": "stop", "message": {"content": "OK", "reasoning": "private"}}]}))
        }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = format!("http://{}/chat/completions", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let http = crate::http_client_builder().no_proxy().build().unwrap();
        let profile = ApiProfile {
            provider: OPENROUTER_PROVIDER.into(),
            auth_mode: ApiAuthMode::None,
            ..ApiProfile::default()
        };
        let details = super::super::openrouter::ModelDetails {
            input_modalities: vec!["text".into(), "image".into()],
            reasoning: Some(super::super::openrouter::ReasoningOptions {
                mandatory: Some(true),
                supports_max_tokens: Some(true),
                supported_efforts: Some(vec!["high".into(), "low".into(), "minimal".into()]),
                ..Default::default()
            }),
            field_sources: [("reasoning".into(), "provider_api".into())].into(),
            ..Default::default()
        };
        for (setting, expected_reasoning) in [
            (None, json!({"exclude": true, "effort": "minimal"})),
            (
                Some(crate::config::ReasoningSetting::Effort("high".into())),
                json!({"exclude": true, "effort": "high"}),
            ),
            (
                Some(crate::config::ReasoningSetting::BudgetTokens(128)),
                json!({"exclude": true, "max_tokens": 128}),
            ),
        ] {
            for image in [None, Some(b"png".as_slice())] {
                for streamed in [false, true] {
                    let progress = |_: &str| {};
                    let result = generate_chat_completion(
                        &http,
                        endpoint.clone(),
                        "",
                        LlmRequest {
                            model: "openai/gpt-5-mini",
                            instructions: "Reply",
                            input: "hello",
                            max_output_tokens: Some(256),
                            thinking_enabled: false,
                            reasoning_control: setting.clone(),
                        },
                        "OpenRouter",
                        OpenAiProtocolBehavior::Standard,
                        &profile,
                        streamed.then_some(&progress as &LlmProgress),
                        image,
                        Some(&details),
                    )
                    .await
                    .unwrap();
                    assert_eq!(result, "OK");
                    let body = receiver.recv().await.unwrap();
                    assert_eq!(body["max_tokens"], 256);
                    assert_eq!(body["reasoning"], expected_reasoning);
                    assert_eq!(body["stream"], streamed);
                    assert!(body.get("enable_thinking").is_none());
                    assert!(body.get("reasoning_effort").is_none());
                    if image.is_some() {
                        assert_eq!(body["messages"][1]["content"][1]["type"], "image_url");
                    }
                }
            }
        }
        server.abort();
    }

    #[tokio::test]
    async fn image_requests_preserve_provider_reasoning_and_final_answer_filtering() {
        use axum::{Json, Router, routing::post};

        for (behavior, model, reply) in [
            (
                OpenAiProtocolBehavior::DeepSeek,
                "deepseek-flash",
                "Visible answer",
            ),
            (
                OpenAiProtocolBehavior::Groq,
                "qwen/qwen3.8-27b",
                "<think>private</think>Visible answer",
            ),
            (
                OpenAiProtocolBehavior::Alibaba,
                "qwen3.8-max",
                "Visible answer",
            ),
            (
                OpenAiProtocolBehavior::Mimo,
                "mimo-v2.6-flash",
                "Visible answer",
            ),
        ] {
            let (sender, receiver) = tokio::sync::oneshot::channel();
            let sender = Arc::new(Mutex::new(Some(sender)));
            let app = Router::new().route(
                "/v1/chat/completions",
                post(move |Json(body): Json<Value>| async move {
                    sender.lock().unwrap().take().unwrap().send(body).unwrap();
                    Json(json!({"choices": [{"finish_reason": "stop", "message": {"content": reply, "reasoning_content": "private"}}]}))
                }),
            );
            let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
                .await
                .unwrap();
            let address = listener.local_addr().unwrap();
            let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
            let profile = ApiProfile {
                provider: OPENAI_COMPATIBLE_PROVIDER.into(),
                base_url: Some(format!("http://{address}/v1")),
                auth_mode: ApiAuthMode::None,
                timeout_ms: 1_000,
                ..ApiProfile::default()
            };
            let request = LlmRequest {
                model,
                instructions: "Answer briefly",
                input: "What is visible?",
                max_output_tokens: Some(256),
                thinking_enabled: false,
                reasoning_control: None,
            };
            let output = generate_with_image(
                &crate::http_client(),
                &profile,
                "",
                request,
                b"\x89PNG\r\n\x1a\n",
                "Test",
                behavior,
                None,
                None,
            )
            .await
            .unwrap();
            let body = receiver.await.unwrap();
            server.abort();
            assert_eq!(output, "Visible answer");
            assert_eq!(body["stream"], false);
            if behavior == OpenAiProtocolBehavior::Mimo {
                assert_eq!(body["max_completion_tokens"], 256);
                assert!(body.get("max_tokens").is_none());
            } else {
                assert_eq!(body["max_tokens"], 256);
            }
            assert_eq!(
                body["messages"][1]["content"],
                json!([
                    {"type": "text", "text": "What is visible?"},
                    {"type": "image_url", "image_url": {"url": "data:image/png;base64,iVBORw0KGgo="}}
                ])
            );
            match behavior {
                OpenAiProtocolBehavior::DeepSeek | OpenAiProtocolBehavior::Mimo => {
                    assert_eq!(body["thinking"]["type"], "disabled")
                }
                OpenAiProtocolBehavior::Groq => {
                    assert_eq!(body["reasoning_format"], "hidden");
                    assert_eq!(body["reasoning_effort"], "none");
                }
                OpenAiProtocolBehavior::Alibaba => assert_eq!(body["enable_thinking"], false),
                _ => unreachable!(),
            }
        }
    }

    #[test]
    fn image_chat_endpoints_follow_provider_connections() {
        for (provider, region, workspace, expected) in [
            (
                providers::DEEPSEEK_PROVIDER,
                None,
                None,
                "https://api.deepseek.com/v1/chat/completions",
            ),
            (
                GROQ_PROVIDER,
                None,
                None,
                "https://api.groq.com/openai/v1/chat/completions",
            ),
            (
                providers::QWEN_AI_PROVIDER,
                None,
                None,
                "https://maas.qianwenaiapi.com/compatible-mode/v1/chat/completions",
            ),
            (
                providers::ALIBABA_TOKEN_PLAN_PROVIDER,
                None,
                None,
                "https://token-plan.cn-beijing.maas.aliyuncs.com/compatible-mode/v1/chat/completions",
            ),
            (
                providers::ALIBABA_PROVIDER,
                Some("singapore"),
                None,
                "https://dashscope-intl.aliyuncs.com/compatible-mode/v1/chat/completions",
            ),
            (
                providers::ALIBABA_PROVIDER,
                Some("china_beijing"),
                Some("ws-example"),
                "https://ws-example.cn-beijing.maas.aliyuncs.com/compatible-mode/v1/chat/completions",
            ),
        ] {
            let profile = ApiProfile {
                provider: provider.into(),
                region: region.map(str::to_owned),
                workspace_id: workspace.map(str::to_owned),
                ..ApiProfile::default()
            };
            assert_eq!(chat_completions_url(&profile).unwrap(), expected);
        }
    }

    #[test]
    fn qwen_cloud_http_endpoints_follow_the_profile_region() {
        for region in [
            "ap-southeast-1",
            "cn-beijing",
            "eu-central-1",
            "cn-hongkong",
            "ap-northeast-1",
            "us-east-1",
        ] {
            let profile = ApiProfile {
                provider: providers::QWEN_CLOUD_PROVIDER.into(),
                region: Some(region.into()),
                ..Default::default()
            };
            let base = format!("https://{region}.maas.qwencloudapi.com/compatible-mode/v1");
            assert_eq!(crate::llm::alibaba::base_url(&profile).unwrap(), base);
            assert_eq!(
                chat_completions_url(&profile).unwrap(),
                format!("{base}/chat/completions")
            );
            assert_eq!(models_url(&profile).unwrap(), format!("{base}/models"));
        }
    }

    #[test]
    fn alibaba_limits_use_the_serialized_body_and_confirmed_endpoint() {
        let mut body = json!({"messages": [{"content": [
            {"type": "text", "text": ""},
            {"type": "image_url", "image_url": {"url": "data:image/png;base64,cG5n"}}
        ]}]});
        let overhead = serde_json::to_vec(&body).unwrap().len();
        for (endpoint, limit, name) in [
            (
                "https://ws.cn-beijing.maas.aliyuncs.com/compatible-mode/v1/chat/completions",
                20_000_000,
                "20 MB",
            ),
            (
                "https://ws.ap-southeast-1.maas.aliyuncs.com/compatible-mode/v1/chat/completions",
                20_000_000,
                "20 MB",
            ),
            (
                "https://token-plan.cn-beijing.maas.aliyuncs.com/compatible-mode/v1/chat/completions",
                20_000_000,
                "20 MB",
            ),
            (
                "https://dashscope.aliyuncs.com/compatible-mode/v1/chat/completions",
                16 * 1024 * 1024,
                "16 MiB",
            ),
            (
                "https://dashscope-intl.aliyuncs.com/compatible-mode/v1/chat/completions",
                16 * 1024 * 1024,
                "16 MiB",
            ),
        ] {
            body["messages"][0]["content"][0]["text"] = json!("a".repeat(limit - overhead));
            check_request_size(providers::ALIBABA_PROVIDER, endpoint, &body).unwrap();

            body["messages"][0]["content"][0]["text"] = json!("a".repeat(limit - overhead + 1));
            let error =
                check_request_size(providers::ALIBABA_PROVIDER, endpoint, &body).unwrap_err();
            assert!(error.detail.contains(name));
            assert!(error.detail.contains("serialized JSON body limit"));
            assert!(!error.retryable);
        }
        body["messages"][0]["content"][0]["text"] = json!("");
        body["messages"][0]["content"][1]["image_url"]["url"] =
            json!(format!("data:image/png;base64,{}", "A".repeat(20_000_000)));
        let error = check_request_size(
            providers::ALIBABA_PROVIDER,
            "https://ws.cn-beijing.maas.aliyuncs.com/compatible-mode/v1/chat/completions",
            &body,
        )
        .unwrap_err();
        assert!(error.detail.contains("Data URI (20 MB)"));
        assert!(!error.retryable);
        for endpoint in [
            "https://api.openai.com/v1/chat/completions",
            "https://api.groq.com/openai/v1/chat/completions",
            "https://api.deepseek.com/v1/chat/completions",
            "https://custom.example/compatible-mode/v1/chat/completions",
            "https://ws.cn-beijing.maas.aliyuncs.com.example/compatible-mode/v1/chat/completions",
            "https://custom-dashscope.aliyuncs.com/compatible-mode/v1/chat/completions",
            "https://dashscope.aliyuncs.com/other/chat/completions",
        ] {
            check_request_size(providers::ALIBABA_PROVIDER, endpoint, &body).unwrap();
        }
    }

    #[test]
    fn filters_openrouter_models_to_text_output_and_excludes_batch_variants() {
        let models = extract_openrouter_models(&json!({ "data": [
            { "id": "text-model", "architecture": { "output_modalities": ["text"] } },
            { "id": "mixed-model", "architecture": { "output_modalities": ["text", "image"] } },
            { "id": "image-model", "architecture": { "output_modalities": ["image"] } },
            { "id": "text-model:batch", "architecture": { "output_modalities": ["text"] } }
        ] }));

        assert_eq!(models, ["mixed-model", "text-model"]);
    }

    #[tokio::test]
    async fn qwen_ai_image_requests_preserve_auth_image_and_thinking_controls() {
        use axum::{Json, Router, http::HeaderMap, routing::post};
        let (sender, mut receiver) = tokio::sync::mpsc::unbounded_channel();
        let app = Router::new().route(
            "/chat/completions",
            post(
                move |headers: HeaderMap, Json(body): Json<Value>| async move {
                    sender.send((headers, body)).unwrap();
                    Json(json!({"choices": [{"finish_reason": "stop", "message": {
                        "content": "A red square", "reasoning_content": "private reasoning"
                    }}]}))
                },
            ),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = format!("http://{}/chat/completions", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let http = crate::http_client_builder().no_proxy().build().unwrap();
        let profile = ApiProfile {
            provider: providers::QWEN_AI_PROVIDER.into(),
            enabled_capabilities: vec![providers::CAPABILITY_IMAGE_UNDERSTANDING.into()],
            ..Default::default()
        };
        for model in ["qwen3.8-max", "qwen3.8-flash", "qwen3-vl-plus"] {
            for enabled in [false, true] {
                let request = LlmRequest {
                    model,
                    instructions: "Answer briefly",
                    input: "What is visible?",
                    max_output_tokens: Some(256),
                    thinking_enabled: enabled,
                    reasoning_control: None,
                };
                let answer = generate_chat_completion(
                    &http,
                    endpoint.clone(),
                    "fixture-key",
                    request,
                    "Qwen AI",
                    OpenAiProtocolBehavior::Alibaba,
                    &profile,
                    None,
                    Some(b"\x89PNG\r\n\x1a\n"),
                    None,
                )
                .await
                .unwrap();
                let (headers, body) = receiver.recv().await.unwrap();
                assert_eq!(headers["authorization"], "Bearer fixture-key");
                assert_eq!(body["model"], model);
                assert_eq!(body["enable_thinking"], enabled, "{model}");
                assert_eq!(body["max_tokens"], 256);
                assert_eq!(body["stream"], false);
                assert_eq!(
                    body["messages"][1]["content"],
                    json!([
                        {"type": "text", "text": "What is visible?"},
                        {"type": "image_url", "image_url": {"url": "data:image/png;base64,iVBORw0KGgo="}}
                    ])
                );
                assert_eq!(answer, "A red square");
            }
        }
        server.abort();
    }

    #[test]
    fn qwen_platforms_bound_each_data_uri_and_the_total_json_body() {
        let endpoint = "https://maas.qianwenaiapi.com/compatible-mode/v1/chat/completions";
        let mut body = json!({"messages": [{"content": [{
            "type": "image_url", "image_url": {"url": ""}
        }]}]});
        let prefix = "data:image/png;base64,";
        body["messages"][0]["content"][0]["image_url"]["url"] =
            json!(format!("{prefix}{}", "A".repeat(20_000_000 - prefix.len())));
        check_request_size(providers::QWEN_AI_PROVIDER, endpoint, &body).unwrap();
        body["messages"][0]["content"][0]["image_url"]["url"] = json!(format!(
            "{prefix}{}",
            "A".repeat(20_000_000 - prefix.len() + 1)
        ));
        let error = check_request_size(providers::QWEN_AI_PROVIDER, endpoint, &body).unwrap_err();
        assert_eq!(error.code, "llm.request_failed");
        assert!(!error.retryable);
        assert!(error.detail.contains("Data URI"));
        for (_, _, host) in providers::QWEN_CLOUD_REGIONS {
            let endpoint = format!("https://{host}/compatible-mode/v1/chat/completions");
            assert!(
                check_request_size(providers::QWEN_CLOUD_PROVIDER, &endpoint, &body)
                    .unwrap_err()
                    .detail
                    .contains("Data URI")
            );
        }
        check_request_size(
            providers::QWEN_AI_PROVIDER,
            "https://maas.qianwenaiapi.com.example/compatible-mode/v1/chat/completions",
            &body,
        )
        .unwrap();

        let mut body = json!({"messages": [{"content": ""}]});
        let overhead = serde_json::to_vec(&body).unwrap().len();
        body["messages"][0]["content"] = json!("a".repeat(64_000_000 - overhead));
        check_request_size(providers::QWEN_AI_PROVIDER, endpoint, &body).unwrap();
        body["messages"][0]["content"] = json!("a".repeat(64_000_000 - overhead + 1));
        let error = check_request_size(providers::QWEN_AI_PROVIDER, endpoint, &body).unwrap_err();
        assert_eq!(error.code, "llm.request_failed");
        assert!(!error.retryable);
        assert!(error.detail.contains("serialized JSON body limit"));
    }

    #[test]
    fn extracts_chat_completions_text() {
        let value = json!({
            "choices": [{"message": {"role": "assistant", "content": " hello "}}]
        });
        assert_eq!(extract_text(&value).as_deref(), Some("hello"));
    }

    #[test]
    fn deepseek_body_disables_thinking_and_bounds_output() {
        let request = LlmRequest {
            model: "deepseek-v4-flash",
            instructions: "Translate",
            input: "hello",
            max_output_tokens: Some(128),
            thinking_enabled: false,
            reasoning_control: None,
        };
        let body = chat_completion_body(&request, OpenAiProtocolBehavior::DeepSeek, true);
        assert_eq!(body.pointer("/thinking/type"), Some(&json!("disabled")));
        assert_eq!(body.get("temperature"), Some(&json!(0)));
        assert_eq!(body.get("max_tokens"), Some(&json!(128)));
        assert_eq!(body.get("stream"), Some(&json!(true)));

        let generic = chat_completion_body(&request, OpenAiProtocolBehavior::Standard, false);
        assert!(generic.get("thinking").is_none());
        assert!(generic.get("temperature").is_none());

        let generic = chat_completion_body(&request, OpenAiProtocolBehavior::Standard, true);
        assert!(generic.get("thinking").is_none());
    }

    #[test]
    fn mimo_body_controls_thinking_and_uses_completion_token_budget() {
        let profile = ApiProfile {
            provider: "mimo".into(),
            enabled_capabilities: vec![providers::CAPABILITY_TEXT_GENERATION.into()],
            ..Default::default()
        };
        let service =
            providers::resolve_profile_capability(&profile, providers::CAPABILITY_TEXT_GENERATION)
                .unwrap();
        let providers::ServiceAdapter::OpenAiChatCompletions { behavior } = service.service.adapter
        else {
            panic!("MiMo must use Chat Completions");
        };
        for enabled in [false, true] {
            let request = LlmRequest {
                model: "mimo-v2.6-flash",
                instructions: "Translate",
                input: "hello",
                max_output_tokens: Some(128),
                thinking_enabled: enabled,
                reasoning_control: None,
            };
            let body = chat_completion_body(&request, behavior, enabled);
            assert_eq!(body["max_completion_tokens"], 128);
            assert!(body.get("max_tokens").is_none());
            assert_eq!(
                body["thinking"]["type"],
                if enabled { "enabled" } else { "disabled" }
            );
            assert_eq!(body["messages"][0]["content"], "Translate");
            assert_eq!(body["stream"], enabled);
            assert!(body.get("temperature").is_none());
            assert!(body.get("reasoning_effort").is_none());
        }

        let unlimited = LlmRequest {
            model: "mimo-v2.6-flash",
            instructions: "Translate",
            input: "hello",
            max_output_tokens: None,
            thinking_enabled: false,
            reasoning_control: None,
        };
        let mimo_unlimited = chat_completion_body(&unlimited, behavior, false);
        assert!(mimo_unlimited.get("max_completion_tokens").is_none());
        assert!(mimo_unlimited.get("max_tokens").is_none());
        let std_unlimited =
            chat_completion_body(&unlimited, OpenAiProtocolBehavior::Standard, false);
        assert!(std_unlimited.get("max_completion_tokens").is_none());
        assert!(std_unlimited.get("max_tokens").is_none());
    }

    #[test]
    fn maps_groq_reasoning_models_without_conflicting_parameters() {
        let request = |model, thinking_enabled| LlmRequest {
            model,
            instructions: "Translate",
            input: "hello",
            max_output_tokens: Some(128),
            thinking_enabled,
            reasoning_control: None,
        };

        let gpt_oss = chat_completion_body(
            &request("openai/gpt-oss-120b", false),
            OpenAiProtocolBehavior::Groq,
            true,
        );
        assert_eq!(gpt_oss.get("include_reasoning"), Some(&json!(false)));
        assert!(gpt_oss.get("reasoning_format").is_none());
        assert!(gpt_oss.get("reasoning_effort").is_none());

        let qwen_disabled = chat_completion_body(
            &request("qwen/qwen3.6-27b", false),
            OpenAiProtocolBehavior::Groq,
            true,
        );
        assert_eq!(
            qwen_disabled.get("reasoning_format"),
            Some(&json!("hidden"))
        );
        assert_eq!(qwen_disabled.get("reasoning_effort"), Some(&json!("none")));
        assert!(qwen_disabled.get("include_reasoning").is_none());

        let qwen_enabled = chat_completion_body(
            &request("qwen/qwen3.6-27b", true),
            OpenAiProtocolBehavior::Groq,
            true,
        );
        assert_eq!(
            qwen_enabled.get("reasoning_effort"),
            Some(&json!("default"))
        );
        let vision_enabled = chat_completion_body(
            &request("qwen/qwen3.8-27b", true),
            OpenAiProtocolBehavior::Groq,
            false,
        );
        assert_eq!(vision_enabled["reasoning_format"], "hidden");
        assert_eq!(vision_enabled["reasoning_effort"], "medium");
        assert!(vision_enabled.get("include_reasoning").is_none());
    }

    #[test]
    fn only_alibaba_hybrid_models_receive_enable_thinking() {
        let request = |model| LlmRequest {
            model,
            instructions: "Translate",
            input: "hello",
            max_output_tokens: Some(128),
            thinking_enabled: false,
            reasoning_control: None,
        };

        let hybrid =
            chat_completion_body(&request("qwen-plus"), OpenAiProtocolBehavior::Alibaba, true);
        assert_eq!(hybrid.get("enable_thinking"), Some(&json!(false)));

        let thinking_only = chat_completion_body(
            &request("deepseek-r1"),
            OpenAiProtocolBehavior::Alibaba,
            true,
        );
        assert!(thinking_only.get("enable_thinking").is_none());

        let custom = chat_completion_body(
            &request("qwen/qwen3.6-27b"),
            OpenAiProtocolBehavior::Standard,
            true,
        );
        assert!(custom.get("enable_thinking").is_none());
        assert!(custom.get("reasoning_format").is_none());
        assert!(custom.get("reasoning_effort").is_none());
    }

    #[test]
    fn alibaba_v41_thinking_toggle_is_sent_in_the_request() {
        for model in [
            "deepseek-v4.1-flash",
            "vanchin/deepseek-v4-flash",
            "vanchin/deepseek-v4.1-flash",
        ] {
            for enabled in [false, true] {
                let body = chat_completion_body(
                    &LlmRequest {
                        model,
                        instructions: "Translate",
                        input: "hello",
                        max_output_tokens: Some(4096),
                        thinking_enabled: enabled,
                        reasoning_control: None,
                    },
                    OpenAiProtocolBehavior::Alibaba,
                    true,
                );
                assert_eq!(
                    body.get("enable_thinking"),
                    Some(&json!(enabled)),
                    "{model}"
                );
            }
        }
    }

    async fn chat_fixture_result(
        body: String,
        streaming: bool,
        behavior: OpenAiProtocolBehavior,
    ) -> Result<String, LlmError> {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = format!("http://{}/chat/completions", listener.local_addr().unwrap());
        let content_type = if streaming {
            "text/event-stream"
        } else {
            "application/json"
        };
        let app = axum::Router::new().route(
            "/chat/completions",
            axum::routing::post(move || async move {
                ([(axum::http::header::CONTENT_TYPE, content_type)], body)
            }),
        );
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let client = crate::http_client_builder()
            .no_proxy()
            .timeout(Duration::from_secs(5))
            .build()
            .unwrap();
        let progress = |_: &str| {};
        let result = generate_standard(
            &client,
            &ApiProfile::default(),
            endpoint,
            "fixture-key",
            LlmRequest {
                model: "deepseek-v4.1-flash",
                instructions: "Translate",
                input: "hello",
                max_output_tokens: Some(128),
                thinking_enabled: true,
                reasoning_control: None,
            },
            "Test provider",
            behavior,
            streaming.then_some(&progress as &LlmProgress),
        )
        .await;
        server.abort();
        result
    }

    #[tokio::test]
    async fn provider_errors_never_accept_partial_output() {
        let error = json!({"code": 429, "message": "Rate limited", "metadata": {"error_type": "rate_limit_exceeded"}});
        for (body, streaming) in [
            (json!({"error": error}).to_string(), false),
            (json!({"choices": [{"message": {"content": "Partial"}, "finish_reason": "error", "error": error}]}).to_string(), false),
            (format!("data: {}\n\ndata: {}\n\ndata: [DONE]\n\n", json!({"choices": [{"delta": {"content": "Partial"}}]}), json!({"error": error, "choices": [{"delta": {}, "finish_reason": "error"}]})), true),
        ] {
            let failure = chat_fixture_result(body, streaming, OpenAiProtocolBehavior::Standard).await.unwrap_err();
            assert_eq!(failure.code, "llm.rate_limited");
            assert!(failure.retryable);
        }
    }

    #[tokio::test]
    async fn interrupted_streams_do_not_accept_partial_output() {
        let body = "data: {\"choices\":[{\"delta\":{\"content\":\"Partial\"}}]}\n\n";
        let error = chat_fixture_result(body.into(), true, OpenAiProtocolBehavior::Standard)
            .await
            .unwrap_err();
        assert_eq!(error.code, "llm.provider_unavailable");
    }

    #[tokio::test]
    async fn multiline_events_and_heartbeat_preserve_text() {
        let body = ": OPENROUTER PROCESSING\r\n\r\ndata: {\"choices\":\r\ndata: [{\"delta\":{\"content\":\"Hello\"}}]}\r\n\r\ndata: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\r\n\r\ndata: [DONE]\r\n\r\n";
        assert_eq!(
            chat_fixture_result(body.into(), true, OpenAiProtocolBehavior::Standard)
                .await
                .unwrap(),
            "Hello"
        );
    }

    #[tokio::test]
    async fn terminal_stop_and_trailing_usage_complete_without_done_marker() {
        let body = "data: {\"choices\":[{\"delta\":{\"content\":\"你好\"}}]}\n\ndata: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\ndata: {\"choices\":[],\"usage\":{\"completion_tokens\":2}}\n\n";
        assert_eq!(
            chat_fixture_result(body.into(), true, OpenAiProtocolBehavior::Standard)
                .await
                .unwrap(),
            "你好"
        );
    }

    #[test]
    fn failed_finish_reasons_without_error_objects_are_rejected() {
        for reason in ["error", "content_filter"] {
            assert!(
                check_completion_status(&json!({"choices": [{"finish_reason": reason}]}), "Test")
                    .is_err()
            );
        }
    }

    #[tokio::test]
    async fn mimo_streaming_returns_only_visible_text() {
        let body = concat!(
            "data: {\"choices\":[{\"delta\":{\"reasoning_content\":\"private\"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"Hello\"}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n",
            "data: [DONE]\n\n"
        );
        assert_eq!(
            chat_fixture_result(body.into(), true, OpenAiProtocolBehavior::Mimo)
                .await
                .unwrap(),
            "Hello"
        );
    }

    #[tokio::test]
    async fn truncated_json_reports_output_exhaustion_for_every_chat_behavior() {
        for behavior in [
            OpenAiProtocolBehavior::Standard,
            OpenAiProtocolBehavior::Alibaba,
            OpenAiProtocolBehavior::DeepSeek,
            OpenAiProtocolBehavior::Groq,
            OpenAiProtocolBehavior::Mimo,
        ] {
            for content in ["", "Partial translation"] {
                let body = json!({ "choices": [{
                    "finish_reason": "length",
                    "message": { "content": content, "reasoning_content": "Private reasoning" }
                }] })
                .to_string();
                let error = chat_fixture_result(body, false, behavior)
                    .await
                    .unwrap_err();
                assert_eq!(error.code, "llm.request_failed");
                assert!(error.detail.contains("finish_reason=length"));
                assert!(!error.retryable);
                assert!(!error.detail.contains("Private reasoning"));
            }
            let body = json!({ "choices": [{
                "finish_reason": "stop", "message": { "content": "Hello" }
            }] })
            .to_string();
            assert_eq!(
                chat_fixture_result(body, false, behavior).await.unwrap(),
                "Hello"
            );
        }
    }

    #[tokio::test]
    async fn truncated_sse_reports_output_exhaustion_for_every_chat_behavior() {
        for behavior in [
            OpenAiProtocolBehavior::Standard,
            OpenAiProtocolBehavior::Alibaba,
            OpenAiProtocolBehavior::DeepSeek,
            OpenAiProtocolBehavior::Groq,
            OpenAiProtocolBehavior::Mimo,
        ] {
            for content in ["", "Partial translation"] {
                let body = format!(
                    "data: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
                    json!({ "choices": [{ "delta": { "content": content, "reasoning_content": "Private reasoning" } }] }),
                    json!({ "choices": [{ "delta": {}, "finish_reason": "length" }] }),
                );
                let error = chat_fixture_result(body, true, behavior).await.unwrap_err();
                assert_eq!(error.code, "llm.request_failed");
                assert!(error.detail.contains("finish_reason=length"));
                assert!(!error.retryable);
            }
            let body = "data: {\"choices\":[{\"delta\":{\"content\":\"Hello\"}}]}\n\ndata: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n";
            assert_eq!(
                chat_fixture_result(body.into(), true, behavior)
                    .await
                    .unwrap(),
                "Hello"
            );
        }
    }

    #[tokio::test]
    async fn rejects_length_in_the_last_sse_line_without_a_newline() {
        let response = tokio_tungstenite::tungstenite::http::Response::builder()
            .header("content-type", "text/event-stream")
            .body(concat!(
                "data: {\"choices\":[{\"delta\":{\"content\":\"Partial\"}}]}\n\n",
                "data: {\"choices\":[{\"finish_reason\":\"length\",\"delta\":{}}]}"
            ))
            .unwrap()
            .into();
        let error = stream_chat_completion(
            response,
            &|_| {},
            "Test",
            OpenAiProtocolBehavior::Standard,
            "test-model",
            Duration::from_secs(5),
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "llm.request_failed");
        assert!(error.detail.contains("finish_reason=length"));
        assert!(!error.retryable);
    }

    #[test]
    fn checks_length_in_all_choices() {
        let error = check_completion_status(
            &json!({"choices": [
                {"finish_reason": "stop"}, {"finish_reason": "length"}
            ]}),
            "Test",
        )
        .unwrap_err();
        assert!(error.detail.contains("finish_reason=length"));
        assert!(!error.retryable);
    }

    #[test]
    fn accumulates_streamed_content() {
        let captured = Arc::new(Mutex::new(String::new()));
        let progress_target = Arc::clone(&captured);
        let progress = move |text: &str| {
            *progress_target.lock().unwrap() = text.to_owned();
        };
        let mut output = String::new();
        assert!(
            !process_sse_line(
                br#"data: {"choices":[{"delta":{"content":"\u4f60"}}]}"#,
                &mut output,
                None,
                &progress,
                "DeepSeek",
                "deepseek-v4-flash",
                &mut false,
            )
            .unwrap()
        );
        assert!(
            !process_sse_line(
                br#"data: {"choices":[{"delta":{"content":"\u597d"}}]}"#,
                &mut output,
                None,
                &progress,
                "DeepSeek",
                "deepseek-v4-flash",
                &mut false,
            )
            .unwrap()
        );
        assert_eq!(output, "你好");
        assert_eq!(*captured.lock().unwrap(), "你好");
        assert!(
            process_sse_line(
                b"data: [DONE]\n",
                &mut output,
                None,
                &progress,
                "DeepSeek",
                "deepseek-v4-flash",
                &mut false,
            )
            .unwrap()
        );
    }

    #[test]
    fn filters_streamed_inline_reasoning_before_progress() {
        let snapshots = Arc::new(Mutex::new(Vec::new()));
        let progress_target = Arc::clone(&snapshots);
        let progress = move |text: &str| {
            progress_target.lock().unwrap().push(text.to_owned());
        };
        let mut filter = InlineReasoningFilter::default();
        let mut output = String::new();

        for content in [
            "<thi",
            "nk>private",
            " reasoning</thi",
            "nk>Visible",
            " answer",
        ] {
            let line = format!(
                "data: {{\"choices\":[{{\"delta\":{{\"content\":{}}}}}]}}",
                serde_json::to_string(content).unwrap()
            );
            process_sse_line(
                line.as_bytes(),
                &mut output,
                Some(&mut filter),
                &progress,
                "Groq",
                "qwen/qwen3.6-27b",
                &mut false,
            )
            .unwrap();
        }

        assert_eq!(output, "Visible answer");
        assert_eq!(*snapshots.lock().unwrap(), ["Visible", "Visible answer"]);
    }

    #[test]
    fn builds_chat_and_model_endpoints() {
        let mut profile = ApiProfile {
            provider: OPENAI_COMPATIBLE_PROVIDER.into(),
            base_url: Some("https://api.deepseek.com/v1/".into()),
            ..ApiProfile::default()
        };
        assert_eq!(
            chat_completions_url(&profile).unwrap(),
            "https://api.deepseek.com/v1/chat/completions"
        );
        assert_eq!(
            models_url(&profile).unwrap(),
            "https://api.deepseek.com/v1/models"
        );
        profile.base_url = Some("https://example.com/v1/chat/completions".into());
        assert_eq!(
            models_url(&profile).unwrap(),
            "https://example.com/v1/models"
        );
    }

    #[test]
    fn builds_groq_chat_and_model_endpoints() {
        let profile = ApiProfile {
            provider: GROQ_PROVIDER.into(),
            ..ApiProfile::default()
        };

        assert_eq!(
            chat_completions_url(&profile).unwrap(),
            "https://api.groq.com/openai/v1/chat/completions"
        );
        assert_eq!(
            models_url(&profile).unwrap(),
            "https://api.groq.com/openai/v1/models"
        );
    }

    #[tokio::test]
    async fn no_auth_profile_sends_custom_headers_without_authorization() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut request = vec![0; 4096];
            let read = stream.read(&mut request).await.unwrap();
            stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 23\r\nConnection: close\r\n\r\n{\"data\":[{\"id\":\"one\"}]}")
                .await
                .unwrap();
            String::from_utf8_lossy(&request[..read]).to_string()
        });
        let profile = ApiProfile {
            provider: OPENAI_COMPATIBLE_PROVIDER.into(),
            base_url: Some(format!("http://{address}/v1")),
            auth_mode: ApiAuthMode::None,
            is_local: true,
            headers: vec![HttpHeaderConfig {
                name: "X-Test-Client".into(),
                value: "VRCS".into(),
            }],
            ..ApiProfile::default()
        };
        let models = list_models(&crate::http_client(), &profile, "")
            .await
            .unwrap();
        let request = server.await.unwrap().to_ascii_lowercase();
        assert_eq!(models, ["one"]);
        assert!(request.contains("x-test-client: vrcs"));
        assert!(!request.contains("authorization:"));
    }

    #[tokio::test]
    async fn index_translate_sends_waf_user_agent_disables_thinking_and_strips_think_tags() {
        use axum::{
            Json, Router,
            body::Body,
            http::HeaderMap,
            response::Response,
            routing::{get, post},
        };
        let captured = Arc::new(Mutex::new(Vec::<(Option<String>, bool, Value)>::new()));
        let captured_post = Arc::clone(&captured);
        let models_ua = Arc::new(Mutex::new(None::<String>));
        let models_ua_get = Arc::clone(&models_ua);
        let app = Router::new()
            .route(
                "/models",
                get(move |headers: HeaderMap| {
                    let models_ua_get = Arc::clone(&models_ua_get);
                    async move {
                        *models_ua_get.lock().unwrap() = headers
                            .get(header::USER_AGENT)
                            .and_then(|v| v.to_str().ok())
                            .map(str::to_owned);
                        assert!(!headers.contains_key(header::AUTHORIZATION));
                        Json(json!({
                            "data": [{
                                "id": "Index-Translate-35B-A3B",
                                "input_modalities": ["text", "image"],
                                "output_modalities": ["text"],
                                "context_length": 24576,
                                "max_output_tokens": 4096
                            }]
                        }))
                    }
                }),
            )
            .route(
                "/chat/completions",
                post(move |headers: HeaderMap, Json(body): Json<Value>| {
                    let captured_post = Arc::clone(&captured_post);
                    async move {
                        let ua = headers
                            .get(header::USER_AGENT)
                            .and_then(|v| v.to_str().ok())
                            .map(str::to_owned);
                        let has_auth = headers.contains_key(header::AUTHORIZATION);
                        let stream = body["stream"].as_bool().unwrap_or(false);
                        captured_post.lock().unwrap().push((ua, has_auth, body));
                        if stream {
                            let sse = "data: {\"choices\":[{\"delta\":{\"content\":\"<think>hidden</think>Hello\"}}]}\n\n\
                                       data: {\"choices\":[{\"delta\":{\"content\":\" world\"},\"finish_reason\":\"stop\"}]}\n\n\
                                       data: [DONE]\n\n";
                            Response::builder()
                                .header("content-type", "text/event-stream")
                                .body(Body::from(sse))
                                .unwrap()
                        } else {
                            Response::builder()
                                .header("content-type", "application/json")
                                .body(Body::from(
                                    json!({
                                        "choices": [{
                                            "finish_reason": "stop",
                                            "message": {"content": "orphan reasoning</think>Hello world"}
                                        }]
                                    })
                                    .to_string(),
                                ))
                                .unwrap()
                        }
                    }
                }),
            );
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let http = crate::http_client_builder().no_proxy().build().unwrap();
        let profile = ApiProfile {
            provider: providers::INDEX_TRANSLATE_PROVIDER.into(),
            auth_mode: ApiAuthMode::None,
            ..ApiProfile::default()
        };

        let catalog = super::super::http::list_model_catalog(
            apply_profile_request(http.get(format!("{origin}/models")), &profile, "").unwrap(),
            &profile.provider,
        )
        .await
        .unwrap();
        assert_eq!(
            models_ua.lock().unwrap().as_deref(),
            Some("Index-Translate-Client/1.0")
        );
        assert_eq!(catalog.models, ["Index-Translate-35B-A3B"]);
        assert_eq!(
            catalog.model_details["Index-Translate-35B-A3B"].max_output_tokens,
            Some(4096)
        );

        let request = LlmRequest {
            model: "Index-Translate-35B-A3B",
            instructions: "Translate",
            input: "你好",
            max_output_tokens: None,
            thinking_enabled: false,
            reasoning_control: None,
        };
        let endpoint = format!("{origin}/chat/completions");
        let non_stream = generate_chat_completion(
            &http,
            endpoint.clone(),
            "",
            request.clone(),
            "Index-Translate",
            OpenAiProtocolBehavior::IndexTranslate,
            &profile,
            None,
            None,
            None,
        )
        .await
        .unwrap();
        assert_eq!(non_stream, "Hello world");

        let progress = |_: &str| {};
        let streamed = generate_chat_completion(
            &http,
            endpoint,
            "",
            request,
            "Index-Translate",
            OpenAiProtocolBehavior::IndexTranslate,
            &profile,
            Some(&progress),
            None,
            None,
        )
        .await
        .unwrap();
        assert_eq!(streamed, "Hello world");
        server.abort();

        let requests = captured.lock().unwrap();
        assert_eq!(requests.len(), 2);
        for (ua, has_auth, body) in requests.iter() {
            assert_eq!(ua.as_deref(), Some("Index-Translate-Client/1.0"));
            assert!(!has_auth);
            assert_eq!(body["chat_template_kwargs"]["enable_thinking"], false);
            assert_eq!(body["temperature"], 0.0);
        }
    }

    #[tokio::test]
    async fn empty_instructions_omit_system_message_and_apply_sampling_overrides() {
        use axum::{Json, Router, routing::post};
        let captured = Arc::new(Mutex::new(Vec::<Value>::new()));
        let captured_post = Arc::clone(&captured);
        let app = Router::new().route(
            "/chat/completions",
            post(move |Json(body): Json<Value>| {
                let captured_post = Arc::clone(&captured_post);
                async move {
                    captured_post.lock().unwrap().push(body);
                    Json(json!({
                        "choices": [{
                            "finish_reason": "stop",
                            "message": {"content": "안녕하세요"}
                        }]
                    }))
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let http = crate::http_client_builder().no_proxy().build().unwrap();
        let profile = ApiProfile {
            provider: providers::OPENAI_COMPATIBLE_PROVIDER.into(),
            base_url: Some(origin),
            auth_mode: ApiAuthMode::None,
            is_local: true,
            ..ApiProfile::default()
        };
        let request = LlmRequest {
            model: "hy-mt",
            instructions: "   ",
            input: "Translate the following segment into Korean, without additional explanation.\nHello",
            max_output_tokens: None,
            thinking_enabled: false,
            reasoning_control: None,
        };
        let out = generate_with_sampling(
            &http,
            &profile,
            "",
            request,
            "Local llama.cpp",
            OpenAiProtocolBehavior::LlamaCpp,
            None,
            Some(SamplingOverrides::hunyuan_mt()),
            None,
        )
        .await
        .unwrap();
        server.abort();
        assert_eq!(out, "안녕하세요");
        let body = captured.lock().unwrap().pop().unwrap();
        let messages = body["messages"].as_array().unwrap();
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0]["role"], "user");
        assert_eq!(body["temperature"], 0.7);
        assert_eq!(body["top_p"], 0.6);
        assert_eq!(body["top_k"], 20);
        assert_eq!(body["repeat_penalty"], 1.05);
    }

    #[tokio::test]
    async fn openai_compatible_profile_honors_explicit_thinking_mode_setting() {
        use axum::{Json, Router, routing::post};

        let base_profile = ApiProfile {
            provider: OPENAI_COMPATIBLE_PROVIDER.into(),
            enabled_capabilities: vec![providers::CAPABILITY_TEXT_GENERATION.into()],
            auth_mode: ApiAuthMode::None,
            is_local: true,
            ..ApiProfile::default()
        };
        let resolved = providers::resolve_profile_capability(
            &base_profile,
            providers::CAPABILITY_TEXT_GENERATION,
        )
        .unwrap();
        let providers::ServiceAdapter::OpenAiChatCompletions { behavior } =
            resolved.service.adapter
        else {
            panic!("openai_compatible must use OpenAiChatCompletions");
        };
        assert_eq!(behavior, OpenAiProtocolBehavior::Standard);

        let captured = Arc::new(Mutex::new(Vec::<Value>::new()));
        let captured_post = Arc::clone(&captured);
        let app = Router::new().route(
            "/v1/chat/completions",
            post(move |Json(body): Json<Value>| {
                let captured_post = Arc::clone(&captured_post);
                async move {
                    captured_post.lock().unwrap().push(body);
                    Json(json!({
                        "choices": [{
                            "finish_reason": "stop",
                            "message": {"content": "OK"}
                        }]
                    }))
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let http = crate::http_client_builder().no_proxy().build().unwrap();
        for (thinking_mode, thinking_enabled) in [
            (None, false),
            (Some("default"), false),
            (Some("disabled"), true),
            (Some("enabled"), false),
        ] {
            let profile = ApiProfile {
                base_url: Some(format!("http://{address}/v1")),
                thinking_mode: thinking_mode.map(str::to_owned),
                ..base_profile.clone()
            };
            let output = generate(
                &http,
                &profile,
                "",
                LlmRequest {
                    model: "workbuddy/fast-model",
                    instructions: "Translate",
                    input: "hello",
                    max_output_tokens: Some(128),
                    thinking_enabled,
                    reasoning_control: None,
                },
                "Custom OpenAI Compatible",
                behavior,
                None,
                None,
            )
            .await
            .unwrap();
            assert_eq!(output, "OK");
        }
        server.abort();

        let requests = captured.lock().unwrap();
        assert_eq!(requests.len(), 4);
        assert!(requests[0].get("reasoning_effort").is_none());
        assert!(requests[1].get("reasoning_effort").is_none());
        assert_eq!(requests[2]["reasoning_effort"], "none");
        assert_eq!(requests[3]["reasoning_effort"], "medium");
        for req in requests.iter() {
            assert!(req.get("thinking").is_none());
            assert!(req.get("enable_thinking").is_none());
            assert!(req.get("chat_template_kwargs").is_none());
        }
    }

    #[tokio::test]
    async fn ollama_profile_honors_thinking_mode_root_url_and_strips_inline_think_tags() {
        use axum::{Json, Router, routing::post};

        let base_profile = ApiProfile {
            provider: providers::OLLAMA_PROVIDER.into(),
            enabled_capabilities: vec![providers::CAPABILITY_TEXT_GENERATION.into()],
            auth_mode: ApiAuthMode::None,
            is_local: true,
            ..ApiProfile::default()
        };
        let resolved = providers::resolve_profile_capability(
            &base_profile,
            providers::CAPABILITY_TEXT_GENERATION,
        )
        .unwrap();
        let providers::ServiceAdapter::OpenAiChatCompletions { behavior } =
            resolved.service.adapter
        else {
            panic!("ollama must use OpenAiChatCompletions");
        };
        assert_eq!(behavior, OpenAiProtocolBehavior::Ollama);

        let captured = Arc::new(Mutex::new(Vec::<Value>::new()));
        let captured_post = Arc::clone(&captured);
        let app = Router::new().route(
            "/v1/chat/completions",
            post(move |Json(body): Json<Value>| {
                let captured_post = Arc::clone(&captured_post);
                async move {
                    captured_post.lock().unwrap().push(body);
                    Json(json!({
                        "choices": [{
                            "finish_reason": "stop",
                            "message": {"content": "<think>internal reasoning</think>OK"}
                        }]
                    }))
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let http = crate::http_client_builder().no_proxy().build().unwrap();
        for (thinking_mode, thinking_enabled) in [
            (None, false),
            (Some("default"), false),
            (Some("disabled"), true),
            (Some("enabled"), false),
        ] {
            let profile = ApiProfile {
                // Deliberately omit /v1 to verify root Ollama URL normalization.
                base_url: Some(format!("http://{address}")),
                thinking_mode: thinking_mode.map(str::to_owned),
                ..base_profile.clone()
            };
            let output = generate(
                &http,
                &profile,
                "",
                LlmRequest {
                    model: "qwen3:8b",
                    instructions: "Translate",
                    input: "hello",
                    max_output_tokens: Some(128),
                    thinking_enabled,
                    reasoning_control: None,
                },
                "Ollama",
                behavior,
                None,
                None,
            )
            .await
            .unwrap();
            assert_eq!(output, "OK");
        }
        server.abort();

        let requests = captured.lock().unwrap();
        assert_eq!(requests.len(), 4);
        assert!(requests[0].get("reasoning_effort").is_none());
        assert!(requests[1].get("reasoning_effort").is_none());
        assert_eq!(requests[2]["reasoning_effort"], "none");
        assert_eq!(requests[3]["reasoning_effort"], "medium");
    }

    #[tokio::test]
    async fn active_sse_stream_exceeding_total_profile_timeout_completes() {
        use axum::{Router, body::Body, response::Response, routing::post};

        let app = Router::new().route(
            "/v1/chat/completions",
            post(|| async {
                let (tx, rx) = tokio::sync::mpsc::channel::<Result<String, std::io::Error>>(8);
                tokio::spawn(async move {
                    let chunks = [
                        "data: {\"choices\":[{\"delta\":{\"content\":\"Hel\"}}]}\n\n",
                        "data: {\"choices\":[{\"delta\":{\"content\":\"lo\"}}]}\n\n",
                        "data: {\"choices\":[{\"delta\":{\"content\":\" wo\"}}]}\n\n",
                        "data: {\"choices\":[{\"delta\":{\"content\":\"rld\"}}]}\n\n",
                        "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n",
                    ];
                    for chunk in chunks {
                        tokio::time::sleep(Duration::from_millis(70)).await;
                        if tx.send(Ok(chunk.to_owned())).await.is_err() {
                            break;
                        }
                    }
                });
                let stream = futures_util::stream::unfold(rx, |mut rx| async move {
                    rx.recv().await.map(|item| (item, rx))
                });
                Response::builder()
                    .header("content-type", "text/event-stream")
                    .body(Body::from_stream(stream))
                    .unwrap()
            }),
        );
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let profile = ApiProfile {
            provider: OPENAI_COMPATIBLE_PROVIDER.into(),
            base_url: Some(format!("http://{address}/v1")),
            auth_mode: ApiAuthMode::None,
            is_local: true,
            timeout_ms: 200,
            ..ApiProfile::default()
        };
        let http = crate::http_client_builder().no_proxy().build().unwrap();
        let request = LlmRequest {
            model: "workbuddy/fast-model",
            instructions: "Reply",
            input: "hi",
            max_output_tokens: Some(128),
            thinking_enabled: false,
            reasoning_control: None,
        };

        let snapshots = Arc::new(Mutex::new(Vec::new()));
        let progress_target = Arc::clone(&snapshots);
        let progress = move |text: &str| {
            progress_target.lock().unwrap().push(text.to_owned());
        };
        let output = generate(
            &http,
            &profile,
            "",
            request.clone(),
            "Custom OpenAI Compatible",
            OpenAiProtocolBehavior::Standard,
            None,
            Some(&progress),
        )
        .await
        .unwrap();
        assert_eq!(output, "Hello world");
        assert_eq!(
            *snapshots.lock().unwrap(),
            ["Hel", "Hello", "Hello wo", "Hello world"]
        );

        let streamed = test_streaming(
            &http,
            &profile,
            "",
            request,
            "Custom OpenAI Compatible",
            OpenAiProtocolBehavior::Standard,
            None,
            &|_| {},
        )
        .await
        .unwrap();
        assert_eq!(streamed, "Hello world");
        server.abort();
    }

    #[tokio::test]
    async fn streaming_request_times_out_on_stalled_headers_and_stalled_chunks() {
        use axum::{Router, body::Body, response::Response, routing::post};

        let app = Router::new()
            .route(
                "/stall-headers/chat/completions",
                post(|| async {
                    tokio::time::sleep(Duration::from_millis(400)).await;
                    Response::builder()
                        .header("content-type", "text/event-stream")
                        .body(Body::from(
                            "data: {\"choices\":[{\"delta\":{\"content\":\"late\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n",
                        ))
                        .unwrap()
                }),
            )
            .route(
                "/stall-chunk/chat/completions",
                post(|| async {
                    let (tx, rx) =
                        tokio::sync::mpsc::channel::<Result<String, std::io::Error>>(4);
                    tokio::spawn(async move {
                        let _ = tx
                            .send(Ok(
                                "data: {\"choices\":[{\"delta\":{\"content\":\"first\"}}]}\n\n"
                                    .to_owned(),
                            ))
                            .await;
                        tokio::time::sleep(Duration::from_millis(400)).await;
                        let _ = tx
                            .send(Ok(
                                "data: {\"choices\":[{\"delta\":{\"content\":\"second\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n"
                                    .to_owned(),
                            ))
                            .await;
                    });
                    let stream = futures_util::stream::unfold(rx, |mut rx| async move {
                        rx.recv().await.map(|item| (item, rx))
                    });
                    Response::builder()
                        .header("content-type", "text/event-stream")
                        .body(Body::from_stream(stream))
                        .unwrap()
                }),
            );
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let http = crate::http_client_builder().no_proxy().build().unwrap();
        let request = LlmRequest {
            model: "workbuddy/fast-model",
            instructions: "Reply",
            input: "hi",
            max_output_tokens: Some(128),
            thinking_enabled: false,
            reasoning_control: None,
        };

        for path in ["stall-headers", "stall-chunk"] {
            let profile = ApiProfile {
                provider: OPENAI_COMPATIBLE_PROVIDER.into(),
                base_url: Some(format!("http://{address}/{path}")),
                auth_mode: ApiAuthMode::None,
                is_local: true,
                timeout_ms: 120,
                ..ApiProfile::default()
            };
            let progress = |_: &str| {};
            let err = generate(
                &http,
                &profile,
                "",
                request.clone(),
                "Custom OpenAI Compatible",
                OpenAiProtocolBehavior::Standard,
                None,
                Some(&progress),
            )
            .await
            .unwrap_err();
            assert_eq!(err.code, "llm.timeout", "{path}");
            assert!(err.retryable, "{path}");

            let err = test_streaming(
                &http,
                &profile,
                "",
                request.clone(),
                "Custom OpenAI Compatible",
                OpenAiProtocolBehavior::Standard,
                None,
                &progress,
            )
            .await
            .unwrap_err();
            assert_eq!(err.code, "llm.timeout", "{path}");
            assert!(err.retryable, "{path}");
        }
        server.abort();
    }

    #[tokio::test]
    async fn non_streaming_request_enforces_total_profile_timeout() {
        use axum::{Router, body::Body, response::Response, routing::post};

        let app = Router::new().route(
            "/v1/chat/completions",
            post(|| async {
                let (tx, rx) = tokio::sync::mpsc::channel::<Result<String, std::io::Error>>(8);
                tokio::spawn(async move {
                    let parts = [
                        "{\"choices\":[{\"finish_reason\":\"stop\",",
                        "\"message\":{\"content\":\"",
                        "slow",
                        " response",
                        "\"}}]}",
                    ];
                    for part in parts {
                        tokio::time::sleep(Duration::from_millis(70)).await;
                        if tx.send(Ok(part.to_owned())).await.is_err() {
                            break;
                        }
                    }
                });
                let stream = futures_util::stream::unfold(rx, |mut rx| async move {
                    rx.recv().await.map(|item| (item, rx))
                });
                Response::builder()
                    .header("content-type", "application/json")
                    .body(Body::from_stream(stream))
                    .unwrap()
            }),
        );
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let profile = ApiProfile {
            provider: OPENAI_COMPATIBLE_PROVIDER.into(),
            base_url: Some(format!("http://{address}/v1")),
            auth_mode: ApiAuthMode::None,
            is_local: true,
            timeout_ms: 200,
            ..ApiProfile::default()
        };
        let http = crate::http_client_builder().no_proxy().build().unwrap();
        let err = generate(
            &http,
            &profile,
            "",
            LlmRequest {
                model: "workbuddy/fast-model",
                instructions: "Reply",
                input: "hi",
                max_output_tokens: Some(128),
                thinking_enabled: false,
                reasoning_control: None,
            },
            "Custom OpenAI Compatible",
            OpenAiProtocolBehavior::Standard,
            None,
            None,
        )
        .await
        .unwrap_err();
        server.abort();
        assert_eq!(err.code, "llm.timeout");
        assert!(err.retryable);
    }

    #[test]
    fn explicit_cache_control_gates_on_openrouter_anthropic_and_token_floor() {
        let openrouter = ApiProfile {
            provider: OPENROUTER_PROVIDER.into(),
            ..ApiProfile::default()
        };
        let custom = ApiProfile {
            provider: OPENAI_COMPATIBLE_PROVIDER.into(),
            ..ApiProfile::default()
        };

        // Short prefix below 1,024 tokens keeps plain string content.
        let short_req = LlmRequest {
            model: "anthropic/claude-sonnet-4-5",
            instructions: "Static rules.\n\nDynamic history.",
            input: "Hello",
            max_output_tokens: None,
            thinking_enabled: false,
            reasoning_control: None,
        };
        let mut short_body =
            chat_completion_body(&short_req, OpenAiProtocolBehavior::Standard, false);
        apply_explicit_cache_control(
            &mut short_body,
            &openrouter,
            &short_req,
            LlmCacheHints {
                static_prefix_len: "Static rules.".len(),
                prompt_cache_key: None,
            },
        );
        assert!(short_body["messages"][0]["content"].is_string());

        // Long static prefix >= 1,024 tokens splits into cached static block + dynamic tail block.
        let static_prefix = "あ".repeat(1_200);
        let full_instructions = format!("{static_prefix}\n\nRecent line");
        let long_req = LlmRequest {
            model: "anthropic/claude-sonnet-4-5",
            instructions: &full_instructions,
            input: "Hello",
            max_output_tokens: None,
            thinking_enabled: false,
            reasoning_control: None,
        };
        let mut or_body = chat_completion_body(&long_req, OpenAiProtocolBehavior::Standard, true);
        apply_explicit_cache_control(
            &mut or_body,
            &openrouter,
            &long_req,
            LlmCacheHints {
                static_prefix_len: static_prefix.len(),
                prompt_cache_key: None,
            },
        );
        apply_streaming_usage_options(
            &mut or_body,
            &openrouter,
            OpenAiProtocolBehavior::Standard,
            true,
        );
        let blocks = or_body["messages"][0]["content"].as_array().unwrap();
        assert_eq!(blocks.len(), 2);
        assert_eq!(blocks[0]["text"], static_prefix);
        assert_eq!(blocks[0]["cache_control"], json!({ "type": "ephemeral" }));
        assert_eq!(blocks[1]["text"], "Recent line");
        assert!(blocks[1].get("cache_control").is_none());
        assert_eq!(or_body["stream_options"], json!({ "include_usage": true }));

        // Generic openai_compatible endpoints keep plain string content and no unsolicited stream_options.
        let mut custom_body =
            chat_completion_body(&long_req, OpenAiProtocolBehavior::Standard, true);
        apply_explicit_cache_control(
            &mut custom_body,
            &custom,
            &long_req,
            LlmCacheHints {
                static_prefix_len: static_prefix.len(),
                prompt_cache_key: None,
            },
        );
        apply_streaming_usage_options(
            &mut custom_body,
            &custom,
            OpenAiProtocolBehavior::Standard,
            true,
        );
        assert!(custom_body["messages"][0]["content"].is_string());
        assert!(custom_body.get("stream_options").is_none());
    }
}
