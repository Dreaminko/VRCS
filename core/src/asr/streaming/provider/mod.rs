mod fun_asr;
mod gemini;
mod gemini_live_translate;
mod live_translation;
mod openai;
mod openai_live_translate;
mod question_source;
mod qwen;
mod qwen_live_translate;

#[cfg(test)]
mod continuous_live_test;

use std::collections::HashMap;

use serde_json::Value;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::http::Request;

use crate::config::{ApiProfile, AsrConfig, RecognitionServiceSettings};
use crate::providers::{self, RecognitionTransport, ServiceAdapter};

use super::CloudEvent;

pub(super) const MAX_ACTIVE_TRANSCRIPTS: usize = 32;
pub(super) const MAX_TRANSCRIPT_BYTES: usize = 64 * 1024;

#[derive(Default)]
enum ModeState {
    #[default]
    None,
    OpenAiLiveTranslate(Box<live_translation::State>),
    GeminiLiveTranslate(Box<gemini_live_translate::State>),
    QwenLiveTranslate(Box<qwen_live_translate::State>),
    QuestionSource(Box<question_source::State>),
}

#[derive(Default)]
pub(super) struct NormalizationState {
    pub(super) transcripts: HashMap<String, String>,
    fallback_id: Option<String>,
    snapshot_id: Option<String>,
    mode: ModeState,
}

impl NormalizationState {
    fn openai_translation(&mut self) -> &mut live_translation::State {
        if !matches!(self.mode, ModeState::OpenAiLiveTranslate(_)) {
            self.mode = ModeState::OpenAiLiveTranslate(Default::default());
        }
        let ModeState::OpenAiLiveTranslate(state) = &mut self.mode else {
            unreachable!()
        };
        state
    }

    fn gemini_translation(&mut self) -> &mut gemini_live_translate::State {
        if !matches!(self.mode, ModeState::GeminiLiveTranslate(_)) {
            self.mode = ModeState::GeminiLiveTranslate(Default::default());
        }
        let ModeState::GeminiLiveTranslate(state) = &mut self.mode else {
            unreachable!()
        };
        state
    }

    fn qwen_translation(&mut self) -> &mut qwen_live_translate::State {
        if !matches!(self.mode, ModeState::QwenLiveTranslate(_)) {
            self.mode = ModeState::QwenLiveTranslate(Default::default());
        }
        let ModeState::QwenLiveTranslate(state) = &mut self.mode else {
            unreachable!()
        };
        state
    }

    fn question_source(&mut self) -> &mut question_source::State {
        if !matches!(self.mode, ModeState::QuestionSource(_)) {
            self.mode = ModeState::QuestionSource(Default::default());
        }
        let ModeState::QuestionSource(state) = &mut self.mode else {
            unreachable!()
        };
        state
    }

    pub(super) fn live_source_len(&self) -> usize {
        match &self.mode {
            ModeState::None => 0,
            ModeState::OpenAiLiveTranslate(state) => state.source_len(),
            ModeState::GeminiLiveTranslate(state) => state.source_len(),
            ModeState::QwenLiveTranslate(state) => state.source_len(),
            ModeState::QuestionSource(state) => state.source_len(),
        }
    }

    pub(super) fn live_activity_count(&self) -> u64 {
        match &self.mode {
            ModeState::GeminiLiveTranslate(state) => {
                state.activity_count() + state.source_len() as u64
            }
            _ => self.live_source_len() as u64,
        }
    }

    fn delta_id(&mut self, value: &Value) -> String {
        explicit_utterance_id(value).unwrap_or_else(|| self.fallback_id())
    }

    fn snapshot_id(&mut self, value: &Value) -> String {
        if let Some(id) = explicit_utterance_id(value) {
            self.snapshot_id = Some(id.clone());
            return id;
        }
        if let Some(id) = &self.snapshot_id {
            return id.clone();
        }
        self.fallback_id()
    }

    fn remember_snapshot(&mut self, id: &str) {
        self.snapshot_id = Some(id.to_owned());
    }

    fn final_id(&mut self, value: &Value) -> String {
        if let Some(id) = explicit_utterance_id(value) {
            return id;
        }
        if let Some(id) = &self.fallback_id {
            return id.clone();
        }
        if let Some(id) = &self.snapshot_id {
            return id.clone();
        }
        if self.transcripts.len() == 1 {
            return self
                .transcripts
                .keys()
                .next()
                .cloned()
                .expect("one transcript");
        }
        self.fallback_id()
    }

    fn fail(&mut self, value: &Value) -> Option<String> {
        let id = explicit_utterance_id(value)
            .or_else(|| self.fallback_id.clone())
            .or_else(|| self.snapshot_id.clone())
            .or_else(|| {
                (self.transcripts.len() == 1)
                    .then(|| self.transcripts.keys().next().cloned())
                    .flatten()
            });
        if let Some(id) = &id {
            self.complete(id);
        } else {
            self.transcripts.clear();
            self.fallback_id = None;
            self.snapshot_id = None;
        }
        id
    }

    fn fallback_id(&mut self) -> String {
        if let Some(id) = &self.fallback_id {
            return id.clone();
        }
        let id = format!("local-utterance-{}", uuid::Uuid::new_v4());
        self.fallback_id = Some(id.clone());
        id
    }

    fn append_transcript(&mut self, id: &str, delta: &str) -> Result<&str, String> {
        append_transcript(&mut self.transcripts, id, delta)
    }

    fn take_transcript(&mut self, id: &str) -> Option<String> {
        self.transcripts.remove(id)
    }

    fn complete(&mut self, id: &str) {
        self.transcripts.remove(id);
        if self.fallback_id.as_deref() == Some(id) {
            self.fallback_id = None;
        }
        if self.snapshot_id.as_deref() == Some(id) {
            self.snapshot_id = None;
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Provider {
    Qwen,
    QwenLiveTranslate,
    TokenPlan,
    FunAsr,
    OpenAi,
    OpenAiLiveTranslate,
    Gemini,
    GeminiLiveTranslate,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SegmentationMode {
    LocalCommit,
    ServerVad,
    Continuous,
}

pub(super) enum InitializationEvent {
    Ready,
    Failed(String),
    Pending,
}

impl Provider {
    pub(super) fn needs_silence_probe_on_test(self) -> bool {
        self == Self::FunAsr
    }

    pub(super) fn is_live_translate(self) -> bool {
        matches!(
            self,
            Self::OpenAiLiveTranslate | Self::GeminiLiveTranslate | Self::QwenLiveTranslate
        )
    }

    pub(super) fn replay_audio_on_reconnect(self) -> bool {
        self != Self::OpenAiLiveTranslate
    }

    pub(super) fn closes_on_finish_event(self) -> bool {
        self == Self::OpenAiLiveTranslate
    }

    pub(super) fn uses_padded_silence_finish(self) -> bool {
        self == Self::GeminiLiveTranslate
    }

    pub(super) fn finish_drain_timeout(self) -> (std::time::Duration, bool) {
        match self {
            Self::QwenLiveTranslate => (std::time::Duration::from_secs(15), true),
            Self::OpenAiLiveTranslate => (std::time::Duration::from_secs(5), false),
            _ => (std::time::Duration::from_secs(3), false),
        }
    }

    pub(super) fn propagates_finish_timeout(self) -> bool {
        self == Self::OpenAiLiveTranslate
    }

    pub(super) fn requires_finish_confirmation(self) -> bool {
        matches!(
            self,
            Self::Qwen | Self::FunAsr | Self::QwenLiveTranslate | Self::OpenAiLiveTranslate
        )
    }

    pub(super) fn waits_for_session_created(self) -> bool {
        self == Self::QwenLiveTranslate
    }

    pub(super) fn is_expected_idle_disconnect(self, detail: &str) -> bool {
        if self != Self::QwenLiveTranslate {
            return false;
        }
        let lower = detail.to_ascii_lowercase();
        lower.contains("no semantic result") || lower.contains("merged audio exceeded 60s")
    }

    pub(super) fn quota_error_code(self, detail: &str) -> Option<&'static str> {
        matches!(
            self,
            Self::Qwen | Self::QwenLiveTranslate | Self::TokenPlan | Self::FunAsr
        )
        .then(|| crate::asr::quota_error_code(detail))
        .flatten()
    }

    pub(super) fn wrap_quota_error(
        self,
        detail: String,
        config: &AsrConfig,
        profile: &ApiProfile,
    ) -> String {
        if matches!(
            self,
            Self::Qwen | Self::QwenLiveTranslate | Self::TokenPlan | Self::FunAsr
        ) {
            crate::asr::alibaba_quota::with_context(detail, config, profile)
        } else {
            detail
        }
    }

    pub(super) fn connection_gate(
        self,
        config: &AsrConfig,
        profile: &ApiProfile,
    ) -> Option<std::sync::Arc<super::rate_limit::ConnectionGate>> {
        (self == Self::QwenLiveTranslate)
            .then(|| super::rate_limit::gate(config, profile))
            .flatten()
    }

    pub(super) fn free_tier_exhausted(self, value: &Value) -> bool {
        matches!(
            self,
            Self::Qwen | Self::QwenLiveTranslate | Self::TokenPlan | Self::FunAsr
        ) && [
            "/code",
            "/error/code",
            "/header/error_code",
            "/payload/code",
        ]
        .iter()
        .any(|path| {
            value.pointer(path).and_then(Value::as_str)
                == Some(crate::asr::alibaba_quota::PROVIDER_CODE)
        })
    }

    pub(super) fn audio_packet_samples(self) -> usize {
        if self == Self::OpenAiLiveTranslate {
            3200
        } else {
            1600
        }
    }

    pub(super) fn poll_translation(
        self,
        config: &AsrConfig,
        state: &mut NormalizationState,
    ) -> Option<CloudEvent> {
        if config.question_source {
            return None;
        }
        match self {
            Self::GeminiLiveTranslate => {
                gemini_live_translate::poll(config, state.gemini_translation())
            }
            Self::OpenAiLiveTranslate => live_translation::poll(config, state.openai_translation()),
            _ => None,
        }
    }

    pub(super) fn finish_translation(
        self,
        config: &AsrConfig,
        state: &mut NormalizationState,
    ) -> Option<CloudEvent> {
        if config.question_source {
            return None;
        }
        match self {
            Self::QwenLiveTranslate => state.qwen_translation().finish(config),
            Self::GeminiLiveTranslate => {
                gemini_live_translate::finish(config, state.gemini_translation())
            }
            Self::OpenAiLiveTranslate => {
                live_translation::finish(config, state.openai_translation())
            }
            _ => None,
        }
    }
    pub(super) fn from_config(config: &AsrConfig) -> Result<Self, String> {
        Self::from_service(&config.backend)
    }

    pub(super) fn from_service(service_id: &str) -> Result<Self, String> {
        let (_, service) = providers::recognition_service(service_id)
            .ok_or_else(|| format!("Service {service_id} is not a recognition service"))?;
        if service.recognition_transport != Some(RecognitionTransport::RealtimeStream) {
            return Err(format!(
                "Service {service_id} is not a realtime cloud recognition service"
            ));
        }
        match service.adapter {
            ServiceAdapter::QwenRealtime => Ok(Self::Qwen),
            ServiceAdapter::QwenLiveTranslate => Ok(Self::QwenLiveTranslate),
            ServiceAdapter::AlibabaTokenPlanRealtime => Ok(Self::TokenPlan),
            ServiceAdapter::FunAsrRealtime => Ok(Self::FunAsr),
            ServiceAdapter::OpenAiRealtime => Ok(Self::OpenAi),
            ServiceAdapter::OpenAiRealtimeTranslate => Ok(Self::OpenAiLiveTranslate),
            ServiceAdapter::GeminiTranscribe => Ok(Self::Gemini),
            ServiceAdapter::GeminiLiveTranslate => Ok(Self::GeminiLiveTranslate),
            _ => Err(format!(
                "Service {service_id} does not have a realtime recognition adapter"
            )),
        }
    }

    pub(super) fn build_request(
        self,
        config: &AsrConfig,
        profile: &ApiProfile,
        key: &str,
    ) -> Result<Request<()>, String> {
        match self {
            Self::Qwen | Self::QwenLiveTranslate => qwen::build_request(config, profile, key),
            Self::TokenPlan => qwen::build_token_plan_request(config, profile, key),
            Self::FunAsr => fun_asr::build_request(profile, key),
            Self::OpenAi => openai::build_request(key),
            Self::OpenAiLiveTranslate => openai_live_translate::build_request(config, key),
            Self::Gemini | Self::GeminiLiveTranslate => gemini::build_request(key),
        }
    }

    pub(super) fn task_id(self) -> Option<String> {
        (self == Self::FunAsr).then(|| uuid::Uuid::new_v4().to_string())
    }

    pub(super) fn segmentation_mode(self) -> SegmentationMode {
        match self {
            Self::Qwen | Self::TokenPlan | Self::OpenAi | Self::Gemini => {
                SegmentationMode::LocalCommit
            }
            Self::FunAsr => SegmentationMode::ServerVad,
            Self::GeminiLiveTranslate | Self::OpenAiLiveTranslate | Self::QwenLiveTranslate => {
                SegmentationMode::Continuous
            }
        }
    }

    #[cfg(test)]
    pub(super) fn start_message(
        self,
        config: &AsrConfig,
        silence_seconds: f64,
        task_id: Option<&str>,
    ) -> Result<Value, String> {
        self.start_message_with_resumption(config, silence_seconds, task_id, None)
    }

    pub(super) fn start_message_with_resumption(
        self,
        config: &AsrConfig,
        silence_seconds: f64,
        task_id: Option<&str>,
        resumption_handle: Option<&str>,
    ) -> Result<Value, String> {
        match self {
            Self::Qwen => qwen::session_update(config),
            Self::QwenLiveTranslate => qwen_live_translate::session_update(config, silence_seconds),
            Self::TokenPlan => Ok(qwen::token_plan_session_update()),
            Self::FunAsr => fun_asr::run_task(
                config,
                silence_seconds,
                task_id.expect("Fun-ASR sessions always have a task id"),
            ),
            Self::OpenAi => openai::session_update(config),
            Self::OpenAiLiveTranslate => openai_live_translate::session_update(config),
            Self::Gemini => gemini::setup(config),
            Self::GeminiLiveTranslate => gemini_live_translate::setup(config, resumption_handle),
        }
    }

    pub(super) fn resumption_handle(self, value: &Value) -> Option<String> {
        if self != Self::GeminiLiveTranslate {
            return None;
        }
        let update = value.get("sessionResumptionUpdate")?;
        (update.get("resumable").and_then(Value::as_bool) == Some(true))
            .then(|| {
                update
                    .get("newHandle")
                    .and_then(Value::as_str)
                    .filter(|handle| !handle.is_empty())
                    .map(str::to_owned)
            })
            .flatten()
    }

    pub(super) fn is_go_away(self, value: &Value) -> bool {
        self == Self::GeminiLiveTranslate && value.get("goAway").is_some()
    }

    pub(super) fn is_turn_finished(self, value: &Value) -> bool {
        if self != Self::GeminiLiveTranslate {
            return false;
        }
        let Some(content) = value.get("serverContent") else {
            return false;
        };
        content.get("turnComplete").and_then(Value::as_bool) == Some(true)
            || content.get("generationComplete").and_then(Value::as_bool) == Some(true)
    }

    pub(super) fn initialization_event(self, value: &Value, update: &Value) -> InitializationEvent {
        match self {
            Self::Qwen | Self::QwenLiveTranslate | Self::TokenPlan | Self::OpenAi => {
                match value.get("type").and_then(Value::as_str) {
                    Some("session.updated") => InitializationEvent::Ready,
                    Some("error") => InitializationEvent::Failed(
                        value
                            .pointer("/error/message")
                            .and_then(Value::as_str)
                            .unwrap_or("Cloud recognition session configuration failed")
                            .to_string(),
                    ),
                    _ => InitializationEvent::Pending,
                }
            }
            Self::FunAsr => match value.pointer("/header/event").and_then(Value::as_str) {
                Some("task-started") => InitializationEvent::Ready,
                Some("task-failed") => InitializationEvent::Failed(
                    value
                        .pointer("/header/error_message")
                        .and_then(Value::as_str)
                        .unwrap_or("Cloud recognition session configuration failed")
                        .to_string(),
                ),
                _ => InitializationEvent::Pending,
            },
            Self::Gemini | Self::GeminiLiveTranslate => gemini::initialization_event(value),
            Self::OpenAiLiveTranslate => openai_live_translate::initialization_event(value, update),
        }
    }

    pub(super) fn normalize_event(
        self,
        config: &AsrConfig,
        value: &Value,
        state: &mut NormalizationState,
    ) -> Result<Option<CloudEvent>, String> {
        if config.question_source {
            return question_source::normalize_event(self, config, value, state.question_source());
        }
        match self {
            Self::Qwen | Self::TokenPlan => qwen::normalize_event(config, value, state),
            Self::QwenLiveTranslate => {
                qwen_live_translate::normalize_event(config, value, state.qwen_translation())
            }
            Self::FunAsr => fun_asr::normalize_event(config, value, state),
            Self::OpenAi => openai::normalize_event(config, value, state),
            Self::OpenAiLiveTranslate => {
                openai_live_translate::normalize_event(config, value, state.openai_translation())
            }
            Self::Gemini => gemini::normalize_event(config, value, state),
            Self::GeminiLiveTranslate => {
                gemini_live_translate::normalize_event(config, value, state.gemini_translation())
            }
        }
    }

    pub(super) fn audio_message(self, samples: &[f32]) -> Message {
        match self {
            Self::Qwen | Self::QwenLiveTranslate | Self::TokenPlan => qwen::audio_message(samples),
            Self::FunAsr => fun_asr::audio_message(samples),
            Self::OpenAi => openai::audio_message(samples),
            Self::OpenAiLiveTranslate => openai_live_translate::audio_message(samples),
            Self::Gemini | Self::GeminiLiveTranslate => gemini::audio_message(samples),
        }
    }

    pub(super) fn commit_message(self) -> Option<Message> {
        match self {
            Self::Qwen | Self::TokenPlan => Some(qwen::commit_message()),
            Self::OpenAi => Some(openai::commit_message()),
            Self::Gemini => Some(gemini::commit_message()),
            Self::FunAsr
            | Self::GeminiLiveTranslate
            | Self::OpenAiLiveTranslate
            | Self::QwenLiveTranslate => None,
        }
    }

    pub(super) fn finish_message(self, task_id: Option<&str>) -> Option<Message> {
        match self {
            Self::Qwen | Self::QwenLiveTranslate => Some(qwen::finish_message()),
            Self::TokenPlan => None,
            Self::FunAsr => Some(fun_asr::finish_message(
                task_id.expect("Fun-ASR sessions always have a task id"),
            )),
            Self::OpenAi => None,
            Self::Gemini => None,
            Self::GeminiLiveTranslate => Some(gemini::commit_message()),
            Self::OpenAiLiveTranslate => Some(Message::Text(
                serde_json::json!({"type": "session.close"})
                    .to_string()
                    .into(),
            )),
        }
    }

    pub(super) fn in_session_context_update_message(
        self,
        current: &AsrConfig,
        next: &AsrConfig,
        task_id: Option<&str>,
    ) -> Result<Option<Message>, String> {
        match self {
            Self::FunAsr => {
                let Some(task_id) = task_id else {
                    return Ok(None);
                };
                if current.asr_hotwords != next.asr_hotwords
                    || !fun_asr::supports_continue_task(current)
                {
                    return Ok(None);
                }
                fun_asr::continue_task(next, task_id)
            }
            _ => Ok(None),
        }
    }

    pub(super) fn is_finished(self, value: &Value) -> bool {
        match self {
            Self::Qwen | Self::QwenLiveTranslate => {
                value.get("type").and_then(Value::as_str) == Some("session.finished")
            }
            Self::TokenPlan => false,
            Self::FunAsr => {
                value.pointer("/header/event").and_then(Value::as_str) == Some("task-finished")
            }
            Self::OpenAi => false,
            Self::OpenAiLiveTranslate => value["type"].as_str() == Some("session.closed"),
            Self::Gemini | Self::GeminiLiveTranslate => false,
        }
    }

    pub(super) fn finish_question_source(
        self,
        state: &mut NormalizationState,
    ) -> Result<Vec<CloudEvent>, String> {
        question_source::finish(self, state.question_source())
    }

    pub(super) fn connection_error(self, error: impl std::fmt::Display) -> String {
        if matches!(self, Self::Gemini | Self::GeminiLiveTranslate) {
            tracing::warn!(
                error = %redact_query_key(&error.to_string()),
                "Gemini transcription WebSocket connection failed"
            );
            "Failed to connect to Gemini transcription service".into()
        } else {
            format!("Failed to connect to cloud recognition service: {error}")
        }
    }
}

fn redact_query_key(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(idx) = rest.find("key=") {
        out.push_str(&rest[..idx]);
        out.push_str("key=[redacted]");
        let after = &rest[idx + 4..];
        let end = after
            .find(|ch: char| ch.is_whitespace() || matches!(ch, '&' | '"' | '\'' | ')'))
            .unwrap_or(after.len());
        rest = &after[end..];
    }
    out.push_str(rest);
    out
}

pub(super) fn service_settings<'a>(
    config: &'a AsrConfig,
    service_id: &str,
) -> Result<&'a RecognitionServiceSettings, String> {
    config
        .service_settings
        .get(service_id)
        .ok_or_else(|| format!("Recognition settings are missing for service {service_id}"))
}

pub(super) fn pcm16_bytes(samples: &[f32]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(samples.len() * 2);
    for sample in samples {
        bytes.extend_from_slice(&((sample.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
    }
    bytes
}

pub(super) fn append_pcm16_base64(samples: &[f32], out: &mut String) {
    use base64::Engine as _;
    crate::base64_standard().encode_string(pcm16_bytes(samples), out);
}

pub(super) fn resample_16k_to_24k(samples: &[f32]) -> Vec<f32> {
    if samples.is_empty() {
        return Vec::new();
    }
    let output_len = samples.len() * 3 / 2;
    (0..output_len)
        .map(|index| {
            let position = index as f32 * 2.0 / 3.0;
            let left = position.floor() as usize;
            let fraction = position - left as f32;
            let right = (left + 1).min(samples.len() - 1);
            samples[left] + (samples[right] - samples[left]) * fraction
        })
        .collect()
}

pub(super) fn authenticated_request(
    url: String,
    key: &str,
    realtime_header: bool,
) -> Result<Request<()>, String> {
    let mut request = url
        .into_client_request()
        .map_err(|error| format!("Invalid cloud recognition URL: {error}"))?;
    request.headers_mut().insert(
        "Authorization",
        HeaderValue::from_str(&format!("Bearer {key}"))
            .map_err(|_| "API key contains invalid characters".to_string())?,
    );
    if realtime_header {
        request
            .headers_mut()
            .insert("OpenAI-Beta", HeaderValue::from_static("realtime=v1"));
    }
    Ok(request)
}

pub(super) fn append_transcript<'a>(
    transcripts: &'a mut HashMap<String, String>,
    id: &str,
    delta: &str,
) -> Result<&'a str, String> {
    if delta.is_empty() {
        return Ok(transcripts.get(id).map(String::as_str).unwrap_or_default());
    }
    let current_len = transcripts.get(id).map_or(0, String::len);
    if current_len.saturating_add(delta.len()) > MAX_TRANSCRIPT_BYTES {
        return Err("Cloud recognition transcript exceeded 65536 bytes".into());
    }
    if !transcripts.contains_key(id) && transcripts.len() >= MAX_ACTIVE_TRANSCRIPTS {
        return Err("Cloud recognition exceeded the active transcript limit".into());
    }
    let text = transcripts.entry(id.to_owned()).or_default();
    text.push_str(delta);
    Ok(text)
}

fn explicit_utterance_id(value: &Value) -> Option<String> {
    value
        .get("item_id")
        .or_else(|| value.get("utterance_id"))
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .map(str::to_owned)
}

pub(super) fn event_language(config: &AsrConfig, value: &Value) -> Option<String> {
    value
        .get("language")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .or_else(|| config.single_fallback_language().map(str::to_owned))
}
