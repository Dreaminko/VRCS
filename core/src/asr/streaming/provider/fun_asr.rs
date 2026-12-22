use serde_json::{Value, json};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::http::Request;

use crate::config::{ApiProfile, AsrConfig};
use crate::providers::SERVICE_FUN_ASR_REALTIME;

use super::{CloudEvent, NormalizationState, authenticated_request, pcm16_bytes, service_settings};

pub(super) fn build_request(profile: &ApiProfile, key: &str) -> Result<Request<()>, String> {
    let host = crate::providers::endpoints::alibaba::resolve_ws_host(profile)?;
    authenticated_request(format!("wss://{host}/api-ws/v1/inference"), key, false)
}

fn build_input(context: &str) -> Value {
    let context = context.trim();
    if context.is_empty() {
        json!({})
    } else {
        json!({
            "context": [{
                "role": "user",
                "content": [{ "type": "input_text", "text": context }]
            }]
        })
    }
}

pub(super) fn run_task(
    config: &AsrConfig,
    silence_seconds: f64,
    task_id: &str,
) -> Result<Value, String> {
    let settings = service_settings(config, SERVICE_FUN_ASR_REALTIME)?;
    let is_3x = crate::providers::endpoints::alibaba::is_qwen_audio_3x(&settings.model);
    let is_31 = crate::providers::endpoints::alibaba::is_qwen_audio_31(&settings.model);
    let is_31_message =
        crate::providers::endpoints::alibaba::is_qwen_audio_31_message(&settings.model);
    let mut parameters = json!({
        "format": "pcm",
        "sample_rate": 16000,
        "max_sentence_silence": (silence_seconds * 1000.0).round().clamp(200.0, 6000.0) as u64,
    });
    if !is_3x {
        parameters["semantic_punctuation_enabled"] = json!(false);
    }
    if is_31 {
        parameters["vad_model"] = json!(if config.single_speaker {
            "near_meeting_16k"
        } else {
            "far_field_meeting_16k"
        });
        parameters["heartbeat"] = json!(true);
        if !config.asr_hotwords.is_empty() {
            parameters["vocabulary"] = json!(config.asr_hotwords);
        }
    }
    if is_31_message {
        parameters["intermediate_result_enabled"] = json!(true);
    }
    if !config.preferred_languages.is_empty() {
        parameters["language_hints"] = json!(config.preferred_languages);
    }
    let input = build_input(&settings.context);
    Ok(json!({
        "header": {
            "action": "run-task",
            "task_id": task_id,
            "streaming": "duplex"
        },
        "payload": {
            "task_group": "audio",
            "task": "asr",
            "function": "recognition",
            "model": settings.model,
            "parameters": parameters,
            "input": input
        }
    }))
}

pub(super) fn supports_continue_task(config: &AsrConfig) -> bool {
    config
        .service_settings
        .get(SERVICE_FUN_ASR_REALTIME)
        .is_some_and(|settings| {
            crate::providers::endpoints::alibaba::is_qwen_audio_31_streaming(&settings.model)
        })
}

pub(super) fn continue_task(config: &AsrConfig, task_id: &str) -> Result<Option<Message>, String> {
    if !supports_continue_task(config) {
        return Ok(None);
    }
    let settings = service_settings(config, SERVICE_FUN_ASR_REALTIME)?;
    let input = build_input(&settings.context);
    Ok(Some(Message::Text(
        json!({
            "header": {
                "action": "continue-task",
                "task_id": task_id,
                "streaming": "duplex"
            },
            "payload": {
                "input": input
            }
        })
        .to_string()
        .into(),
    )))
}

pub(super) fn normalize_event(
    config: &AsrConfig,
    value: &Value,
    state: &mut NormalizationState,
) -> Result<Option<CloudEvent>, String> {
    let kind = value
        .pointer("/header/event")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if kind == "task-failed" {
        let utterance_id = state.fail(value);
        return Ok(Some(CloudEvent::Failed {
            reset_session: utterance_id.is_none(),
            utterance_id,
            code: value
                .pointer("/header/error_code")
                .and_then(Value::as_str)
                .unwrap_or("asr.cloud_error")
                .to_string(),
            detail: value
                .pointer("/header/error_message")
                .and_then(Value::as_str)
                .unwrap_or("Fun-ASR request failed")
                .to_string(),
        }));
    }
    if kind != "result-generated" {
        return Ok(None);
    }
    let Some(sentence) = value.pointer("/payload/output/sentence") else {
        return Ok(None);
    };
    if sentence
        .get("heartbeat")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        return Ok(None);
    }
    let text = sentence
        .get("text")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    if text.is_empty() {
        return Ok(None);
    }
    let sentence_id = sentence.get("sentence_id").map(|id| {
        id.as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| id.to_string())
    });
    let language = config.single_fallback_language().map(str::to_owned);
    if sentence
        .get("sentence_end")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        let utterance_id = sentence_id.unwrap_or_else(|| state.final_id(value));
        state.complete(&utterance_id);
        Ok(Some(CloudEvent::Final {
            utterance_id,
            text,
            language,
        }))
    } else {
        let utterance_id = sentence_id.unwrap_or_else(|| state.snapshot_id(value));
        state.remember_snapshot(&utterance_id);
        Ok(Some(CloudEvent::Partial {
            utterance_id,
            text,
            language,
        }))
    }
}

pub(super) fn audio_message(samples: &[f32]) -> Message {
    Message::Binary(pcm16_bytes(samples).into())
}

pub(super) fn finish_message(task_id: &str) -> Message {
    Message::Text(
        json!({
            "header": {
                "action": "finish-task",
                "task_id": task_id,
                "streaming": "duplex"
            },
            "payload": { "input": {} }
        })
        .to_string()
        .into(),
    )
}
