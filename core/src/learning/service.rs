use std::time::Duration;

use tokio::time::Instant;

use crate::config::ApiProfile;
use crate::credentials;
use crate::llm::{LlmClient, LlmError, LlmProgress, LlmRequest};
use crate::providers;

use super::cards::LearningCardDraft;
use super::fill_blank::{
    FillBlankBuildContext, apply_blank_spans, build_fill_blank_draft_from_output,
    build_fill_blank_prepare_response, fill_blank_generate_prompt,
    fill_blank_generate_repair_prompt, fill_blank_prepare_prompt, fill_blank_prepare_repair_prompt,
    parse_fill_blank_prepare_response, resolve_fill_blank_learning_language,
};
use super::models::{
    AnalyzeLearningItemRequest, FillBlankGenerateRequest, FillBlankPrepareRequest,
    FillBlankPrepareResponse, LearningAnalysis, LearningItem, SelectionQueryRequest,
    SelectionQueryResponse, non_empty,
};
use super::prompts::{
    SELECTION_QUERY_PROMPT_VERSION, analysis_prompt, parse_analysis_response,
    parse_selection_answer, repair_prompt, selection_query_prompt, usable_source_translation,
};
use super::streaming::{AnalysisStreamEvent, PartialLearningAnalysis, extract_partial_analysis};

#[derive(Debug, Clone, PartialEq)]
pub struct LearningError {
    pub code: &'static str,
    pub detail: String,
    pub retryable: bool,
}

#[derive(Clone)]
pub struct LearningService {
    llm: LlmClient,
}

impl LearningService {
    #[cfg(test)]
    pub fn new() -> Result<Self, String> {
        let http = crate::http_client_builder()
            .build()
            .map_err(|error| format!("Failed to create learning HTTP client: {error}"))?;
        Ok(Self {
            llm: LlmClient::new(http),
        })
    }

    pub(crate) fn with_local_llama(
        local_llama: std::sync::Arc<crate::llm::local_runtime::LocalLlamaRuntime>,
    ) -> Result<Self, String> {
        let http = crate::http_client_builder()
            .build()
            .map_err(|error| format!("Failed to create learning HTTP client: {error}"))?;
        Ok(Self {
            llm: LlmClient::with_local_llama(http, local_llama),
        })
    }

    fn request_deadline(&self, profile: &ApiProfile, model: &str) -> Instant {
        let timeout_ms = if profile.provider == crate::providers::LOCAL_LLAMA_PROVIDER {
            self.llm
                .local_llama_timeout_ms(model)
                .unwrap_or(profile.timeout_ms)
                .max(90_000)
        } else {
            profile.timeout_ms
        };
        Instant::now() + Duration::from_millis(timeout_ms)
    }

    pub async fn analyze(
        &self,
        item: &LearningItem,
        profiles: &[ApiProfile],
        request: &AnalyzeLearningItemRequest,
    ) -> Result<LearningAnalysis, LearningError> {
        self.analyze_streaming(item, profiles, request, None).await
    }

    pub async fn analyze_streaming(
        &self,
        item: &LearningItem,
        profiles: &[ApiProfile],
        request: &AnalyzeLearningItemRequest,
        on_event: Option<std::sync::Arc<dyn Fn(AnalysisStreamEvent) + Send + Sync>>,
    ) -> Result<LearningAnalysis, LearningError> {
        request
            .validate()
            .map_err(|detail| learning_error("learning.invalid_request", detail, false))?;
        let (profile, api_key) = resolve_generation_profile(profiles, &request.profile_id).await?;
        let deadline = self.request_deadline(profile.as_ref(), &request.model);
        let (instructions, input) = analysis_prompt(item, request, profile.as_ref());
        let llm_request = LlmRequest {
            model: &request.model,
            instructions: &instructions,
            input: &input,
            max_output_tokens: None,
            thinking_enabled: request.thinking_enabled,
            reasoning_control: request.reasoning_control.clone(),
        };
        if let Some(emit) = &on_event {
            emit(AnalysisStreamEvent::Stage("generating"));
        }
        let progress_closure = on_event.as_ref().map(|emit| {
            let emit = emit.clone();
            let custom_specs = request.custom_blocks.clone();
            let task_type = request.task_type.as_str().to_owned();
            let state = std::sync::Mutex::new((
                Option::<std::time::Instant>::None,
                Option::<PartialLearningAnalysis>::None,
            ));
            move |raw: &str| {
                let mut guard = state.lock().expect("partial analysis state lock");
                if guard
                    .0
                    .is_some_and(|last| last.elapsed() < Duration::from_millis(80))
                {
                    return;
                }
                let Some(mut partial) = extract_partial_analysis(raw) else {
                    return;
                };
                partial.task_type = Some(task_type.clone());
                if custom_specs.is_empty() {
                    partial.custom_blocks.clear();
                } else {
                    for block in &mut partial.custom_blocks {
                        if let Some(spec) = custom_specs.iter().find(|spec| spec.id == block.id) {
                            block.title = spec.name.trim().to_owned();
                        }
                    }
                    partial
                        .custom_blocks
                        .retain(|block| custom_specs.iter().any(|spec| spec.id == block.id));
                }
                if guard.1.as_ref() == Some(&partial) {
                    return;
                }
                guard.0 = Some(std::time::Instant::now());
                guard.1 = Some(partial.clone());
                drop(guard);
                emit(AnalysisStreamEvent::Partial(Box::new(partial)));
            }
        });
        let on_progress: Option<&LlmProgress> =
            progress_closure.as_ref().map(|cb| cb as &LlmProgress);
        let output = self
            .generate(
                profile.as_ref(),
                &api_key,
                llm_request.clone(),
                deadline,
                on_progress,
            )
            .await?;
        match parse_analysis_response(&output, request, profile.as_ref()) {
            Ok(analysis) => Ok(analysis),
            Err(first_error) => {
                tracing::warn!(
                    item_id = item.id,
                    provider = profile.provider,
                    model = request.model,
                    error = %first_error,
                    "Learning analysis response required format repair"
                );
                if let Some(emit) = &on_event {
                    emit(AnalysisStreamEvent::Stage("repairing"));
                }
                let effective_speaking = request
                    .speaking_language
                    .as_deref()
                    .or(item.source_language.as_deref());
                let (repair_instructions, repair_input) =
                    repair_prompt(&output, request, profile.as_ref(), effective_speaking);
                let repaired = self
                    .generate(
                        profile.as_ref(),
                        &api_key,
                        LlmRequest {
                            instructions: &repair_instructions,
                            input: &repair_input,
                            thinking_enabled: false,
                            reasoning_control: None,
                            ..llm_request
                        },
                        deadline,
                        None,
                    )
                    .await?;
                parse_analysis_response(&repaired, request, profile.as_ref())
                    .map_err(|detail| learning_error("learning.invalid_response", detail, false))
            }
        }
    }

    pub async fn ask_selection(
        &self,
        profiles: &[ApiProfile],
        request: &SelectionQueryRequest,
    ) -> Result<SelectionQueryResponse, LearningError> {
        self.ask_selection_streaming(profiles, request, None).await
    }

    pub async fn ask_selection_streaming(
        &self,
        profiles: &[ApiProfile],
        request: &SelectionQueryRequest,
        on_progress: Option<&LlmProgress>,
    ) -> Result<SelectionQueryResponse, LearningError> {
        request
            .validate()
            .map_err(|detail| learning_error("learning.invalid_request", detail, false))?;
        let (profile, api_key) = resolve_generation_profile(profiles, &request.profile_id).await?;
        let deadline = self.request_deadline(profile.as_ref(), &request.model);
        let (instructions, input) = selection_query_prompt(request);
        let output = self
            .generate(
                profile.as_ref(),
                &api_key,
                LlmRequest {
                    model: &request.model,
                    instructions: &instructions,
                    input: &input,
                    max_output_tokens: None,
                    thinking_enabled: request.thinking_enabled,
                    reasoning_control: request.reasoning_control.clone(),
                },
                deadline,
                on_progress,
            )
            .await?;
        let answer = parse_selection_answer(&output)
            .map_err(|detail| learning_error("learning.invalid_response", detail, false))?;
        Ok(SelectionQueryResponse {
            answer,
            provider: profile.provider.clone(),
            model: request.model.clone(),
            prompt_version: SELECTION_QUERY_PROMPT_VERSION,
        })
    }

    pub async fn prepare_fill_blank(
        &self,
        item: &LearningItem,
        profiles: &[ApiProfile],
        request: &FillBlankPrepareRequest,
    ) -> Result<FillBlankPrepareResponse, LearningError> {
        request
            .validate()
            .map_err(|detail| learning_error("learning.invalid_request", detail, false))?;
        let (profile, api_key) = resolve_generation_profile(profiles, &request.profile_id).await?;
        let deadline = self.request_deadline(profile.as_ref(), &request.model);
        let effective_speaking_owned = resolve_fill_blank_learning_language(
            item,
            request.speaking_language.as_deref(),
            &request.explanation_language,
        );
        let effective_speaking = effective_speaking_owned.as_deref();
        let known_native = non_empty(request.native_text.as_deref())
            .or_else(|| {
                item.current_analysis()
                    .and_then(|value| non_empty(value.sentence_translation.as_deref()))
            })
            .or_else(|| {
                usable_source_translation(item, effective_speaking, &request.explanation_language)
            });
        let (instructions, input) =
            fill_blank_prepare_prompt(item, request, effective_speaking, known_native);
        let llm_request = LlmRequest {
            model: &request.model,
            instructions: &instructions,
            input: &input,
            max_output_tokens: None,
            thinking_enabled: request.thinking_enabled,
            reasoning_control: request.reasoning_control.clone(),
        };
        let output = self
            .generate(
                profile.as_ref(),
                &api_key,
                llm_request.clone(),
                deadline,
                None,
            )
            .await?;
        let parsed = match parse_fill_blank_prepare_response(&output) {
            Ok(parsed) => parsed,
            Err(first_error) => {
                tracing::warn!(
                    item_id = item.id,
                    provider = profile.provider,
                    model = request.model,
                    error = %first_error,
                    "Fill-blank prepare response required format repair"
                );
                let (repair_instructions, repair_input) = fill_blank_prepare_repair_prompt(
                    &output,
                    item,
                    request,
                    effective_speaking,
                    known_native,
                );
                let repaired = self
                    .generate(
                        profile.as_ref(),
                        &api_key,
                        LlmRequest {
                            instructions: &repair_instructions,
                            input: &repair_input,
                            thinking_enabled: false,
                            reasoning_control: None,
                            ..llm_request
                        },
                        deadline,
                        None,
                    )
                    .await?;
                parse_fill_blank_prepare_response(&repaired)
                    .map_err(|detail| learning_error("learning.invalid_response", detail, false))?
            }
        };
        Ok(build_fill_blank_prepare_response(
            item.working_text.trim(),
            known_native,
            parsed,
            &profile.provider,
            &request.model,
        ))
    }

    pub async fn generate_fill_blank(
        &self,
        item: &LearningItem,
        profiles: &[ApiProfile],
        request: &FillBlankGenerateRequest,
    ) -> Result<LearningCardDraft, LearningError> {
        request
            .validate()
            .map_err(|detail| learning_error("learning.invalid_request", detail, false))?;
        let (profile, api_key) = resolve_generation_profile(profiles, &request.profile_id).await?;
        let deadline = self.request_deadline(profile.as_ref(), &request.model);
        let learning_sentence = item.working_text.trim();
        let effective_speaking_owned = resolve_fill_blank_learning_language(
            item,
            request.speaking_language.as_deref(),
            &request.explanation_language,
        );
        let effective_speaking = effective_speaking_owned.as_deref();
        let known_native = non_empty(request.native_sentence.as_deref())
            .or_else(|| {
                item.current_analysis()
                    .and_then(|value| non_empty(value.sentence_translation.as_deref()))
            })
            .or_else(|| {
                usable_source_translation(item, effective_speaking, &request.explanation_language)
            });

        let preset_blanks = if request.blanks.is_empty() {
            None
        } else {
            let (_, sorted) = apply_blank_spans(learning_sentence, &request.blanks)
                .map_err(|detail| learning_error("learning.invalid_request", detail, false))?;
            Some(sorted)
        };

        let (instructions, input) = fill_blank_generate_prompt(
            item,
            request,
            effective_speaking,
            known_native,
            preset_blanks.as_deref(),
        );
        let llm_request = LlmRequest {
            model: &request.model,
            instructions: &instructions,
            input: &input,
            max_output_tokens: None,
            thinking_enabled: request.thinking_enabled,
            reasoning_control: request.reasoning_control.clone(),
        };
        let output = self
            .generate(
                profile.as_ref(),
                &api_key,
                llm_request.clone(),
                deadline,
                None,
            )
            .await?;

        let raw_seed = uuid::Uuid::new_v4().as_u128();
        let seed = (raw_seed as u64) ^ ((raw_seed >> 64) as u64);

        let build_ctx = FillBlankBuildContext {
            item,
            request,
            speaking_language: effective_speaking,
            known_native,
            preset_blanks: preset_blanks.as_deref(),
        };

        match build_fill_blank_draft_from_output(&build_ctx, &output, seed, false) {
            Ok(draft) => Ok(draft),
            Err(first_error) => {
                tracing::warn!(
                    item_id = item.id,
                    provider = profile.provider,
                    model = request.model,
                    error = %first_error,
                    "Fill-blank generation response required format repair"
                );
                let (repair_instructions, repair_input) = fill_blank_generate_repair_prompt(
                    &output,
                    &first_error,
                    item,
                    request,
                    effective_speaking,
                    known_native,
                    preset_blanks.as_deref(),
                );
                let repaired = self
                    .generate(
                        profile.as_ref(),
                        &api_key,
                        LlmRequest {
                            instructions: &repair_instructions,
                            input: &repair_input,
                            thinking_enabled: false,
                            reasoning_control: None,
                            ..llm_request
                        },
                        deadline,
                        None,
                    )
                    .await?;
                build_fill_blank_draft_from_output(&build_ctx, &repaired, seed, true)
                    .map_err(|detail| learning_error("learning.invalid_response", detail, false))
            }
        }
    }

    pub async fn translate_text(
        &self,
        profiles: &[ApiProfile],
        profile_id: &str,
        model: &str,
        text: &str,
        source_language: Option<&str>,
        target_language: &str,
    ) -> Result<String, LearningError> {
        let text = text.trim();
        if text.is_empty() {
            return Err(learning_error(
                "learning.invalid_request",
                "Learning text cannot be empty",
                false,
            ));
        }
        if !providers::is_valid_translation_language(target_language) {
            return Err(learning_error(
                "learning.invalid_request",
                format!("Invalid translation target language: {target_language}"),
                false,
            ));
        }
        let (profile, api_key) = resolve_generation_profile(profiles, profile_id).await?;
        let deadline = self.request_deadline(profile.as_ref(), model);
        let prompt = crate::translation::TranslationPromptBuilder::new(
            &crate::config::TranslationPromptConfig::default(),
        )
        .build(source_language, target_language, &[], text);
        let output = self
            .generate(
                profile.as_ref(),
                &api_key,
                LlmRequest {
                    model,
                    instructions: &prompt.instructions,
                    input: &prompt.input,
                    max_output_tokens: None,
                    thinking_enabled: false,
                    reasoning_control: None,
                },
                deadline,
                None,
            )
            .await?;
        let translated = output.trim();
        if translated.is_empty() {
            return Err(learning_error(
                "learning.invalid_response",
                "The AI service returned an empty translation",
                false,
            ));
        }
        Ok(translated.to_owned())
    }

    async fn generate(
        &self,
        profile: &ApiProfile,
        api_key: &str,
        request: LlmRequest<'_>,
        deadline: Instant,
        on_progress: Option<&LlmProgress>,
    ) -> Result<String, LearningError> {
        let future = self.llm.generate(profile, api_key, request, on_progress);
        tokio::time::timeout_at(deadline, future)
            .await
            .map_err(|_| {
                learning_error(
                    "learning.timeout",
                    "The learning analysis request timed out",
                    true,
                )
            })?
            .map_err(map_llm_error)
    }
}

async fn resolve_generation_profile<'a>(
    profiles: &'a [ApiProfile],
    profile_id: &str,
) -> Result<(std::borrow::Cow<'a, ApiProfile>, String), LearningError> {
    let profile = crate::providers::find_profile(profiles, profile_id).ok_or_else(|| {
        learning_error(
            "learning.not_configured",
            "The selected AI profile does not exist",
            false,
        )
    })?;
    if !providers::supports_text_generation(profile.as_ref()) {
        return Err(learning_error(
            "learning.unsupported_provider",
            "The selected provider does not support text generation",
            false,
        ));
    }
    let api_key = if profile.requires_api_key() {
        credentials::read_credential_async(&profile.id, &profile.provider)
            .await
            .map_err(|detail| learning_error("learning.credential_failed", detail, false))?
            .ok_or_else(|| {
                learning_error(
                    "learning.credential_missing",
                    "The selected AI profile has no API key",
                    false,
                )
            })?
    } else {
        String::new()
    };
    Ok((profile, api_key))
}

fn map_llm_error(error: LlmError) -> LearningError {
    let code = match error.code {
        "llm.reasoning_unsupported"
        | "llm.reasoning_budget_invalid"
        | "llm.reasoning_capability_unavailable" => error.code,
        "llm.timeout" => "learning.timeout",
        "llm.invalid_response" => "learning.invalid_response",
        "llm.authentication_failed" => "learning.authentication_failed",
        "llm.rate_limited" => "learning.rate_limited",
        "llm.provider_unavailable" => "learning.provider_unavailable",
        "llm.unsupported_provider" => "learning.unsupported_provider",
        "llm.invalid_profile" | "llm.path_not_found" | "llm.model_not_found" => {
            "learning.invalid_configuration"
        }
        _ => "learning.request_failed",
    };
    learning_error(code, error.detail, error.retryable)
}

pub(super) fn learning_error(
    code: &'static str,
    detail: impl Into<String>,
    retryable: bool,
) -> LearningError {
    LearningError {
        code,
        detail: detail.into(),
        retryable,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    use crate::learning::cards::LearningCardType;
    use crate::learning::models::LearningLevel;
    use crate::learning::test_support::{item, profile, request};

    #[tokio::test]
    async fn analysis_and_format_repair_share_one_timeout_budget() {
        use axum::{Json, Router, routing::post};
        use std::sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        };

        for (delay_ms, should_timeout) in [(1_200, true), (20, false)] {
            let attempts = Arc::new(AtomicUsize::new(0));
            let handler_attempts = attempts.clone();
            let app = Router::new().route("/v1/chat/completions", post(move || {
                let attempts = handler_attempts.clone();
                async move {
                    let attempt = attempts.fetch_add(1, Ordering::SeqCst);
                    tokio::time::sleep(Duration::from_millis(delay_ms)).await;
                    let content = if attempt == 0 {
                        "Invalid analysis".to_owned()
                    } else {
                        json!({"summary": "Repaired analysis", "confidence": "high"}).to_string()
                    };
                    Json(json!({"choices": [{"finish_reason": "stop", "message": {"content": content}}]}))
                }
            }));
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let profile = ApiProfile {
                provider: providers::OPENAI_COMPATIBLE_PROVIDER.into(),
                base_url: Some(format!("http://{}/v1", listener.local_addr().unwrap())),
                auth_mode: crate::config::ApiAuthMode::None,
                timeout_ms: 2_000,
                ..profile()
            };
            let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
            let result = LearningService::new()
                .unwrap()
                .analyze(&item(), &[profile], &request())
                .await;
            server.abort();

            assert_eq!(attempts.load(Ordering::SeqCst), 2);
            if should_timeout {
                let error = result.unwrap_err();
                assert_eq!(error.code, "learning.timeout");
                assert!(error.retryable);
            } else {
                assert_eq!(result.unwrap().summary, "Repaired analysis");
            }
        }
    }

    #[tokio::test]
    async fn fill_blank_prepare_and_generate_work_with_repair_and_one_choice() {
        use axum::{Json, Router, routing::post};
        use std::sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        };

        let calls = Arc::new(AtomicUsize::new(0));
        let handler_calls = calls.clone();
        let app = Router::new().route(
            "/v1/chat/completions",
            post(move |Json(body): Json<Value>| {
                let calls = handler_calls.clone();
                async move {
                    let idx = calls.fetch_add(1, Ordering::SeqCst);
                    let instr = body["messages"][0]["content"].as_str().unwrap_or_default();
                    let content = if instr.contains("word-alignment engine") {
                        json!({
                            "native_sentence": "The cat eats fish.",
                            "learning_tokens": [
                                {"text": "猫", "selectable": true, "is_content": true, "g": [1]},
                                {"text": "が", "selectable": true, "is_content": false, "g": []},
                                {"text": "魚", "selectable": true, "is_content": true, "g": [2]},
                                {"text": "を", "selectable": true, "is_content": false, "g": []},
                                {"text": "食べる", "selectable": true, "is_content": true, "g": [3]}
                            ],
                            "native_tokens": [
                                {"text": "The", "selectable": false, "is_content": false, "g": []},
                                {"text": "cat", "selectable": true, "is_content": true, "g": [1]},
                                {"text": "eats", "selectable": true, "is_content": true, "g": [3]},
                                {"text": "fish", "selectable": true, "is_content": true, "g": [2]}
                            ]
                        })
                        .to_string()
                    } else if idx == 1 {
                        // First generate attempt returns malformed JSON to test repair path.
                        "not json".to_owned()
                    } else {
                        json!({
                            "native_sentence": "The cat eats fish.",
                            "resolved_blanks": ["食べる"],
                            "distractor_sets": [],
                            "vocabulary_breakdown": [
                                {"text": "食べる", "reading": "たべる", "meaning": "to eat"}
                            ],
                            "grammar_notes": [
                                {
                                    "target": "食べる",
                                    "parts": [{"segment": "食べ-", "explanation": "Verb stem"}],
                                    "summary": "Dictionary form"
                                }
                            ]
                        })
                        .to_string()
                    };
                    Json(json!({"choices": [{"finish_reason": "stop", "message": {"content": content}}]}))
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let profile = ApiProfile {
            provider: providers::OPENAI_COMPATIBLE_PROVIDER.into(),
            base_url: Some(format!("http://{}/v1", listener.local_addr().unwrap())),
            auth_mode: crate::config::ApiAuthMode::None,
            timeout_ms: 5_000,
            ..profile()
        };
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let service = LearningService::new().unwrap();
        let item = item();

        let prepared = service
            .prepare_fill_blank(
                &item,
                std::slice::from_ref(&profile),
                &FillBlankPrepareRequest {
                    profile_id: profile.id.clone(),
                    model: "gpt-test".into(),
                    speaking_language: Some("ja".into()),
                    explanation_language: "en".into(),
                    native_text: Some("The cat eats fish.".into()),
                    thinking_enabled: false,
                    reasoning_control: None,
                },
            )
            .await
            .unwrap();
        assert_eq!(prepared.learning_tokens.len(), 5);
        assert_eq!(prepared.alignments.len(), 3);
        let mapped_pairs: Vec<(&str, &str)> = prepared
            .alignments
            .iter()
            .map(|entry| {
                (
                    prepared.learning_tokens[entry.learning_ids[0]]
                        .text
                        .as_str(),
                    prepared.native_tokens[entry.native_ids[0]].text.as_str(),
                )
            })
            .collect();
        assert_eq!(
            mapped_pairs,
            vec![("猫", "cat"), ("魚", "fish"), ("食べる", "eats")]
        );

        let draft = service
            .generate_fill_blank(
                &item,
                std::slice::from_ref(&profile),
                &FillBlankGenerateRequest {
                    profile_id: profile.id.clone(),
                    model: "gpt-test".into(),
                    speaking_language: Some("ja".into()),
                    explanation_language: "en".into(),
                    level: LearningLevel::Beginner,
                    thinking_enabled: false,
                    reasoning_control: None,
                    native_sentence: Some("The cat eats fish.".into()),
                    blanks: Vec::new(),
                    selected_native_texts: vec!["eats".into()],
                    choice_count: 1,
                    include_native_on_front: false,
                    template_id: None,
                    layout: None,
                    section_labels: None,
                    block_labels: None,
                },
            )
            .await
            .unwrap();
        server.abort();
        assert_eq!(calls.load(Ordering::SeqCst), 3);
        assert_eq!(draft.card_type, LearningCardType::FillBlank);
        assert!(draft.term.starts_with("猫が魚を____"));
        assert_eq!(
            draft.fill_blank.as_ref().unwrap().choices,
            vec![vec!["食べる".to_owned()]]
        );
        assert!(draft.definition.contains("#1. 食べる."));
    }
}
