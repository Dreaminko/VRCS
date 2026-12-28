//! AnkiConnect facade: status probing, card creation and note updates.
//! The HTTP protocol and note rendering live in focused child modules while
//! this module keeps the public API stable.

use std::sync::Arc;

use serde_json::{Value, json};

use crate::config::AnkiConfig;
use crate::models::CardRequest;
use crate::ruby::RubyService;

mod client;
mod note;

use client::{discover, invoke};
use note::{build_note, build_note_with_ruby};

async fn render_note(
    card: &CardRequest,
    config: &AnkiConfig,
    ruby: Option<Arc<RubyService>>,
) -> Result<Value, AnkiError> {
    if let Some(ruby) = ruby {
        let card = card.clone();
        let config = config.clone();
        tokio::task::spawn_blocking(move || build_note_with_ruby(&card, &config, Some(&ruby)))
            .await
            .map_err(|error| AnkiError::unavailable(format!("Anki note rendering failed: {error}")))
    } else {
        Ok(build_note(card, config))
    }
}

#[derive(Debug)]
pub struct AnkiError {
    pub status_code: u16,
    pub code: &'static str,
    pub params: Value,
    pub message: String,
}

impl AnkiError {
    fn disabled() -> Self {
        Self {
            status_code: 403,
            code: "disabled",
            params: json!({}),
            message: "AnkiConnect integration is disabled".into(),
        }
    }

    fn unavailable(message: String) -> Self {
        Self {
            status_code: 503,
            code: "unavailable",
            params: json!({}),
            message,
        }
    }

    fn configuration(code: &'static str, params: Value, message: String) -> Self {
        Self {
            status_code: 422,
            code,
            params,
            message,
        }
    }

    fn duplicate(message: String) -> Self {
        Self {
            status_code: 409,
            code: "duplicate",
            params: json!({}),
            message,
        }
    }

    fn protocol(message: String) -> Self {
        Self {
            status_code: 502,
            code: "protocol_error",
            params: json!({}),
            message,
        }
    }

    fn with_params(mut self, params: Value) -> Self {
        self.params = params;
        self
    }
}

pub async fn status(client: &reqwest::Client, config: &AnkiConfig) -> Value {
    if !config.enabled {
        return json!({
            "connected": false,
            "version": null,
            "decks": [],
            "models": [],
            "fields": [],
            "configuration_valid": false,
            "error_code": "disabled",
            "status_code": "anki.disabled",
            "params": {},
            "detail": "AnkiConnect integration is disabled",
            "message": "AnkiConnect integration is disabled",
        });
    }
    match discover(client, config).await {
        Ok(discovery) => json!({
            "connected": true,
            "version": discovery.version,
            "decks": discovery.decks,
            "models": discovery.models,
            "fields": discovery.fields,
            "configuration_valid": discovery.configuration_valid,
            "error_code": discovery.error_code,
            "status_code": discovery.error_code
                .map(|code| format!("anki.{code}"))
                .unwrap_or_else(|| "anki.connected".into()),
            "params": discovery.params,
            "detail": discovery.message,
            "message": discovery.message,
        }),
        Err(error) => json!({
            "connected": false,
            "version": null,
            "decks": [],
            "models": [],
            "fields": [],
            "configuration_valid": false,
            "error_code": error.code,
            "status_code": format!("anki.{}", error.code),
            "params": error.params,
            "detail": error.message,
            "message": error.message,
        }),
    }
}

#[cfg(test)]
pub async fn create_card(
    client: &reqwest::Client,
    card: &CardRequest,
    config: &AnkiConfig,
    disabled: impl std::future::Future<Output = ()>,
) -> Result<i64, AnkiError> {
    create_card_with_ruby(client, card, config, None, disabled).await
}

pub async fn create_card_with_ruby(
    client: &reqwest::Client,
    card: &CardRequest,
    config: &AnkiConfig,
    ruby: Option<Arc<RubyService>>,
    disabled: impl std::future::Future<Output = ()>,
) -> Result<i64, AnkiError> {
    if !config.enabled {
        return Err(AnkiError::disabled());
    }
    let prepare = async {
        let discovery = discover(client, config).await?;
        if !discovery.configuration_valid {
            return Err(AnkiError::configuration(
                discovery.error_code.unwrap_or("invalid_configuration"),
                discovery.params,
                discovery.message,
            ));
        }
        let note = render_note(card, config, ruby).await?;
        let can_add = invoke(
            client,
            config,
            "canAddNotes",
            Some(json!({ "notes": [note] })),
        )
        .await?;
        let Some(flags) = can_add.as_array() else {
            return Err(AnkiError::protocol(
                "AnkiConnect returned an invalid card validation result".into(),
            ));
        };
        if flags.len() != 1 || flags[0].as_bool() != Some(true) {
            if flags.len() == 1 && flags[0].as_bool() == Some(false) {
                return Err(AnkiError::duplicate(
                    "This note already exists and was not added again".into(),
                ));
            }
            return Err(AnkiError::protocol(
                "AnkiConnect returned an invalid card validation result".into(),
            ));
        }
        Ok::<_, AnkiError>(note)
    };
    let note = tokio::select! {
        biased;
        _ = disabled => return Err(AnkiError::disabled()),
        note = prepare => note?,
    };
    let result = match invoke(client, config, "addNote", Some(json!({ "note": note }))).await {
        Ok(result) => result,
        Err(error)
            if error.code == "protocol_error"
                && error.message.to_lowercase().contains("duplicate") =>
        {
            return Err(AnkiError::duplicate(
                "This note already exists and was not added again".into(),
            ));
        }
        Err(error) => return Err(error),
    };
    result
        .as_i64()
        .ok_or_else(|| AnkiError::protocol("AnkiConnect did not return a valid note ID".into()))
}

/// Overwrites an exported note's fields with card content; returns `Ok(false)` if the note was deleted in Anki.
#[cfg(test)]
pub async fn update_card(
    client: &reqwest::Client,
    card: &CardRequest,
    config: &AnkiConfig,
    note_id: i64,
    disabled: impl std::future::Future<Output = ()>,
) -> Result<bool, AnkiError> {
    update_card_with_ruby(client, card, config, note_id, None, disabled).await
}

/// Overwrites an exported note's fields with optional Ruby furigana rendering; returns `Ok(false)` if the note was deleted in Anki.
pub async fn update_card_with_ruby(
    client: &reqwest::Client,
    card: &CardRequest,
    config: &AnkiConfig,
    note_id: i64,
    ruby: Option<Arc<RubyService>>,
    disabled: impl std::future::Future<Output = ()>,
) -> Result<bool, AnkiError> {
    if !config.enabled {
        return Err(AnkiError::disabled());
    }
    if config.front_field.trim().is_empty() || config.back_field.trim().is_empty() {
        return Err(AnkiError::configuration(
            "unconfigured",
            json!({}),
            "Select front and back Anki fields before updating cards".into(),
        ));
    }
    if config.front_field == config.back_field {
        return Err(AnkiError::configuration(
            "duplicate_field_mapping",
            json!({
                "front_field": config.front_field,
                "back_field": config.back_field,
            }),
            "Front and back cannot map to the same field".into(),
        ));
    }
    let prepare = async {
        let info = invoke(
            client,
            config,
            "notesInfo",
            Some(json!({ "notes": [note_id] })),
        )
        .await?;
        if info[0].get("noteId").is_none() {
            return Ok(None);
        }
        let note_fields = info[0]["fields"].as_object().ok_or_else(|| {
            AnkiError::protocol("AnkiConnect returned invalid note fields".into())
        })?;
        let missing: Vec<&str> = [&config.front_field, &config.back_field]
            .into_iter()
            .filter(|name| !note_fields.contains_key(name.as_str()))
            .map(String::as_str)
            .collect();
        if !missing.is_empty() {
            let model = info[0]["modelName"].as_str().unwrap_or(&config.model);
            return Err(AnkiError::configuration(
                "missing_field",
                json!({ "model": model, "fields": missing }),
                format!(
                    "Note type '{model}' is missing fields: {}",
                    missing.join(", ")
                ),
            ));
        }
        let rendered = render_note(card, config, ruby).await?;
        Ok::<_, AnkiError>(Some(rendered["fields"].clone()))
    };
    let fields = tokio::select! {
        biased;
        _ = disabled => return Err(AnkiError::disabled()),
        fields = prepare => match fields? {
            Some(fields) => fields,
            None => return Ok(false),
        },
    };
    invoke(
        client,
        config,
        "updateNoteFields",
        Some(json!({ "note": { "id": note_id, "fields": fields } })),
    )
    .await?;
    Ok(true)
}

pub fn client() -> reqwest::Client {
    client::http_client()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn disabled_integration_skips_status_checks_and_card_creation() {
        let config = AnkiConfig {
            enabled: false,
            ..AnkiConfig::default()
        };
        let http = client();

        let status = status(&http, &config).await;
        assert_eq!(status["status_code"], "anki.disabled");
        assert_eq!(status["connected"], false);

        let card = CardRequest {
            card_type: None,
            term: "学ぶ".into(),
            definition: "学习".into(),
            context: String::new(),
            reading: None,
            dictionary: None,
            language: None,
            labels: None,
            fill_blank: None,
        };
        let error = create_card(&http, &card, &config, std::future::pending())
            .await
            .unwrap_err();
        assert_eq!(error.code, "disabled");
        assert_eq!(error.status_code, 403);
    }
    #[tokio::test]
    async fn feature_switches_stop_anki_preparation_but_keep_a_sent_note_receipt() {
        use axum::{Json, Router, routing::post};
        use std::sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        };
        for stop_at in ["canAddNotes", "addNote"] {
            let reached = Arc::new(tokio::sync::Notify::new());
            let release = Arc::new(tokio::sync::Notify::new());
            let added = Arc::new(AtomicUsize::new(0));
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let config = AnkiConfig {
                enabled: true,
                port: listener.local_addr().unwrap().port(),
                deck: "VRCS".into(),
                model: "Basic".into(),
                front_field: "Front".into(),
                back_field: "Back".into(),
            };
            let handler_config = config.clone();
            let handler_reached = reached.clone();
            let handler_release = release.clone();
            let handler_added = added.clone();
            let router = Router::new().route(
                "/",
                post(move |Json(body): Json<Value>| {
                    let config = handler_config.clone();
                    let reached = handler_reached.clone();
                    let release = handler_release.clone();
                    let added = handler_added.clone();
                    async move {
                        let action = body["action"].as_str().unwrap();
                        if action == "addNote" {
                            added.fetch_add(1, Ordering::SeqCst);
                        }
                        if action == stop_at {
                            reached.notify_one();
                            release.notified().await;
                        }
                        let result = match action {
                            "version" => json!(6),
                            "multi" => json!([[config.deck], [config.model]]),
                            "modelFieldNames" => json!([config.front_field, config.back_field]),
                            "canAddNotes" => json!([true]),
                            "addNote" => json!(123),
                            _ => panic!("Unexpected Anki action: {action}"),
                        };
                        Json(json!({"result": result, "error": null}))
                    }
                }),
            );
            let server = tokio::spawn(async move {
                axum::serve(listener, router).await.unwrap();
            });
            let (disabled_tx, mut disabled_rx) = tokio::sync::watch::channel(false);
            let task = tokio::spawn(async move {
                let card = CardRequest {
                    card_type: None,
                    term: "test".into(),
                    definition: "definition".into(),
                    context: String::new(),
                    reading: None,
                    dictionary: None,
                    language: None,
                    labels: None,
                    fill_blank: None,
                };
                create_card(&client(), &card, &config, async move {
                    let _ = disabled_rx.wait_for(|disabled| *disabled).await;
                })
                .await
            });
            tokio::time::timeout(std::time::Duration::from_secs(5), reached.notified())
                .await
                .unwrap();
            disabled_tx.send_replace(true);
            release.notify_one();
            let result = tokio::time::timeout(std::time::Duration::from_secs(5), task)
                .await
                .unwrap()
                .unwrap();
            if stop_at == "canAddNotes" {
                assert_eq!(result.unwrap_err().code, "disabled");
                assert_eq!(added.load(Ordering::SeqCst), 0);
            } else {
                assert_eq!(result.unwrap(), 123);
                assert_eq!(added.load(Ordering::SeqCst), 1);
            }
            server.abort();
        }
    }

    #[tokio::test]
    async fn update_card_validates_existing_fields_before_writing() {
        use axum::{Json, Router, routing::post};
        use std::sync::{Arc, Mutex};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let config = AnkiConfig {
            enabled: true,
            port: listener.local_addr().unwrap().port(),
            deck: "VRCS".into(),
            model: "Basic".into(),
            front_field: "Front".into(),
            back_field: "Back".into(),
        };
        let updates = Arc::new(Mutex::new(Vec::<Value>::new()));
        let handler_updates = updates.clone();
        let router = Router::new().route(
            "/",
            post(move |Json(body): Json<Value>| {
                let updates = handler_updates.clone();
                async move {
                    let result = match body["action"].as_str().unwrap() {
                        "notesInfo" if body["params"]["notes"][0] == 7 => {
                            json!([{
                                "noteId": 7,
                                "modelName": "Basic",
                                "fields": {
                                    "Front": { "value": "old front", "order": 0 },
                                    "Back": { "value": "old back", "order": 1 }
                                }
                            }])
                        }
                        "notesInfo" => json!([{}]),
                        "updateNoteFields" => {
                            updates.lock().unwrap().push(body["params"]["note"].clone());
                            Value::Null
                        }
                        action => panic!("Unexpected Anki action: {action}"),
                    };
                    Json(json!({"result": result, "error": null}))
                }
            }),
        );
        let server = tokio::spawn(async move {
            axum::serve(listener, router).await.unwrap();
        });
        let card = CardRequest {
            card_type: None,
            term: "学ぶ".into(),
            definition: "updated definition".into(),
            context: String::new(),
            reading: None,
            dictionary: None,
            language: None,
            labels: None,
            fill_blank: None,
        };
        let http = client();

        assert!(
            update_card(&http, &card, &config, 7, std::future::pending())
                .await
                .unwrap()
        );
        assert!(
            !update_card(&http, &card, &config, 8, std::future::pending())
                .await
                .unwrap()
        );
        for (front, back, code) in [
            ("Prompt", "Back", "missing_field"),
            ("Front", "Answer", "missing_field"),
            ("Front", "Front", "duplicate_field_mapping"),
        ] {
            let changed = AnkiConfig {
                front_field: front.into(),
                back_field: back.into(),
                ..config.clone()
            };
            let error = update_card(&http, &card, &changed, 7, std::future::pending())
                .await
                .unwrap_err();
            assert_eq!(error.code, code);
            assert_eq!(error.status_code, 422);
            if code == "missing_field" {
                assert_eq!(error.params["model"], "Basic");
            }
        }
        let updates = updates.lock().unwrap().clone();
        assert_eq!(updates.len(), 1);
        assert_eq!(updates[0]["id"], 7);
        assert_eq!(updates[0]["fields"], build_note(&card, &config)["fields"]);
        server.abort();
    }

    #[tokio::test]
    async fn empty_default_anki_config_reports_unconfigured_without_missing_basic_error() {
        use axum::{Json, Router, routing::post};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let config = AnkiConfig {
            enabled: true,
            port: listener.local_addr().unwrap().port(),
            ..AnkiConfig::default()
        };
        let router = Router::new().route(
            "/",
            post(move |Json(body): Json<Value>| async move {
                let result = match body["action"].as_str().unwrap() {
                    "version" => json!(6),
                    "multi" => json!([["Par défaut"], ["Basique", "Texte à trous"]]),
                    action => panic!("Unexpected Anki action for unconfigured defaults: {action}"),
                };
                Json(json!({ "result": result, "error": null }))
            }),
        );
        let server = tokio::spawn(async move {
            axum::serve(listener, router).await.unwrap();
        });

        let state = status(&client(), &config).await;
        assert_eq!(state["connected"], true);
        assert_eq!(state["configuration_valid"], false);
        assert_eq!(state["error_code"], "unconfigured");
        assert_eq!(state["status_code"], "anki.unconfigured");
        assert_eq!(state["decks"], json!(["Par défaut"]));
        assert_eq!(state["models"], json!(["Basique", "Texte à trous"]));
        assert_eq!(state["fields"], json!([]));
        server.abort();
    }
}
