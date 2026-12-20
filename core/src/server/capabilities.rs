use std::sync::Arc;

use axum::{Json, extract::State};

use crate::platform_capabilities::{
    self as platform, AudioCapabilities, Capability, ChatboxCapabilities, InferenceCapabilities,
    PlatformCapabilities,
};

use super::AppState;

pub(super) async fn get(State(state): State<Arc<AppState>>) -> Json<PlatformCapabilities> {
    Json(snapshot(&state).await)
}

pub(crate) async fn snapshot(state: &AppState) -> PlatformCapabilities {
    let (microphone, system_output, audio_reason) =
        if cfg!(any(windows, target_os = "linux", target_os = "macos")) {
            let devices = tokio::task::spawn_blocking(crate::audio::list_devices).await;
            match devices {
                Ok(Ok(devices)) => (
                    devices.iter().any(|device| !device.is_loopback),
                    devices.iter().any(|device| device.is_loopback),
                    "audio.device_unavailable",
                ),
                Ok(Err(error)) => (false, false, error.code()),
                Err(_) => (false, false, "audio.device_task_failed"),
            }
        } else {
            (false, false, platform::AUDIO_UNAVAILABLE)
        };
    let qwen = state.capture.qwen_runtime.snapshot().await;
    let plamo = state.content.plamo_runtime.snapshot().await;
    let ocr = state.config.local_ocr.execution_status();
    let managed = platform::managed_inference_supported();
    let network_capture_supported = platform::network_capture_supported();
    let ((credentials_available, credentials_reason), network_capture_available) = tokio::join!(
        async {
            match tokio::task::spawn_blocking(crate::credentials::storage_capability).await {
                Ok(capability) => capability,
                Err(error) => {
                    tracing::warn!(%error, "Credential storage capability probe failed");
                    (false, Some("credentials.no_service"))
                }
            }
        },
        async {
            if network_capture_supported {
                match tokio::task::spawn_blocking(platform::network_capture_available).await {
                    Ok(available) => available,
                    Err(error) => {
                        tracing::warn!(%error, "Network capture capability probe failed");
                        false
                    }
                }
            } else {
                false
            }
        }
    );
    let qwen_installed = if managed {
        let manager = Arc::clone(&state.capture.model_manager);
        let package = state
            .config
            .config
            .read()
            .expect("config lock")
            .asr
            .managed_qwen
            .package_id
            .clone();
        state
            .capture
            .qwen_runtime
            .executable_path()
            .is_ok_and(|path| path.is_file())
            && match tokio::task::spawn_blocking(move || manager.describe_qwen(&package)).await {
                Ok(Ok(model)) => model.status == "installed",
                Ok(Err(error)) => {
                    tracing::warn!(%error, "Failed to inspect Qwen model status");
                    false
                }
                Err(error) => {
                    tracing::warn!(%error, "Qwen model capability probe failed");
                    false
                }
            }
    } else {
        false
    };
    let local_installed = if managed && plamo.runtime_available {
        let models = Arc::clone(&state.content.local_translation_models);
        match tokio::task::spawn_blocking(move || {
            let model = models.status();
            model.status == "installed" && model.license_accepted
        })
        .await
        {
            Ok(installed) => installed,
            Err(error) => {
                tracing::warn!(%error, "Local translation capability probe failed");
                false
            }
        }
    } else {
        false
    };
    let local_llama_runtime_available = managed
        && state
            .capture
            .qwen_runtime
            .executable_path()
            .is_ok_and(|path| path.is_file());
    let local_llama_ready =
        local_llama_runtime_available && state.content.local_llama_models.has_ready();
    PlatformCapabilities {
        os: std::env::consts::OS,
        arch: std::env::consts::ARCH,
        audio: AudioCapabilities {
            microphone: Capability::runtime(
                cfg!(any(windows, target_os = "linux", target_os = "macos")),
                microphone,
                audio_reason,
            ),
            system_output: Capability::runtime(
                cfg!(any(windows, target_os = "linux", target_os = "macos")),
                system_output,
                audio_reason,
            ),
            application_output: Capability::runtime(
                cfg!(any(windows, target_os = "linux", target_os = "macos")),
                system_output,
                if cfg!(any(target_os = "linux", target_os = "macos")) && !system_output {
                    audio_reason
                } else {
                    "platform.application_audio_unavailable"
                },
            ),
            player_audio: Capability::runtime(
                network_capture_supported,
                network_capture_available,
                if network_capture_supported {
                    platform::NETWORK_HELPER_MISSING
                } else {
                    platform::NETWORK_CAPTURE_UNSUPPORTED
                },
            ),
        },
        credentials: Capability::runtime(
            cfg!(any(windows, target_os = "linux", target_os = "macos")),
            credentials_available,
            credentials_reason.unwrap_or(platform::CREDENTIALS_UNAVAILABLE),
        ),
        inference: InferenceCapabilities {
            vad_cpu: Capability {
                supported: true,
                available: state.capture.vad_runtime.backend() == "silero-onnx",
                reason_code: None,
            },
            qwen_cpu: Capability {
                supported: managed,
                available: managed && qwen_installed && qwen.status != "error",
                reason_code: (!managed).then_some(platform::QWEN_UNAVAILABLE),
            },
            qwen_vulkan: Capability {
                supported: platform::qwen_vulkan_supported(),
                available: platform::qwen_vulkan_supported()
                    && qwen.status == "ready"
                    && qwen.device == Some("gpu"),
                reason_code: (!platform::qwen_vulkan_supported())
                    .then_some(platform::QWEN_UNAVAILABLE),
            },
            local_translation: Capability {
                supported: platform::local_translation_supported(),
                available: platform::local_translation_supported()
                    && local_installed
                    && plamo.status != "error",
                reason_code: (!platform::local_translation_supported())
                    .then_some(platform::LOCAL_TRANSLATION_UNAVAILABLE),
            },
            local_llama: Capability {
                supported: managed,
                available: local_llama_ready,
                reason_code: (!managed).then_some(platform::LOCAL_LLAMA_UNAVAILABLE),
            },
            ocr_cpu: Capability {
                supported: true,
                available: ocr.active_device == Some(crate::config::OcrDevice::Cpu),
                reason_code: None,
            },
            ocr_directml: Capability::runtime(
                cfg!(windows),
                ocr.active_device == Some(crate::config::OcrDevice::Directml),
                platform::DIRECTML_UNSUPPORTED,
            ),
        },
        chatbox: ChatboxCapabilities {
            osc_send: Capability {
                supported: true,
                available: true,
                reason_code: None,
            },
            network_receive: Capability::runtime(
                network_capture_supported,
                network_capture_available,
                if network_capture_supported {
                    platform::NETWORK_HELPER_MISSING
                } else {
                    platform::NETWORK_CAPTURE_UNSUPPORTED
                },
            ),
        },
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use serde_json::{Value, json};

    #[tokio::test]
    async fn linux_keeps_imported_preferences_and_rejects_unimplemented_backends() {
        let directory = tempfile::tempdir().unwrap();
        let config_path = directory.path().join("config.json");
        let mut imported = crate::config::AppConfig::default();
        imported.audio.output.mode = "vrchat_players".into();
        imported.audio.output.player_audio.enabled = true;
        imported.audio.output.player_audio.selected_tracks = Some(vec!["usr_saved".into()]);
        imported.audio.output.player_audio.proximity.enabled = true;
        imported.vrchat_chatbox.enabled = true;
        imported.model_defaults.translation.backend = crate::config::TranslationBackend::PlamoLocal;
        imported.model_defaults.translation.model = crate::translation::MODEL_ID.into();
        imported.resolve_model_assignments();
        crate::config::save_config(&config_path, &imported).unwrap();
        let handle = crate::start(crate::CoreOptions {
            config_path,
            host: Some("127.0.0.1".into()),
            port: Some(0),
            session_token: Some("linux-platform".into()),
            vad_model_path: Some(directory.path().join("missing.onnx")),
            asr_model_dir: None,
        })
        .await
        .unwrap();
        // Runtime port overrides are ephemeral; settings still require a nonzero port.
        handle.state.config.config.write().unwrap().server.port = handle.address().port();
        handle.state.config.refresh_committed_snapshot_for_test();
        let client = crate::http_client();
        let base = format!("http://{}", handle.address());
        assert_eq!(
            client
                .get(format!("{base}/api/capabilities"))
                .send()
                .await
                .unwrap()
                .status(),
            reqwest::StatusCode::UNAUTHORIZED
        );
        let request = |method, path: &str| {
            client
                .request(method, format!("{base}{path}"))
                .bearer_auth("linux-platform")
        };
        let capabilities: Value = request(reqwest::Method::GET, "/api/capabilities")
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(capabilities["inference"]["vad_cpu"]["available"], false);
        assert_eq!(
            capabilities["inference"]["local_translation"]["supported"],
            crate::platform_capabilities::local_translation_supported()
        );
        assert_eq!(
            capabilities["inference"]["local_translation"]["available"],
            false
        );
        assert_eq!(capabilities["chatbox"]["osc_send"]["supported"], true);
        assert_eq!(
            capabilities["audio"]["player_audio"]["supported"],
            crate::platform_capabilities::network_capture_supported()
        );
        assert_eq!(
            capabilities["chatbox"]["network_receive"]["supported"],
            crate::platform_capabilities::network_capture_supported()
        );
        let before: Value = request(reqwest::Method::GET, "/api/settings")
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        if !crate::platform_capabilities::network_capture_available() {
            let response = request(reqwest::Method::POST, "/api/capture/start")
                .json(&json!({}))
                .send()
                .await
                .unwrap();
            assert!(!response.status().is_success());
            assert_eq!(
                response.json::<Value>().await.unwrap()["code"],
                "platform.network_helper_missing"
            );
        }
        let response = request(reqwest::Method::POST, "/api/audio/microphone-test/start")
            .json(&json!({}))
            .send()
            .await
            .unwrap();
        assert!(!response.status().is_success());
        assert_eq!(
            response.json::<Value>().await.unwrap()["code"],
            "audio.microphone_test_disabled"
        );
        let preview: Value = request(reqwest::Method::POST, "/api/translations/preview")
            .json(&json!({"text": "hello", "source_language": "en", "target_language": "ja"}))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(
            preview["code"],
            if crate::platform_capabilities::local_translation_supported() {
                "translation.local_model_missing"
            } else {
                "platform.local_translation_unavailable"
            }
        );
        let mut selection = before.clone();
        selection["audio"]["output"]["player_audio"]["proximity"]["radius_m"] = json!(5.0);
        let saved: Value = request(reqwest::Method::PUT, "/api/settings")
            .json(&selection)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(
            saved["audio"]["output"]["player_audio"]["proximity"]["radius_m"],
            json!(5.0)
        );
        let mut repair = before.clone();
        repair["audio"]["output"]["trigger_threshold_dbfs"] = json!(-50.0);
        assert!(
            request(reqwest::Method::PUT, "/api/settings")
                .json(&repair)
                .send()
                .await
                .unwrap()
                .status()
                .is_success()
        );
        let after: Value = request(reqwest::Method::GET, "/api/settings")
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(
            before["audio"]["output"]["player_audio"],
            after["audio"]["output"]["player_audio"]
        );
        assert_eq!(before["vrchat_chatbox"], after["vrchat_chatbox"]);
        assert_eq!(before["translation"], after["translation"]);
        handle.shutdown().await.unwrap();
    }
}
