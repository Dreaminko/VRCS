use std::time::Duration;

use reqwest::multipart::{Form, Part};
use serde::Deserialize;

use super::transcription::Transcription;
use crate::config::{ApiProfile, RecognitionServiceSettings};
use crate::providers;

const SAMPLE_RATE: u32 = 16_000;
const CHANNELS: u16 = 1;
const BITS_PER_SAMPLE: u16 = 16;
const MAX_ERROR_BODY_CHARS: usize = 8 * 1024;

#[derive(Debug, Deserialize)]
pub(super) struct TranscriptionResponse {
    pub(super) text: String,
    #[serde(default)]
    pub(super) language: Option<String>,
}

#[cfg(test)]
pub(crate) async fn transcribe(
    http: &reqwest::Client,
    profile: &ApiProfile,
    api_key: &str,
    settings: &RecognitionServiceSettings,
    language: &str,
    samples: &[f32],
) -> Result<String, String> {
    transcribe_result(http, profile, api_key, settings, language, samples)
        .await
        .map(|result| result.text)
}

#[cfg(test)]
pub(crate) async fn transcribe_result(
    http: &reqwest::Client,
    profile: &ApiProfile,
    api_key: &str,
    settings: &RecognitionServiceSettings,
    language: &str,
    samples: &[f32],
) -> Result<Transcription, String> {
    transcribe_result_with_empty(http, profile, api_key, settings, language, samples, false).await
}

pub(super) async fn transcribe_result_with_empty(
    http: &reqwest::Client,
    profile: &ApiProfile,
    api_key: &str,
    settings: &RecognitionServiceSettings,
    language: &str,
    samples: &[f32],
    allow_empty: bool,
) -> Result<Transcription, String> {
    let wire_language = if language == "auto" {
        language
    } else {
        providers::openai_asr_wire_language(language)
    };
    let response =
        request_transcription(http, profile, api_key, settings, wire_language, samples).await?;
    let detected = response
        .language
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let text = response.text.trim();
    if text.is_empty() && !allow_empty {
        return Err("Transcription response did not contain text".into());
    }
    Ok(Transcription {
        text: text.to_owned(),
        language: if language == "auto" {
            detected.map(str::to_owned)
        } else {
            Some(language.to_owned())
        },
    })
}

pub(crate) async fn test_connection(
    http: &reqwest::Client,
    profile: &ApiProfile,
    api_key: &str,
    settings: &RecognitionServiceSettings,
    language: &str,
    samples: &[f32],
) -> Result<(), String> {
    let wire_language = if language == "auto" {
        language
    } else {
        providers::openai_asr_wire_language(language)
    };
    request_transcription(http, profile, api_key, settings, wire_language, samples)
        .await
        .map(|_| ())
}

pub(super) async fn request_transcription(
    http: &reqwest::Client,
    profile: &ApiProfile,
    api_key: &str,
    settings: &RecognitionServiceSettings,
    wire_language: &str,
    samples: &[f32],
) -> Result<TranscriptionResponse, String> {
    if samples.is_empty() {
        return Err("Cannot transcribe empty audio".into());
    }
    let model = settings.model.trim();
    if model.is_empty() {
        return Err("A transcription model is required".into());
    }
    let form = transcription_form(
        model,
        settings.context.trim(),
        wire_language,
        encode_wav(samples),
    );
    let mut request = http
        .post(transcriptions_url(profile)?)
        .timeout(Duration::from_millis(profile.timeout_ms))
        .multipart(form);
    if profile.requires_api_key() {
        request = request.bearer_auth(api_key);
    }
    for custom in &profile.headers {
        let name = reqwest::header::HeaderName::from_bytes(custom.name.trim().as_bytes())
            .map_err(|error| format!("Invalid custom HTTP header: {error}"))?;
        let value = reqwest::header::HeaderValue::from_str(&custom.value)
            .map_err(|error| format!("Invalid custom HTTP header: {error}"))?;
        request = request.header(name, value);
    }

    let response = request.send().await.map_err(network_error)?;
    let status = response.status();
    if !status.is_success() {
        let body = response.text().await.unwrap_or_default();
        return Err(status_error(status, &body));
    }
    let response: TranscriptionResponse = response
        .json()
        .await
        .map_err(|error| format!("Transcription returned invalid JSON: {error}"))?;
    Ok(response)
}

fn transcription_form(model: &str, context: &str, language: &str, wav: Vec<u8>) -> Form {
    let mut form = Form::new()
        .part(
            "file",
            Part::bytes(wav)
                .file_name("utterance.wav")
                .mime_str("audio/wav")
                .expect("static WAV MIME type"),
        )
        .text("model", model.to_owned())
        .text("response_format", "json");
    if language != "auto" {
        form = form.text("language", language.to_owned());
    }
    if !context.is_empty() {
        form = form.text("prompt", context.to_owned());
    }
    form
}

fn transcriptions_url(profile: &ApiProfile) -> Result<String, String> {
    let base = providers::effective_base_url(profile)?;
    let mut url = reqwest::Url::parse(&base)
        .map_err(|error| format!("The transcription Base URL is invalid: {error}"))?;
    let trimmed = url.path().trim_end_matches('/');
    let trimmed = trimmed.strip_suffix("/chat/completions").unwrap_or(trimmed);
    let path = if trimmed.ends_with("/audio/transcriptions") {
        trimmed.to_owned()
    } else {
        format!("{trimmed}/audio/transcriptions")
    };
    url.set_path(&path);
    Ok(url.into())
}

pub(crate) fn encode_wav(samples: &[f32]) -> Vec<u8> {
    let data_size = samples.len().saturating_mul(2).min(u32::MAX as usize) as u32;
    let riff_size = 36u32.saturating_add(data_size);
    let byte_rate = SAMPLE_RATE * u32::from(CHANNELS) * u32::from(BITS_PER_SAMPLE) / 8;
    let block_align = CHANNELS * BITS_PER_SAMPLE / 8;
    let mut wav = Vec::with_capacity(44 + data_size as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&riff_size.to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&CHANNELS.to_le_bytes());
    wav.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    wav.extend_from_slice(&byte_rate.to_le_bytes());
    wav.extend_from_slice(&block_align.to_le_bytes());
    wav.extend_from_slice(&BITS_PER_SAMPLE.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_size.to_le_bytes());
    for sample in samples.iter().take(data_size as usize / 2) {
        let pcm = (sample.clamp(-1.0, 1.0) * i16::MAX as f32).round() as i16;
        wav.extend_from_slice(&pcm.to_le_bytes());
    }
    wav
}

pub(super) fn network_error(error: reqwest::Error) -> String {
    if error.is_timeout() {
        "Transcription request timed out".into()
    } else {
        format!("Transcription request failed: {error}")
    }
}

pub(super) fn status_error(status: reqwest::StatusCode, body: &str) -> String {
    let detail = body
        .trim()
        .chars()
        .take(MAX_ERROR_BODY_CHARS)
        .collect::<String>();
    let summary = match status.as_u16() {
        401 | 403 => "Transcription authentication failed",
        404 => "Transcription endpoint or model was not found",
        413 => "Transcription audio payload is too large",
        429 => "Transcription rate limit was exceeded",
        500..=599 => "Transcription service is unavailable",
        _ => "Transcription request was rejected",
    };
    if detail.is_empty() {
        format!("{summary} (HTTP {status})")
    } else {
        format!("{summary} (HTTP {status}): {detail}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{ApiAuthMode, ApiProfile, RecognitionServiceSettings};
    use crate::providers::{GROQ_PROVIDER, OPENAI_COMPATIBLE_PROVIDER};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    async fn mock_server(
        response_body: &'static str,
    ) -> (String, tokio::task::JoinHandle<Vec<u8>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let task = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let request = read_request(&mut stream).await;
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                response_body.len(),
                response_body
            );
            stream.write_all(response.as_bytes()).await.unwrap();
            request
        });
        (format!("http://{address}/v1"), task)
    }

    async fn read_request(stream: &mut tokio::net::TcpStream) -> Vec<u8> {
        let mut request = Vec::new();
        let mut buffer = [0u8; 4096];
        let mut expected = None;
        loop {
            let read = stream.read(&mut buffer).await.unwrap();
            assert!(read > 0, "HTTP request closed before its body was complete");
            request.extend_from_slice(&buffer[..read]);
            if expected.is_none()
                && let Some(header_end) = request.windows(4).position(|value| value == b"\r\n\r\n")
            {
                let headers = String::from_utf8_lossy(&request[..header_end]);
                let content_length = headers
                    .lines()
                    .find_map(|line| {
                        line.to_ascii_lowercase()
                            .strip_prefix("content-length:")
                            .map(str::trim)
                            .map(str::to_owned)
                    })
                    .and_then(|value| value.parse::<usize>().ok())
                    .unwrap();
                expected = Some(header_end + 4 + content_length);
            }
            if expected.is_some_and(|length| request.len() >= length) {
                return request;
            }
        }
    }

    fn mock_profile(base_url: String) -> ApiProfile {
        ApiProfile {
            provider: OPENAI_COMPATIBLE_PROVIDER.into(),
            base_url: Some(base_url),
            auth_mode: ApiAuthMode::None,
            ..ApiProfile::default()
        }
    }

    #[test]
    fn wav_encoder_writes_pcm16_mono_header() {
        let wav = encode_wav(&[-1.0, 0.0, 1.0]);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(u16::from_le_bytes([wav[22], wav[23]]), 1);
        assert_eq!(
            u32::from_le_bytes([wav[24], wav[25], wav[26], wav[27]]),
            16_000
        );
        assert_eq!(u16::from_le_bytes([wav[34], wav[35]]), 16);
        assert_eq!(u32::from_le_bytes([wav[40], wav[41], wav[42], wav[43]]), 6);
        assert_eq!(wav.len(), 50);
    }

    #[test]
    fn transcription_url_appends_audio_path() {
        let profile = ApiProfile {
            provider: GROQ_PROVIDER.into(),
            ..ApiProfile::default()
        };
        assert_eq!(
            transcriptions_url(&profile).unwrap(),
            "https://api.groq.com/openai/v1/audio/transcriptions"
        );
    }

    #[test]
    fn openrouter_transcription_url_uses_the_dedicated_stt_endpoint() {
        let profile = ApiProfile {
            provider: providers::OPENROUTER_PROVIDER.into(),
            ..ApiProfile::default()
        };
        assert_eq!(
            transcriptions_url(&profile).unwrap(),
            "https://openrouter.ai/api/v1/audio/transcriptions"
        );
    }

    #[test]
    fn openai_compatible_transcription_url_normalizes_custom_base_urls() {
        for base_url in [
            "https://example.com/v1",
            "https://example.com/v1/",
            "https://example.com/v1/chat/completions",
            "https://example.com/v1/audio/transcriptions",
        ] {
            let profile = ApiProfile {
                provider: OPENAI_COMPATIBLE_PROVIDER.into(),
                base_url: Some(base_url.into()),
                ..ApiProfile::default()
            };
            assert_eq!(
                transcriptions_url(&profile).unwrap(),
                "https://example.com/v1/audio/transcriptions",
                "{base_url}"
            );
        }
    }

    #[tokio::test]
    async fn multipart_request_omits_auto_language_and_includes_context() {
        let (base_url, request) = mock_server(r#"{"text":"hello"}"#).await;
        let settings = RecognitionServiceSettings {
            model: "whisper-test".into(),
            context: "VRChat names".into(),
        };
        let mut profile = mock_profile(base_url);
        profile.auth_mode = ApiAuthMode::Bearer;
        let text = transcribe(
            &crate::http_client(),
            &profile,
            "test-key",
            &settings,
            "auto",
            &[0.1; 320],
        )
        .await
        .unwrap();
        assert_eq!(text, "hello");
        let request_bytes = request.await.unwrap();
        let request = String::from_utf8_lossy(&request_bytes);
        assert!(request.contains("authorization: Bearer test-key"));
        assert!(request.contains("name=\"file\"; filename=\"utterance.wav\""));
        assert!(request.contains("name=\"model\""));
        assert!(request.contains("whisper-test"));
        assert!(request.contains("name=\"prompt\""));
        assert!(request.contains("VRChat names"));
        assert!(request.contains("name=\"response_format\""));
        assert!(!request.contains("name=\"language\""));
    }

    #[tokio::test]
    async fn runtime_rejects_empty_text_but_connection_test_accepts_the_response() {
        let settings = RecognitionServiceSettings {
            model: "whisper-test".into(),
            context: String::new(),
        };
        let (base_url, request) = mock_server(r#"{"text":""}"#).await;
        let error = transcribe(
            &crate::http_client(),
            &mock_profile(base_url),
            "",
            &settings,
            "en",
            &[0.1; 320],
        )
        .await
        .unwrap_err();
        assert!(error.contains("did not contain text"));
        let request_bytes = request.await.unwrap();
        let request = String::from_utf8_lossy(&request_bytes);
        assert!(request.contains("name=\"language\""));
        assert!(request.contains("\r\n\r\nen\r\n"));

        let (base_url, _) = mock_server(r#"{"text":""}"#).await;
        test_connection(
            &crate::http_client(),
            &mock_profile(base_url),
            "",
            &settings,
            "auto",
            &[0.1; 320],
        )
        .await
        .unwrap();
    }

    #[test]
    fn status_errors_identify_common_failures() {
        assert!(
            status_error(reqwest::StatusCode::UNAUTHORIZED, "bad key")
                .contains("authentication failed")
        );
        assert!(
            status_error(reqwest::StatusCode::PAYLOAD_TOO_LARGE, "")
                .contains("payload is too large")
        );
        assert!(status_error(reqwest::StatusCode::TOO_MANY_REQUESTS, "").contains("rate limit"));
    }

    #[test]
    fn ollama_transcription_url_normalizes_root_and_v1_base_urls() {
        for base_url in [
            None,
            Some("http://127.0.0.1:11434"),
            Some("http://127.0.0.1:11434/"),
            Some("http://127.0.0.1:11434/v1"),
            Some("http://127.0.0.1:11434/v1/"),
            Some("http://127.0.0.1:11434/v1/chat/completions"),
            Some("http://127.0.0.1:11434/v1/audio/transcriptions"),
        ] {
            let profile = ApiProfile {
                provider: providers::OLLAMA_PROVIDER.into(),
                base_url: base_url.map(str::to_owned),
                auth_mode: ApiAuthMode::None,
                is_local: true,
                ..ApiProfile::default()
            };
            assert_eq!(
                transcriptions_url(&profile).unwrap(),
                "http://127.0.0.1:11434/v1/audio/transcriptions",
                "{base_url:?}"
            );
        }
    }

    #[tokio::test]
    async fn ollama_transcription_uploads_without_auth_and_normalizes_language() {
        let (v1_url, request) = mock_server(r#"{"text":"你好"}"#).await;
        let root_url = v1_url.trim_end_matches("/v1").to_owned();
        let profile = ApiProfile {
            provider: providers::OLLAMA_PROVIDER.into(),
            base_url: Some(root_url),
            auth_mode: ApiAuthMode::None,
            is_local: true,
            ..ApiProfile::default()
        };
        let settings = RecognitionServiceSettings {
            model: "qwen3-asr:0.6b".into(),
            context: "VRChat".into(),
        };
        let text = transcribe(
            &crate::http_client_builder().no_proxy().build().unwrap(),
            &profile,
            "",
            &settings,
            "yue",
            &[0.1; 320],
        )
        .await
        .unwrap();
        assert_eq!(text, "你好");
        let request_bytes = request.await.unwrap();
        let request = String::from_utf8_lossy(&request_bytes);
        assert!(request.starts_with("POST /v1/audio/transcriptions HTTP/1.1"));
        assert!(!request.to_ascii_lowercase().contains("authorization:"));
        assert!(request.contains("qwen3-asr:0.6b"));
        assert!(request.contains("\r\n\r\nzh\r\n"));
    }
}
