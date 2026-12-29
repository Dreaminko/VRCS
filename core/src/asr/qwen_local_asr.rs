use std::sync::LazyLock;
use std::time::Duration;

use crate::config::{ApiAuthMode, ApiProfile, RecognitionServiceSettings};
use crate::providers;

use super::openai_audio_transcriptions::request_transcription;
use super::transcription::Transcription;

pub(crate) fn http_client() -> &'static reqwest::Client {
    static LOCAL_QWEN_HTTP: LazyLock<reqwest::Client> = LazyLock::new(|| {
        crate::http_client_builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(120))
            .build()
            .expect("static local HTTP client options are valid")
    });
    &LOCAL_QWEN_HTTP
}

pub(crate) async fn transcribe_managed_qwen(
    connection: &super::qwen_runtime::QwenConnection,
    language: &str,
    samples: &[f32],
) -> Result<Transcription, String> {
    let profile = ApiProfile {
        provider: providers::QWEN_LOCAL_PROVIDER.into(),
        base_url: Some(connection.base_url.clone()),
        auth_mode: ApiAuthMode::Bearer,
        timeout_ms: 120_000,
        ..ApiProfile::default()
    };
    let settings = RecognitionServiceSettings {
        model: connection.model.clone(),
        context: String::new(),
    };
    transcribe(
        http_client(),
        &profile,
        &connection.token,
        &settings,
        language,
        samples,
    )
    .await
}

pub(crate) async fn transcribe(
    http: &reqwest::Client,
    profile: &ApiProfile,
    api_key: &str,
    settings: &RecognitionServiceSettings,
    language: &str,
    samples: &[f32],
) -> Result<Transcription, String> {
    let response =
        request_transcription(http, profile, api_key, settings, language, samples).await?;
    let text = response.text;
    let detected = response
        .language
        .as_deref()
        .and_then(qwen_language_code)
        .or_else(|| {
            text.trim()
                .strip_prefix("language ")
                .and_then(|marked| marked.split_once("<asr_text>"))
                .and_then(|(name, _)| qwen_language_code(name.trim()))
        });
    let text = normalize_local_qwen_text(&text)?;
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
    request_transcription(http, profile, api_key, settings, language, samples)
        .await
        .map(|_| ())
}

fn qwen_language_code(language: &str) -> Option<&'static str> {
    match language.to_ascii_lowercase().as_str() {
        "chinese" | "zh" => Some("zh"),
        "english" | "en" => Some("en"),
        "japanese" | "ja" => Some("ja"),
        "korean" | "ko" => Some("ko"),
        "spanish" | "es" => Some("es"),
        "french" | "fr" => Some("fr"),
        "german" | "de" => Some("de"),
        "arabic" | "ar" => Some("ar"),
        "cantonese" | "yue" => Some("yue"),
        "russian" | "ru" => Some("ru"),
        "portuguese" | "pt" => Some("pt"),
        "italian" | "it" => Some("it"),
        "indonesian" | "id" => Some("id"),
        "thai" | "th" => Some("th"),
        "vietnamese" | "vi" => Some("vi"),
        "turkish" | "tr" => Some("tr"),
        "hindi" | "hi" => Some("hi"),
        "malay" | "ms" => Some("ms"),
        "dutch" | "nl" => Some("nl"),
        "swedish" | "sv" => Some("sv"),
        "danish" | "da" => Some("da"),
        "finnish" | "fi" => Some("fi"),
        "polish" | "pl" => Some("pl"),
        "czech" | "cs" => Some("cs"),
        "filipino" | "tagalog" | "tl" => Some("tl"),
        "persian" | "fa" => Some("fa"),
        "greek" | "el" => Some("el"),
        "hungarian" | "hu" => Some("hu"),
        "macedonian" | "mk" => Some("mk"),
        "romanian" | "ro" => Some("ro"),
        _ => None,
    }
}

fn normalize_local_qwen_text(text: &str) -> Result<&str, String> {
    let text = text.trim();
    if let Some(text) = text.strip_prefix("<asr_text>") {
        return Ok(text.trim());
    }
    if let Some(marked) = text.strip_prefix("language ")
        && let Some((language, transcript)) = marked.split_once("<asr_text>")
    {
        if language.trim().is_empty() {
            return Err("Local Qwen ASR returned an empty language marker".into());
        }
        return Ok(transcript.trim());
    }
    if text.contains("<asr_text") {
        return Err("Local Qwen ASR returned an unexpected text marker".into());
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    async fn read_request(stream: &mut tokio::net::TcpStream) -> Vec<u8> {
        let mut request = Vec::new();
        loop {
            let mut buffer = [0u8; 4096];
            let count = stream.read(&mut buffer).await.unwrap();
            if count == 0 {
                break;
            }
            request.extend_from_slice(&buffer[..count]);
            if let Some(end) = request.windows(4).position(|window| window == b"\r\n\r\n") {
                let header_end = end + 4;
                let headers = String::from_utf8_lossy(&request[..header_end]).to_ascii_lowercase();
                let length = headers
                    .lines()
                    .find_map(|line| line.strip_prefix("content-length:"))
                    .and_then(|value| value.trim().parse::<usize>().ok())
                    .unwrap_or(0);
                if request.len() >= header_end + length {
                    break;
                }
            }
        }
        request
    }

    async fn mock_server(body: &'static str) -> (String, tokio::task::JoinHandle<Vec<u8>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base_url = format!("http://{}/v1", listener.local_addr().unwrap());
        let task = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let request = read_request(&mut stream).await;
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(response.as_bytes()).await.unwrap();
            request
        });
        (base_url, task)
    }

    #[tokio::test]
    async fn managed_qwen_reuses_multipart_transcription_with_runtime_credentials() {
        let (base_url, server) = mock_server(r#"{"text":"<asr_text>你好"}"#).await;
        let connection = super::super::qwen_runtime::QwenConnection {
            base_url,
            token: "runtime-token".into(),
            model: "vrcs-qwen".into(),
            generation: 1,
            session: 1,
        };
        let text = transcribe_managed_qwen(&connection, "auto", &[0.1, -0.1])
            .await
            .unwrap();
        assert_eq!(text.text, "你好");
        let request = String::from_utf8_lossy(&server.await.unwrap()).to_lowercase();
        assert!(request.contains("authorization: bearer runtime-token"));
        assert!(request.contains("name=\"model\""));
        assert!(request.contains("vrcs-qwen"));
        assert!(!request.contains("name=\"language\""));
    }

    #[tokio::test]
    async fn managed_qwen_forwards_explicit_language_codes_verbatim_including_yue() {
        for (language, body, expected_text) in [
            ("ja", r#"{"text":"こんにちは"}"#, "こんにちは"),
            ("yue", r#"{"text":"你好呀"}"#, "你好呀"),
        ] {
            let (base_url, server) = mock_server(body).await;
            let connection = super::super::qwen_runtime::QwenConnection {
                base_url,
                token: "runtime-token".into(),
                model: "vrcs-qwen".into(),
                generation: 1,
                session: 1,
            };
            let result = transcribe_managed_qwen(&connection, language, &[0.1, -0.1])
                .await
                .unwrap();
            assert_eq!(result.text, expected_text);
            assert_eq!(result.language.as_deref(), Some(language));
            let request = String::from_utf8_lossy(&server.await.unwrap()).to_string();
            assert!(
                request.contains("name=\"language\""),
                "missing language field for {language}"
            );
            assert!(
                request.contains(&format!("\r\n\r\n{language}\r\n")),
                "expected raw language code {language} in multipart body"
            );
        }
    }

    #[tokio::test]
    async fn local_qwen_silence_returns_an_empty_final_without_changing_cloud_behavior() {
        let settings = RecognitionServiceSettings {
            model: "Qwen/Qwen3-ASR-0.6B".into(),
            context: String::new(),
        };
        let (base_url, request) = mock_server(r#"{"text":""}"#).await;
        let profile = ApiProfile {
            provider: crate::providers::QWEN_LOCAL_PROVIDER.into(),
            base_url: Some(base_url),
            auth_mode: ApiAuthMode::None,
            is_local: true,
            ..ApiProfile::default()
        };
        assert_eq!(
            transcribe(
                &crate::http_client(),
                &profile,
                "",
                &settings,
                "auto",
                &[0.1; 320]
            )
            .await
            .unwrap()
            .text,
            ""
        );
        let request = String::from_utf8_lossy(&request.await.unwrap()).to_string();
        assert!(request.starts_with("POST /v1/audio/transcriptions HTTP/1.1"));
        assert!(request.contains("name=\"model\""));
        assert!(!request.contains("authorization:"));
    }

    #[tokio::test]
    async fn local_qwen_strips_the_asr_language_prefix() {
        let (base_url, _) =
            mock_server(r#"{"text":"language English<asr_text>Hello VRChat"}"#).await;
        let profile = ApiProfile {
            provider: crate::providers::QWEN_LOCAL_PROVIDER.into(),
            base_url: Some(base_url),
            auth_mode: ApiAuthMode::None,
            is_local: true,
            ..ApiProfile::default()
        };
        let settings = RecognitionServiceSettings {
            model: "Qwen/Qwen3-ASR-0.6B".into(),
            context: String::new(),
        };
        assert_eq!(
            transcribe(http_client(), &profile, "", &settings, "auto", &[0.1; 320])
                .await
                .unwrap()
                .text,
            "Hello VRChat"
        );
    }

    #[test]
    fn malformed_qwen_asr_prefix_is_not_shown_as_a_subtitle() {
        assert!(
            normalize_local_qwen_text("language English<asr_text>")
                .unwrap()
                .is_empty()
        );
        assert!(normalize_local_qwen_text("language English<asr_text>Hello").is_ok());
        assert!(normalize_local_qwen_text("language English<asr_text").is_err());
        assert_eq!(
            normalize_local_qwen_text("language English is useful").unwrap(),
            "language English is useful"
        );
        assert_eq!(
            normalize_local_qwen_text("normal transcript").unwrap(),
            "normal transcript"
        );
    }

    #[tokio::test]
    async fn local_qwen_does_not_follow_audio_redirects() {
        let destination = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let destination_url = format!(
            "http://{}/v1/audio/transcriptions",
            destination.local_addr().unwrap()
        );
        let source = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base_url = format!("http://{}/v1", source.local_addr().unwrap());
        let source_task = tokio::spawn(async move {
            let (mut stream, _) = source.accept().await.unwrap();
            read_request(&mut stream).await;
            let response = format!(
                "HTTP/1.1 307 Temporary Redirect\r\nLocation: {destination_url}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            );
            stream.write_all(response.as_bytes()).await.unwrap();
        });
        let profile = ApiProfile {
            provider: crate::providers::QWEN_LOCAL_PROVIDER.into(),
            base_url: Some(base_url),
            auth_mode: ApiAuthMode::None,
            is_local: true,
            ..ApiProfile::default()
        };
        let settings = RecognitionServiceSettings {
            model: "Qwen/Qwen3-ASR-0.6B".into(),
            context: String::new(),
        };
        let error = transcribe(http_client(), &profile, "", &settings, "auto", &[0.1; 320])
            .await
            .unwrap_err();
        assert!(error.contains("HTTP 307"), "{error}");
        assert!(!error.contains("Cloud"), "{error}");
        source_task.await.unwrap();
        assert!(
            tokio::time::timeout(Duration::from_millis(100), destination.accept())
                .await
                .is_err()
        );
    }
}
