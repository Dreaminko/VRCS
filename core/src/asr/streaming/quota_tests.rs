use super::tests::{json_frame, socket_pair};
use super::*;
use serde_json::json;

#[tokio::test]
async fn qwen_free_tier_denial_survives_the_close_before_session_updated() {
    let (mut client, mut server) = socket_pair().await;
    let initialize = initialize_socket(
        Provider::Qwen,
        &mut client,
        json!({"type": "session.update"}),
    );
    let reject = async {
        server.next().await.unwrap().unwrap();
        server
            .send(json_frame(json!({"type": "session.created"}), false))
            .await
            .unwrap();
        server
            .send(json_frame(
                json!({"code": alibaba_quota::PROVIDER_CODE, "message": "free quota exhausted"}),
                false,
            ))
            .await
            .unwrap();
        server.close(None).await.unwrap();
    };
    let (result, ()) = tokio::join!(initialize, reject);
    assert_eq!(result.unwrap_err(), alibaba_quota::PROVIDER_CODE);
}

#[tokio::test]
async fn fun_asr_free_tier_denial_after_audio_stops_reconnecting() {
    let (socket, mut server) = socket_pair().await;
    let config = AsrConfig {
        backend: providers::SERVICE_FUN_ASR_REALTIME.into(),
        ..Default::default()
    };
    let model = config.service_settings[&config.backend].model.clone();
    let profile = ApiProfile {
        name: "Test profile".into(),
        ..Default::default()
    };
    let (audio_tx, audio) = mpsc::channel(4);
    let (events, mut received) = mpsc::channel(4);
    let (_stop_tx, stop) = watch::channel(false);
    let worker = run_with_reconnect(
        Provider::FunAsr,
        config,
        profile,
        0.4,
        "mock-key".into(),
        socket,
        Some("test-task".into()),
        audio,
        events,
        stop,
    );
    let driver = async {
        audio_tx
            .send(StreamingInput::AudioActivity(
                super::super::share_audio(vec![0.1; 1600]),
                true,
            ))
            .await
            .unwrap();
        assert!(matches!(
            server.next().await.unwrap().unwrap(),
            Message::Binary(_)
        ));
        server.send(json_frame(json!({"header": {"event": "task-failed", "error_code": alibaba_quota::PROVIDER_CODE}}), true)).await.unwrap();
        let Some(CloudEvent::Failed {
            code,
            detail,
            reset_session,
            ..
        }) = received.recv().await
        else {
            panic!("expected a terminal error")
        };
        assert_eq!(code, alibaba_quota::ERROR_CODE);
        assert_eq!(
            detail,
            format!("{}: Test profile / {model}", alibaba_quota::PROVIDER_CODE)
        );
        assert!(reset_session);
        assert!(
            received.recv().await.is_none(),
            "the failed session must exit without retrying"
        );
    };
    tokio::time::timeout(Duration::from_secs(2), async {
        tokio::join!(worker, driver);
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn fun_asr_connection_test_checks_quota_after_sending_silence() {
    for (reply, expected) in [
        (
            Some(
                json!({"header": {"event": "task-failed", "error_code": alibaba_quota::PROVIDER_CODE}}),
            ),
            Some(alibaba_quota::PROVIDER_CODE),
        ),
        (Some(json!({"header": {"event": "task-finished"}})), None),
        (None, Some("closed the connection")),
    ] {
        let (mut client, mut server) = socket_pair().await;
        let config = AsrConfig {
            backend: providers::SERVICE_FUN_ASR_REALTIME.into(),
            ..Default::default()
        };
        let probe = probe_fun_asr(
            Provider::FunAsr,
            &mut client,
            &config,
            Some("test-task"),
            Duration::from_secs(2),
        );
        let respond = async {
            let Message::Binary(pcm) = server.next().await.unwrap().unwrap() else {
                panic!("expected a silent PCM packet")
            };
            assert_eq!(pcm.len(), 3200);
            assert!(pcm.iter().all(|sample| *sample == 0));
            let finish = server.next().await.unwrap().unwrap().into_text().unwrap();
            assert_eq!(
                serde_json::from_str::<Value>(&finish).unwrap()["header"]["action"],
                "finish-task"
            );
            if let Some(event) = reply {
                server.send(json_frame(event, false)).await.unwrap();
            }
            server.close(None).await.unwrap();
        };
        let (result, ()) = tokio::join!(probe, respond);
        if let Some(expected) = expected {
            assert!(result.unwrap_err().contains(expected));
        } else {
            result.unwrap();
        }
    }
}

#[test]
fn free_tier_detection_requires_an_alibaba_error_code() {
    let nested = json!({"type":"error", "error":{"code": alibaba_quota::PROVIDER_CODE}});
    assert!(Provider::Qwen.free_tier_exhausted(&nested));
    assert!(!Provider::OpenAi.free_tier_exhausted(&nested));
    for other in [
        json!({"status":403, "message": alibaba_quota::PROVIDER_CODE}),
        json!({"error":{"code":"Throttling.RateQuota"}}),
        json!({"code":"InvalidApiKey"}),
        json!({"code":"AllocationQuota.FreeTierOnly.Other"}),
    ] {
        assert!(!Provider::Qwen.free_tier_exhausted(&other));
    }
}

#[tokio::test]
async fn qwen_rate_close_is_shared_with_new_tracks_and_stop_cancels_reconnect_wait() {
    use tokio_tungstenite::tungstenite::protocol::{CloseFrame, frame::coding::CloseCode};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}", listener.local_addr().unwrap());
    let profile = ApiProfile {
        provider: providers::QWEN_AI_PROVIDER.into(),
        ..Default::default()
    };
    let mut config = AsrConfig {
        backend: providers::SERVICE_QWEN_LIVE_TRANSLATE.into(),
        single_speaker: true,
        live_translation_target: Some("zh".into()),
        api_profiles: vec![profile.clone()],
        active_profile_id: Some(profile.id.clone()),
        ..Default::default()
    };
    config
        .service_settings
        .get_mut(&config.backend)
        .unwrap()
        .model = format!(
        "qwen3.8-livetranslate-flash-realtime-test-{}",
        uuid::Uuid::new_v4()
    );
    TEST_CONNECT_URL
        .scope(url, async {
            let connect = connect_initialized(
                Provider::QwenLiveTranslate,
                &config,
                &profile,
                0.4,
                "mock-key",
            );
            let server = async {
                let (stream, _) = listener.accept().await.unwrap();
                let mut socket = tokio_tungstenite::accept_async(stream).await.unwrap();
                socket
                    .send(Message::Text(
                        serde_json::json!({"type":"session.created"})
                            .to_string()
                            .into(),
                    ))
                    .await
                    .unwrap();
                socket.next().await.unwrap().unwrap();
                socket
                    .send(Message::Text(
                        serde_json::json!({"type":"session.updated"})
                            .to_string()
                            .into(),
                    ))
                    .await
                    .unwrap();
                socket
            };
            let (client, mut server) = tokio::join!(connect, server);
            let (socket, task_id) = client.unwrap();
            let (audio_tx, audio_rx) = mpsc::channel(32);
            let (event_tx, mut events) = mpsc::channel(32);
            let (stop_tx, stop_rx) = watch::channel(false);
            let worker = run_with_reconnect(
                Provider::QwenLiveTranslate,
                config.clone(),
                profile.clone(),
                0.4,
                "mock-key".into(),
                socket,
                task_id,
                audio_rx,
                event_tx,
                stop_rx,
            );
            let driver = async {
                audio_tx
                    .send(StreamingInput::AudioActivity(
                        super::super::share_audio(vec![0.1; 1600]),
                        true,
                    ))
                    .await
                    .unwrap();
                server.next().await.unwrap().unwrap();
                server
                    .send(Message::Close(Some(CloseFrame {
                        code: CloseCode::Invalid,
                        reason: "Requests rate limit exceeded, please try again later.".into(),
                    })))
                    .await
                    .unwrap();
                let Some(CloudEvent::Failed { detail, .. }) = events.recv().await else {
                    panic!("expected cloud failure")
                };
                assert!(detail.contains("1007") && detail.contains("Requests rate limit"));
                audio_tx
                    .send(StreamingInput::AudioActivity(
                        super::super::share_audio(vec![0.1; 1600]),
                        true,
                    ))
                    .await
                    .unwrap();
                let (commit_tx, commit_rx) = oneshot::channel();
                audio_tx
                    .send(StreamingInput::Commit(commit_tx))
                    .await
                    .unwrap();
                assert_eq!(
                    tokio::time::timeout(Duration::from_millis(200), commit_rx)
                        .await
                        .unwrap()
                        .unwrap(),
                    Ok(())
                );
                // A different player cannot bypass the same account/model gate.
                assert!(
                    tokio::time::timeout(
                        Duration::from_millis(100),
                        connect_initialized(
                            Provider::QwenLiveTranslate,
                            &config,
                            &profile,
                            0.4,
                            "mock-key"
                        )
                    )
                    .await
                    .is_err()
                );
                assert!(
                    tokio::time::timeout(Duration::from_millis(30), listener.accept())
                        .await
                        .is_err()
                );
                stop_tx.send(true).unwrap();
            };
            tokio::time::timeout(Duration::from_secs(2), async {
                tokio::join!(worker, driver);
            })
            .await
            .unwrap();
        })
        .await;
}
