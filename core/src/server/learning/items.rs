use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::learning::{
    CreateLearningItem, LearningItem, LearningItemSummary, LearningKind, LearningStatus,
    PatchLearningItem,
};

use super::super::{ApiResult, ServiceContext, api_error};
use super::helpers::{
    learning_db_call, learning_db_error, learning_db_read_call, learning_not_found,
    learning_validation_error, load_item, validate_id,
};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::server) struct LearningListQuery {
    #[serde(default)]
    limit: Option<u32>,
    #[serde(default)]
    before_id: Option<i64>,
    #[serde(default)]
    status: Option<LearningStatus>,
    #[serde(default)]
    kind: Option<LearningKind>,
    #[serde(default)]
    q: Option<String>,
}

pub(in crate::server) async fn learning_items(
    State(state): State<ServiceContext>,
    Query(query): Query<LearningListQuery>,
) -> ApiResult<Json<Vec<LearningItemSummary>>> {
    let limit = query.limit.unwrap_or(100);
    if !(1..=500).contains(&limit) {
        return Err(api_error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "learning.invalid_limit",
            "limit must be between 1 and 500",
        ));
    }
    if query.before_id.is_some_and(|id| id <= 0) {
        return Err(api_error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "learning.invalid_before_id",
            "before_id must be a positive integer",
        ));
    }
    let search = query
        .q
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    if search
        .as_deref()
        .is_some_and(|value| value.chars().count() > 200)
    {
        return Err(learning_validation_error(
            "q cannot exceed 200 characters".into(),
        ));
    }
    let items = learning_db_read_call(&state, move |db| {
        db.learning_item_summaries_filtered(
            limit,
            query.before_id,
            query.status,
            query.kind,
            search.as_deref(),
        )
    })
    .await
    .map_err(learning_db_error)?;
    Ok(Json(items))
}

pub(in crate::server) async fn learning_item_get(
    State(state): State<ServiceContext>,
    Path(id): Path<i64>,
) -> ApiResult<Json<LearningItem>> {
    validate_id(id)?;
    let item = load_item(&state, id).await?;
    Ok(Json(item))
}

pub(in crate::server) async fn learning_capture_keys(
    State(state): State<ServiceContext>,
) -> ApiResult<Json<Value>> {
    let keys = learning_db_read_call(&state, |db| db.learning_capture_keys())
        .await
        .map_err(learning_db_error)?;
    Ok(Json(json!({ "keys": keys })))
}

pub(in crate::server) async fn learning_item_create(
    State(state): State<ServiceContext>,
    Json(input): Json<CreateLearningItem>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    let item = learning_db_call(&state, move |db| db.create_learning_item(input))
        .await
        .map_err(learning_db_error)?;
    Ok((StatusCode::CREATED, Json(json!(item))))
}

pub(in crate::server) async fn learning_item_patch(
    State(state): State<ServiceContext>,
    Path(id): Path<i64>,
    Json(patch): Json<PatchLearningItem>,
) -> ApiResult<Json<Value>> {
    validate_id(id)?;
    let item = learning_db_call(&state, move |db| db.patch_learning_item(id, patch))
        .await
        .map_err(learning_db_error)?
        .ok_or_else(|| learning_not_found(id))?;
    Ok(Json(json!(item)))
}

pub(in crate::server) async fn learning_item_archive(
    State(state): State<ServiceContext>,
    Path(id): Path<i64>,
) -> ApiResult<Json<Value>> {
    validate_id(id)?;
    let item = learning_db_call(&state, move |db| db.archive_learning_item(id))
        .await
        .map_err(learning_db_error)?
        .ok_or_else(|| learning_not_found(id))?;
    Ok(Json(json!(item)))
}

pub(in crate::server) async fn learning_item_restore(
    State(state): State<ServiceContext>,
    Path(id): Path<i64>,
) -> ApiResult<Json<Value>> {
    validate_id(id)?;
    let item = learning_db_call(&state, move |db| db.restore_learning_item(id))
        .await
        .map_err(learning_db_error)?
        .ok_or_else(|| learning_not_found(id))?;
    Ok(Json(json!(item)))
}

pub(in crate::server) async fn learning_item_delete(
    State(state): State<ServiceContext>,
    Path(id): Path<i64>,
) -> ApiResult<Json<Value>> {
    validate_id(id)?;
    let deleted = learning_db_call(&state, move |db| db.delete_learning_item(id))
        .await
        .map_err(learning_db_error)?;
    if !deleted {
        return Err(learning_not_found(id));
    }
    Ok(Json(json!({ "deleted": true })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn learning_items_returns_summaries_and_get_endpoint_returns_full_detail() {
        let directory = tempfile::tempdir().unwrap();
        let handle = crate::start(crate::CoreOptions {
            config_path: directory.path().join("config.json"),
            host: Some("127.0.0.1".into()),
            port: Some(0),
            session_token: Some("summary-detail-test".into()),
            vad_model_path: Some(directory.path().join("missing.onnx")),
            asr_model_dir: None,
        })
        .await
        .unwrap();
        let state = ServiceContext::from_app(&handle.state);
        let created = learning_db_call(&state, |db| {
            let item = db.create_learning_item(CreateLearningItem {
                kind: LearningKind::Word,
                source_text: "猫が魚を食べる".into(),
                working_text: Some("猫が魚を食べる".into()),
                selected_text: Some("食べる".into()),
                source_translation: Some("The cat eats fish".into()),
                source_language: Some("ja".into()),
                source_translation_language: Some("en".into()),
                source_subtitle_ids: vec![11],
                dictionary_entries: vec![crate::models::DictionaryEntry {
                    term: "食べる".into(),
                    language: "ja".into(),
                    definition: "to eat".into(),
                    reading: Some("たべる".into()),
                    dictionary: Some("JMdict".into()),
                }],
            })?;
            let analyzed = db
                .save_learning_analysis(
                    &item,
                    crate::learning::LearningAnalysis {
                        task_type: crate::learning::AnalysisTaskType::ContextualWordExplanation,
                        summary: "Verb meaning to eat".into(),
                        sentence_translation: Some("The cat eats fish.".into()),
                        current_meaning: Some("to eat".into()),
                        reading: Some("たべる".into()),
                        base_form: Some("食べる".into()),
                        part_of_speech: Some("verb".into()),
                        register: Some("plain".into()),
                        segments: Vec::new(),
                        grammar_points: Vec::new(),
                        uncertainties: Vec::new(),
                        memory_tip: Some("Ichidan verb".into()),
                        examples: Vec::new(),
                        custom_blocks: Vec::new(),
                        confidence: crate::learning::AnalysisConfidence::High,
                        provider: "openai".into(),
                        model: "gpt-4o-mini".into(),
                        prompt_version: "v1".into(),
                    },
                )?
                .unwrap();
            let draft = crate::learning::LearningCardDraft {
                card_type: crate::learning::LearningCardType::Vocabulary,
                template_id: None,
                term: "食べる".into(),
                reading: Some("たべる".into()),
                definition: "to eat".into(),
                context: "猫が魚を食べる".into(),
                dictionary: Some("JMdict".into()),
                language: Some("ja".into()),
                fill_blank: None,
            };
            Ok(db.save_learning_draft(&analyzed, draft)?.unwrap())
        })
        .await
        .unwrap();

        let client = crate::http_client();
        let base = format!("http://{}", handle.address());

        // List endpoint returns summaries without heavy blobs.
        let list_resp = client
            .get(format!("{base}/api/learning/items"))
            .bearer_auth("summary-detail-test")
            .send()
            .await
            .unwrap();
        assert_eq!(list_resp.status(), reqwest::StatusCode::OK);
        let list_body: Vec<Value> = list_resp.json().await.unwrap();
        assert_eq!(list_body.len(), 1);
        let summary_obj = list_body[0].as_object().unwrap();
        assert_eq!(summary_obj["id"], json!(created.id));
        assert_eq!(
            summary_obj["analysis_summary"],
            json!("Verb meaning to eat")
        );
        assert_eq!(summary_obj["has_analysis"], json!(true));
        assert_eq!(summary_obj["has_draft"], json!(true));
        assert!(!summary_obj.contains_key("dictionary_entries"));
        assert!(!summary_obj.contains_key("analysis"));
        assert!(!summary_obj.contains_key("draft"));
        assert!(!summary_obj.contains_key("source_subtitle_ids"));

        // Detail endpoint returns full LearningItem for existing ID.
        let detail_resp = client
            .get(format!("{base}/api/learning/items/{}", created.id))
            .bearer_auth("summary-detail-test")
            .send()
            .await
            .unwrap();
        assert_eq!(detail_resp.status(), reqwest::StatusCode::OK);
        let detail: LearningItem = detail_resp.json().await.unwrap();
        assert_eq!(detail.id, created.id);
        assert_eq!(detail.source_subtitle_ids, vec![11]);
        assert_eq!(detail.dictionary_entries.len(), 1);
        assert_eq!(
            detail.analysis.as_ref().map(|a| a.summary.as_str()),
            Some("Verb meaning to eat")
        );
        assert_eq!(
            detail.draft.as_ref().map(|d| d.term.as_str()),
            Some("食べる")
        );

        // Missing ID returns 404 learning.not_found.
        let missing_resp = client
            .get(format!("{base}/api/learning/items/999999"))
            .bearer_auth("summary-detail-test")
            .send()
            .await
            .unwrap();
        assert_eq!(missing_resp.status(), reqwest::StatusCode::NOT_FOUND);
        let missing_body: Value = missing_resp.json().await.unwrap();
        assert_eq!(missing_body["code"], "learning.not_found");

        // Non-positive IDs return 422 learning.invalid_id.
        for bad_id in [0, -1] {
            let invalid_resp = client
                .get(format!("{base}/api/learning/items/{bad_id}"))
                .bearer_auth("summary-detail-test")
                .send()
                .await
                .unwrap();
            assert_eq!(
                invalid_resp.status(),
                reqwest::StatusCode::UNPROCESSABLE_ENTITY
            );
            let invalid_body: Value = invalid_resp.json().await.unwrap();
            assert_eq!(invalid_body["code"], "learning.invalid_id");
        }

        handle.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn learning_items_summary_benchmark_500_analyzed_items() {
        let directory = tempfile::tempdir().unwrap();
        let handle = crate::start(crate::CoreOptions {
            config_path: directory.path().join("config.json"),
            host: Some("127.0.0.1".into()),
            port: Some(0),
            session_token: Some("bench-test".into()),
            vad_model_path: Some(directory.path().join("missing.onnx")),
            asr_model_dir: None,
        })
        .await
        .unwrap();
        let state = ServiceContext::from_app(&handle.state);

        learning_db_call(&state, |db| {
            for i in 0..500_i64 {
                let item = db.create_learning_item(CreateLearningItem {
                    kind: LearningKind::Sentence,
                    source_text: format!("例文番号 {i}: 昨日は友達と一緒に新しいカフェへ行きました。"),
                    working_text: Some(format!("例文番号 {i}: 昨日は友達と一緒に新しいカフェへ行きました。")),
                    selected_text: Some(format!("語彙{i}")),
                    source_translation: Some(format!("Example {i}: Yesterday I went to a new cafe with a friend.")),
                    source_language: Some("ja".into()),
                    source_translation_language: Some("en".into()),
                    source_subtitle_ids: vec![i + 1, i + 2],
                    dictionary_entries: vec![crate::models::DictionaryEntry {
                        term: format!("語彙{i}"),
                        language: "ja".into(),
                        definition: "vocabulary; lexicon; set of words used in a language or context; gloss entry with extended usage notes and domain examples".into(),
                        reading: Some("ごい".into()),
                        dictionary: Some("JMdict".into()),
                    }],
                })?;
                let analyzed = db
                    .save_learning_analysis(
                        &item,
                        crate::learning::LearningAnalysis {
                            task_type: crate::learning::AnalysisTaskType::SentenceAnalysis,
                            summary: format!("Polite past-tense narration #{i}."),
                            sentence_translation: Some(format!(
                                "Example {i}: Yesterday I went to a new cafe with a friend."
                            )),
                            current_meaning: Some("to go to a place together with someone".into()),
                            reading: Some("きのうはともだちといっしょにあたらしいかふぇへいきました".into()),
                            base_form: Some("行く".into()),
                            part_of_speech: Some("verb".into()),
                            register: Some("polite".into()),
                            segments: vec![
                                crate::learning::LearningSegment {
                                    text: "昨日は".into(),
                                    reading: Some("きのうは".into()),
                                    role: "time topic".into(),
                                    explanation: "Marks yesterday as the temporal topic of the sentence.".into(),
                                },
                                crate::learning::LearningSegment {
                                    text: "友達と一緒に".into(),
                                    reading: Some("ともだちといっしょに".into()),
                                    role: "companion phrase".into(),
                                    explanation: "Indicates doing the action together with a friend.".into(),
                                },
                                crate::learning::LearningSegment {
                                    text: "新しいカフェへ".into(),
                                    reading: Some("あたらしいかふぇへ".into()),
                                    role: "destination".into(),
                                    explanation: "Marks the new cafe as the direction of movement.".into(),
                                },
                                crate::learning::LearningSegment {
                                    text: "行きました".into(),
                                    reading: Some("いきました".into()),
                                    role: "predicate verb".into(),
                                    explanation: "Polite past tense form of the verb 行く (to go).".into(),
                                },
                            ],
                            grammar_points: vec![crate::learning::LearningGrammarPoint {
                                form: "〜と一緒に".into(),
                                meaning: "together with ~".into(),
                                note: "Follows a noun to express doing an activity with someone.".into(),
                            }],
                            uncertainties: Vec::new(),
                            memory_tip: Some("Pair へ with movement verbs like 行く and 来る.".into()),
                            examples: vec![crate::learning::LearningExample {
                                source: "明日も友達と図書館へ行きます。".into(),
                                translation: "Tomorrow I will also go to the library with a friend.".into(),
                            }],
                            custom_blocks: Vec::new(),
                            confidence: crate::learning::AnalysisConfidence::High,
                            provider: "openai".into(),
                            model: "gpt-4o-mini".into(),
                            prompt_version: "v1".into(),
                        },
                    )?
                    .unwrap();
                let draft = crate::learning::LearningCardDraft {
                    card_type: crate::learning::LearningCardType::Sentence,
                    template_id: None,
                    term: format!("例文番号 {i}: 昨日は友達と一緒に新しいカフェへ行きました。"),
                    reading: Some("きのうはともだちといっしょにあたらしいかふぇへいきました".into()),
                    definition: "Detailed card back definition with grammar notes and examples.".into(),
                    context: "昨日は友達と一緒に新しいカフェへ行きました。".into(),
                    dictionary: Some("JMdict".into()),
                    language: Some("ja".into()),
                    fill_blank: None,
                };
                let _ = db.save_learning_draft(&analyzed, draft)?.unwrap();
            }
            Ok(())
        })
        .await
        .unwrap();

        // Baseline: full rows + intermediate serde_json::Value serialization.
        let full_start = std::time::Instant::now();
        let full_items = learning_db_read_call(&state, |db| {
            db.learning_items_filtered(500, None, None, None, None)
        })
        .await
        .unwrap();
        let full_bytes = serde_json::to_vec(&json!(full_items)).unwrap().len();
        let full_elapsed = full_start.elapsed();

        // Optimized: summary rows + direct typed serialization.
        let summary_start = std::time::Instant::now();
        let summary_items = learning_db_read_call(&state, |db| {
            db.learning_item_summaries_filtered(500, None, None, None, None)
        })
        .await
        .unwrap();
        let summary_bytes = serde_json::to_vec(&summary_items).unwrap().len();
        let summary_elapsed = summary_start.elapsed();

        assert_eq!(full_items.len(), 500);
        assert_eq!(summary_items.len(), 500);
        eprintln!(
            "500-item benchmark: full={} bytes ({:?}), summary={} bytes ({:?}), reduction={:.1}%",
            full_bytes,
            full_elapsed,
            summary_bytes,
            summary_elapsed,
            (1.0 - (summary_bytes as f64 / full_bytes as f64)) * 100.0
        );
        assert!(
            summary_bytes * 4 < full_bytes,
            "expected >75% payload reduction: full={full_bytes} bytes, summary={summary_bytes} bytes"
        );

        handle.shutdown().await.unwrap();
    }

    #[tokio::test]
    async fn learning_capture_keys_and_lifecycle_handlers_cover_patch_restore_and_delete() {
        let directory = tempfile::tempdir().unwrap();
        let handle = crate::start(crate::CoreOptions {
            config_path: directory.path().join("config.json"),
            host: Some("127.0.0.1".into()),
            port: Some(0),
            session_token: Some("lifecycle-test".into()),
            vad_model_path: Some(directory.path().join("missing.onnx")),
            asr_model_dir: None,
        })
        .await
        .unwrap();
        let state = ServiceContext::from_app(&handle.state);

        // Create an item with subtitle IDs so capture keys are populated.
        let (status, Json(created)) = learning_item_create(
            State(state.clone()),
            Json(
                serde_json::from_value(json!({
                    "kind": "sentence",
                    "source_text": "猫が魚を食べる",
                    "source_subtitle_ids": [42]
                }))
                .unwrap(),
            ),
        )
        .await
        .unwrap();
        assert_eq!(status, StatusCode::CREATED);
        let item_id = created["id"].as_i64().unwrap();

        // Capture keys returns the captured key list.
        let Json(keys_body) = learning_capture_keys(State(state.clone())).await.unwrap();
        let keys = keys_body["keys"].as_array().unwrap();
        assert!(
            !keys.is_empty(),
            "capture keys should include created item key"
        );

        // Patch updates working_text and rejects invalid/missing IDs.
        let Json(patched) = learning_item_patch(
            State(state.clone()),
            Path(item_id),
            Json(serde_json::from_value(json!({ "working_text": "猫が魚を食べます" })).unwrap()),
        )
        .await
        .unwrap();
        assert_eq!(patched["working_text"], "猫が魚を食べます");
        let missing_patch = learning_item_patch(
            State(state.clone()),
            Path(999_999),
            Json(serde_json::from_value(json!({ "working_text": "nope" })).unwrap()),
        )
        .await
        .unwrap_err();
        assert_eq!(missing_patch.0, StatusCode::NOT_FOUND);
        assert_eq!(missing_patch.1["code"], "learning.not_found");

        // Archive then restore transitions status back out of archived.
        let Json(archived) = learning_item_archive(State(state.clone()), Path(item_id))
            .await
            .unwrap();
        assert_eq!(archived["status"], "archived");
        let Json(restored) = learning_item_restore(State(state.clone()), Path(item_id))
            .await
            .unwrap();
        assert_ne!(restored["status"], "archived");
        let missing_restore = learning_item_restore(State(state.clone()), Path(999_999))
            .await
            .unwrap_err();
        assert_eq!(missing_restore.0, StatusCode::NOT_FOUND);

        // Delete removes the item; a second delete returns 404.
        let Json(deleted) = learning_item_delete(State(state.clone()), Path(item_id))
            .await
            .unwrap();
        assert_eq!(deleted["deleted"], true);
        let missing_delete = learning_item_delete(State(state.clone()), Path(item_id))
            .await
            .unwrap_err();
        assert_eq!(missing_delete.0, StatusCode::NOT_FOUND);
        assert_eq!(missing_delete.1["code"], "learning.not_found");

        // Non-positive ID is rejected with 422.
        let invalid_delete = learning_item_delete(State(state), Path(0))
            .await
            .unwrap_err();
        assert_eq!(invalid_delete.0, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(invalid_delete.1["code"], "learning.invalid_id");

        handle.shutdown().await.unwrap();
    }
}
