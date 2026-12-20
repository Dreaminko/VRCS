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
    let ocr = state.config.local_ocr.execution_status();
    let managed = platform::managed_inference_supported();
    let local_translation_supported = platform::local_translation_supported();
    let network_capture_supported = platform::network_capture_supported();
    let qwen_package = managed.then(|| {
        state
            .config
            .config
            .read()
            .expect("config lock")
            .asr
            .managed_qwen
            .package_id
            .clone()
    });
    let qwen_runtime = Arc::clone(&state.capture.qwen_runtime);
    let model_manager = Arc::clone(&state.capture.model_manager);
    let local_translation_models = Arc::clone(&state.content.local_translation_models);
    let local_llama_models = Arc::clone(&state.content.local_llama_models);

    let (
        (microphone, system_output, audio_reason),
        qwen,
        plamo,
        (credentials_available, credentials_reason),
        network_capture_available,
        qwen_executable_available,
        qwen_model_installed,
        local_translation_installed,
        local_llama_models_ready,
    ) = tokio::join!(
        probe_audio(crate::audio::list_devices),
        state.capture.qwen_runtime.snapshot(),
        state.content.plamo_runtime.snapshot(),
        probe_credentials(crate::credentials::storage_capability),
        probe_network_capture(
            network_capture_supported,
            platform::network_capture_available
        ),
        probe_qwen_executable(managed, move || {
            qwen_runtime
                .executable_path()
                .is_ok_and(|path| path.is_file())
        }),
        probe_qwen_model_installed(qwen_package, move |package| {
            model_manager
                .describe_qwen(&package)
                .map(|model| model.status == "installed")
        }),
        probe_local_translation_installed(managed && local_translation_supported, move || {
            let model = local_translation_models.status();
            model.status == "installed" && model.license_accepted
        }),
        probe_local_llama_ready(managed, move || local_llama_models.has_ready()),
    );

    let qwen_installed = managed && qwen_executable_available && qwen_model_installed;
    let local_installed = managed && plamo.runtime_available && local_translation_installed;
    let local_llama_runtime_available = managed && qwen_executable_available;
    let local_llama_ready = local_llama_runtime_available && local_llama_models_ready;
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

async fn probe_audio<F>(list_devices: F) -> (bool, bool, &'static str)
where
    F: FnOnce() -> Result<Vec<crate::models::AudioDevice>, crate::audio::AudioError>
        + Send
        + 'static,
{
    if cfg!(any(windows, target_os = "linux", target_os = "macos")) {
        match tokio::task::spawn_blocking(list_devices).await {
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
    }
}

async fn probe_credentials<F>(check: F) -> (bool, Option<&'static str>)
where
    F: FnOnce() -> (bool, Option<&'static str>) + Send + 'static,
{
    match tokio::task::spawn_blocking(check).await {
        Ok(capability) => capability,
        Err(error) => {
            tracing::warn!(%error, "Credential storage capability probe failed");
            (false, Some("credentials.no_service"))
        }
    }
}

async fn probe_network_capture<F>(supported: bool, check: F) -> bool
where
    F: FnOnce() -> bool + Send + 'static,
{
    if !supported {
        return false;
    }
    match tokio::task::spawn_blocking(check).await {
        Ok(available) => available,
        Err(error) => {
            tracing::warn!(%error, "Network capture capability probe failed");
            false
        }
    }
}

async fn probe_qwen_executable<F>(managed: bool, check: F) -> bool
where
    F: FnOnce() -> bool + Send + 'static,
{
    if !managed {
        return false;
    }
    match tokio::task::spawn_blocking(check).await {
        Ok(available) => available,
        Err(error) => {
            tracing::warn!(%error, "Qwen runtime executable capability probe failed");
            false
        }
    }
}

async fn probe_qwen_model_installed<F>(package: Option<String>, describe: F) -> bool
where
    F: FnOnce(String) -> Result<bool, String> + Send + 'static,
{
    let Some(package) = package else {
        return false;
    };
    match tokio::task::spawn_blocking(move || describe(package)).await {
        Ok(Ok(installed)) => installed,
        Ok(Err(error)) => {
            tracing::warn!(%error, "Failed to inspect Qwen model status");
            false
        }
        Err(error) => {
            tracing::warn!(%error, "Qwen model capability probe failed");
            false
        }
    }
}

async fn probe_local_translation_installed<F>(enabled: bool, check: F) -> bool
where
    F: FnOnce() -> bool + Send + 'static,
{
    if !enabled {
        return false;
    }
    match tokio::task::spawn_blocking(check).await {
        Ok(installed) => installed,
        Err(error) => {
            tracing::warn!(%error, "Local translation capability probe failed");
            false
        }
    }
}

async fn probe_local_llama_ready<F>(managed: bool, check: F) -> bool
where
    F: FnOnce() -> bool + Send + 'static,
{
    if !managed {
        return false;
    }
    match tokio::task::spawn_blocking(check).await {
        Ok(ready) => ready,
        Err(error) => {
            tracing::warn!(%error, "Custom local model capability probe failed");
            false
        }
    }
}

#[cfg(test)]
mod probe_tests {
    use std::sync::{Arc, Barrier};
    use std::time::Duration;

    use super::*;

    #[tokio::test]
    async fn blocking_capability_probes_run_concurrently_on_blocking_pool() {
        let barrier = Arc::new(Barrier::new(5));
        let b1 = Arc::clone(&barrier);
        let b2 = Arc::clone(&barrier);
        let b3 = Arc::clone(&barrier);
        let b4 = Arc::clone(&barrier);
        let b5 = Arc::clone(&barrier);

        let (creds, net, qwen_exec, local_trans, local_llama) =
            tokio::time::timeout(Duration::from_secs(5), async move {
                tokio::join!(
                    probe_credentials(move || {
                        b1.wait();
                        (true, None)
                    }),
                    probe_network_capture(true, move || {
                        b2.wait();
                        true
                    }),
                    probe_qwen_executable(true, move || {
                        b3.wait();
                        true
                    }),
                    probe_local_translation_installed(true, move || {
                        b4.wait();
                        true
                    }),
                    probe_local_llama_ready(true, move || {
                        b5.wait();
                        true
                    }),
                )
            })
            .await
            .expect("probes should execute concurrently without deadlocking");

        assert_eq!(creds, (true, None));
        assert!(net);
        assert!(qwen_exec);
        assert!(local_trans);
        assert!(local_llama);
    }

    #[tokio::test]
    async fn capability_probes_preserve_fallbacks_on_error_and_panic() {
        let audio_panic = probe_audio(
            || -> Result<Vec<crate::models::AudioDevice>, crate::audio::AudioError> {
                panic!("audio probe panic");
            },
        )
        .await;
        if cfg!(any(windows, target_os = "linux", target_os = "macos")) {
            assert_eq!(audio_panic, (false, false, "audio.device_task_failed"));
        } else {
            assert_eq!(audio_panic, (false, false, platform::AUDIO_UNAVAILABLE));
        }

        let creds_panic = probe_credentials(|| -> (bool, Option<&'static str>) {
            panic!("credentials probe panic");
        })
        .await;
        assert_eq!(creds_panic, (false, Some("credentials.no_service")));

        assert!(!probe_network_capture(true, || -> bool { panic!("network panic") }).await);
        assert!(!probe_network_capture(false, || -> bool { panic!("should not run") }).await);

        assert!(!probe_qwen_executable(true, || -> bool { panic!("qwen exec panic") }).await);
        assert!(!probe_qwen_executable(false, || -> bool { panic!("should not run") }).await);

        assert!(!probe_qwen_model_installed(Some("pkg".into()), |_| Err("missing".into())).await);
        assert!(
            !probe_qwen_model_installed(Some("pkg".into()), |_| -> Result<bool, String> {
                panic!("qwen model panic");
            })
            .await
        );
        assert!(
            !probe_qwen_model_installed(None, |_| -> Result<bool, String> {
                panic!("should not run");
            })
            .await
        );

        assert!(
            !probe_local_translation_installed(true, || -> bool { panic!("plamo panic") }).await
        );
        assert!(
            !probe_local_translation_installed(false, || -> bool { panic!("should not run") })
                .await
        );

        assert!(!probe_local_llama_ready(true, || -> bool { panic!("llama panic") }).await);
        assert!(!probe_local_llama_ready(false, || -> bool { panic!("should not run") }).await);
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
