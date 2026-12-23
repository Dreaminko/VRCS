//! Managed llama.cpp local GGUF translation protocol routing and slot lifecycle.

use std::sync::Arc;
use std::time::Duration;

use crate::config::ApiProfile;
use crate::glossary::ResolvedGlossaryRule;
use crate::llm::local_models::LocalTranslationProtocol;
use crate::llm::local_runtime::{LocalLlamaLease, LocalLlamaRuntime};
use crate::llm::{LlmProgress, LlmRequest, SamplingOverrides};
use crate::providers::CAPABILITY_TEXT_TRANSLATION;
use crate::work_priority::Permit;

use super::{
    TranslationError, TranslationRequest, TranslationResult, TranslationService, error,
    local_adapters, plamo, plamo_supports_language,
};

struct ManagedLlamaSlot {
    http: reqwest::Client,
    origin: String,
    token: String,
    ctx_size: u32,
    timeout: Duration,
    on_drop: Option<Box<dyn FnOnce() + Send>>,
    _permit: Option<Permit>,
    _lease: Option<LocalLlamaLease>,
}

impl Drop for ManagedLlamaSlot {
    fn drop(&mut self) {
        if let Some(on_drop) = self.on_drop.take() {
            on_drop();
        }
    }
}

enum ManagedLlamaExecutor<'a> {
    Service(&'a TranslationService),
    #[cfg(test)]
    Mock(&'a tests::MockManagedLlamaBackend),
}

impl ManagedLlamaExecutor<'_> {
    fn resolve_protocol(&self, model: &str) -> LocalTranslationProtocol {
        match self {
            Self::Service(service) => service
                .llm
                .local_llama_model(model)
                .map(|record| record.resolved_translation_protocol())
                .unwrap_or(LocalTranslationProtocol::StandardChat),
            #[cfg(test)]
            Self::Mock(mock) => mock.protocol,
        }
    }

    fn glossary_rules(&self, source: Option<&str>, target: &str) -> Vec<ResolvedGlossaryRule> {
        match self {
            Self::Service(service) => service.glossary_rules(source, target),
            #[cfg(test)]
            Self::Mock(_) => Vec::new(),
        }
    }

    async fn translate_standard_chat(
        &self,
        profile: &ApiProfile,
        request: &TranslationRequest<'_>,
    ) -> Result<TranslationResult, TranslationError> {
        match self {
            Self::Service(service) => service.llm(profile, "", request).await,
            #[cfg(test)]
            Self::Mock(mock) => mock.translate_standard_chat(profile, request),
        }
    }

    async fn acquire_raw_completion_slot(
        &self,
        model: &str,
    ) -> Result<ManagedLlamaSlot, TranslationError> {
        match self {
            Self::Service(service) => service.acquire_managed_llama_slot(model).await,
            #[cfg(test)]
            Self::Mock(mock) => Ok(mock.acquire_slot()),
        }
    }

    async fn generate_with_sampling(
        &self,
        request: LlmRequest<'_>,
        sampling: Option<SamplingOverrides>,
        on_progress: Option<&LlmProgress>,
    ) -> Result<String, TranslationError> {
        match self {
            Self::Service(service) => Ok(service
                .llm
                .generate_managed_llama_with_sampling(
                    CAPABILITY_TEXT_TRANSLATION,
                    request,
                    sampling,
                    on_progress,
                )
                .await?),
            #[cfg(test)]
            Self::Mock(mock) => Ok(mock.generate_with_sampling(request, sampling)),
        }
    }
}

impl TranslationService {
    pub(super) async fn translate_managed_llama(
        &self,
        profile: &ApiProfile,
        request: &TranslationRequest<'_>,
    ) -> Result<TranslationResult, TranslationError> {
        translate_managed_llama_with(ManagedLlamaExecutor::Service(self), profile, request).await
    }

    async fn acquire_managed_llama_slot(
        &self,
        model: &str,
    ) -> Result<ManagedLlamaSlot, TranslationError> {
        let runtime = self.llm.local_llama_runtime().cloned().ok_or_else(|| {
            error(
                "translation.local_runtime_unavailable",
                "Local llama.cpp runtime is unavailable in this context",
                false,
            )
        })?;
        let (conn, record, lease) = runtime
            .ensure_ready_leased(model, CAPABILITY_TEXT_TRANSLATION, false)
            .await?;
        let timeout = Duration::from_millis(record.options.request_timeout_ms);
        let permit = runtime
            .acquire_slot(record.options.parallel, timeout)
            .await?;
        let http = runtime.http().clone();
        let idle_unload_seconds = record.options.idle_unload_seconds;
        let generation = conn.generation;
        let runtime_for_drop: Arc<LocalLlamaRuntime> = runtime;
        Ok(ManagedLlamaSlot {
            http,
            origin: conn.origin,
            token: conn.token,
            ctx_size: record.options.ctx_size,
            timeout,
            on_drop: Some(Box::new(move || {
                runtime_for_drop.schedule_idle_unload(idle_unload_seconds, generation);
            })),
            _permit: Some(permit),
            _lease: Some(lease),
        })
    }
}

async fn translate_managed_llama_with(
    executor: ManagedLlamaExecutor<'_>,
    profile: &ApiProfile,
    request: &TranslationRequest<'_>,
) -> Result<TranslationResult, TranslationError> {
    let model = &request.target_config.model;
    let target = &request.target_config.target_language;
    let source = request.source_language;
    match executor.resolve_protocol(model) {
        LocalTranslationProtocol::StandardChat => {
            executor.translate_standard_chat(profile, request).await
        }
        LocalTranslationProtocol::PlamoPfml3 => {
            if !plamo_supports_language(target) {
                return Err(error(
                    "translation.invalid_target_language",
                    format!("PLaMo does not support target language: {target}"),
                    false,
                ));
            }
            let slot = executor.acquire_raw_completion_slot(model).await?;
            let glossary = executor.glossary_rules(source, target);
            let max_prompt_tokens = (slot.ctx_size as usize).saturating_sub(1_024).max(512);
            let translated = plamo::translate_with_limits(
                &slot.http,
                &slot.origin,
                &slot.token,
                plamo::CompletionRequest {
                    text: request.text,
                    source,
                    target,
                    context: request.context,
                    glossary: &glossary,
                    max_chars: request.prompt.max_chars as usize,
                    room_context: request.room_context,
                },
                max_prompt_tokens,
                slot.timeout,
                request.on_progress,
            )
            .await?;
            Ok(TranslationResult::new(
                translated,
                source,
                target,
                profile.provider.clone(),
                Some(model.clone()),
            ))
        }
        LocalTranslationProtocol::TranslateGemma => {
            let slot = executor.acquire_raw_completion_slot(model).await?;
            let translated = local_adapters::translate_gemma(
                &slot.http,
                &slot.origin,
                &slot.token,
                request.text,
                source,
                target,
                slot.timeout,
                request.on_progress,
            )
            .await?;
            Ok(TranslationResult::new(
                translated,
                source,
                target,
                profile.provider.clone(),
                Some(model.clone()),
            ))
        }
        LocalTranslationProtocol::IndexTranslate => {
            let glossary = executor.glossary_rules(source, target);
            let input = local_adapters::build_index_translate_prompt(
                request.text,
                source,
                target,
                request.context,
                &glossary,
                request.room_context,
                request.prompt.max_chars as usize,
            );
            let translated = executor
                .generate_with_sampling(
                    LlmRequest {
                        model,
                        instructions: "",
                        input: &input,
                        max_output_tokens: None,
                        thinking_enabled: false,
                        reasoning_control: None,
                    },
                    Some(SamplingOverrides::greedy()),
                    request.on_progress,
                )
                .await?;
            Ok(TranslationResult::new(
                translated,
                source,
                target,
                profile.provider.clone(),
                Some(model.clone()),
            ))
        }
        LocalTranslationProtocol::HunyuanMt => {
            let glossary = executor.glossary_rules(source, target);
            let input = local_adapters::build_hunyuan_mt_prompt(
                request.text,
                source,
                target,
                request.context,
                &glossary,
                request.room_context,
                request.prompt.max_chars as usize,
            );
            let translated = executor
                .generate_with_sampling(
                    LlmRequest {
                        model,
                        instructions: "",
                        input: &input,
                        max_output_tokens: None,
                        thinking_enabled: false,
                        reasoning_control: None,
                    },
                    Some(SamplingOverrides::hunyuan_mt()),
                    request.on_progress,
                )
                .await?;
            Ok(TranslationResult::new(
                translated,
                source,
                target,
                profile.provider.clone(),
                Some(model.clone()),
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use crate::config::{TranslationPromptConfig, TranslationTargetConfig};
    use crate::llm::local_models::{CustomLocalModels, ImportLocalModelInput};
    use crate::providers;

    use super::*;

    struct SamplingCall {
        model: String,
        instructions: String,
        input: String,
        thinking_enabled: bool,
        sampling: Option<SamplingOverrides>,
    }

    pub(super) struct MockManagedLlamaBackend {
        pub(super) protocol: LocalTranslationProtocol,
        http: reqwest::Client,
        origin: String,
        unload_calls: Arc<Mutex<Vec<(u32, u64)>>>,
        sampling_calls: Arc<Mutex<Vec<SamplingCall>>>,
        standard_chat_calls: Arc<Mutex<Vec<String>>>,
        sampling_response: String,
    }

    impl MockManagedLlamaBackend {
        fn new(protocol: LocalTranslationProtocol, origin: String) -> Self {
            Self {
                protocol,
                http: crate::http_client_builder().no_proxy().build().unwrap(),
                origin,
                unload_calls: Arc::new(Mutex::new(Vec::new())),
                sampling_calls: Arc::new(Mutex::new(Vec::new())),
                standard_chat_calls: Arc::new(Mutex::new(Vec::new())),
                sampling_response: "translated-sampling".into(),
            }
        }

        pub(super) fn translate_standard_chat(
            &self,
            profile: &ApiProfile,
            request: &TranslationRequest<'_>,
        ) -> Result<TranslationResult, TranslationError> {
            self.standard_chat_calls
                .lock()
                .unwrap()
                .push(request.text.to_owned());
            Ok(TranslationResult::new(
                "standard-chat-output".into(),
                request.source_language,
                &request.target_config.target_language,
                profile.provider.clone(),
                Some(request.target_config.model.clone()),
            ))
        }

        pub(super) fn acquire_slot(&self) -> ManagedLlamaSlot {
            let unload_calls = Arc::clone(&self.unload_calls);
            ManagedLlamaSlot {
                http: self.http.clone(),
                origin: self.origin.clone(),
                token: "test-token".into(),
                ctx_size: 4096,
                timeout: Duration::from_secs(15),
                on_drop: Some(Box::new(move || {
                    unload_calls.lock().unwrap().push((90, 7));
                })),
                _permit: None,
                _lease: None,
            }
        }

        pub(super) fn generate_with_sampling(
            &self,
            request: LlmRequest<'_>,
            sampling: Option<SamplingOverrides>,
        ) -> String {
            self.sampling_calls.lock().unwrap().push(SamplingCall {
                model: request.model.to_owned(),
                instructions: request.instructions.to_owned(),
                input: request.input.to_owned(),
                thinking_enabled: request.thinking_enabled,
                sampling,
            });
            self.sampling_response.clone()
        }
    }

    fn write_test_gguf(dir: &std::path::Path, name: &str, arch: &str, model_name: &str) -> String {
        let path = dir.join(name);
        let mut out = Vec::new();
        out.extend_from_slice(b"GGUF");
        out.extend_from_slice(&3u32.to_le_bytes());
        out.extend_from_slice(&0u64.to_le_bytes());
        out.extend_from_slice(&2u64.to_le_bytes());
        for (k, v) in [("general.architecture", arch), ("general.name", model_name)] {
            out.extend_from_slice(&(k.len() as u64).to_le_bytes());
            out.extend_from_slice(k.as_bytes());
            out.extend_from_slice(&8u32.to_le_bytes());
            out.extend_from_slice(&(v.len() as u64).to_le_bytes());
            out.extend_from_slice(v.as_bytes());
        }
        std::fs::write(&path, out).unwrap();
        path.to_string_lossy().into_owned()
    }

    #[tokio::test]
    async fn translate_managed_llama_exercises_all_five_protocols_and_idle_unload() {
        use axum::{
            Json, Router,
            body::Body,
            http::{StatusCode, header},
            response::Response,
            routing::post,
        };
        use futures_util::stream;
        use std::convert::Infallible;

        let captured = Arc::new(Mutex::new(Vec::<serde_json::Value>::new()));
        let fail_completions = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let captured_post = Arc::clone(&captured);
        let fail_post = Arc::clone(&fail_completions);
        let app = Router::new()
            .route(
                "/tokenize",
                post(|| async { Json(serde_json::json!({ "tokens": [1, 2, 3] })) }),
            )
            .route(
                "/v1/completions",
                post(move |Json(body): Json<serde_json::Value>| {
                    let captured_post = Arc::clone(&captured_post);
                    let fail_post = Arc::clone(&fail_post);
                    async move {
                        captured_post.lock().unwrap().push(body);
                        if fail_post.load(std::sync::atomic::Ordering::SeqCst) {
                            return Response::builder()
                                .status(StatusCode::INTERNAL_SERVER_ERROR)
                                .header(header::CONTENT_TYPE, "application/json")
                                .body(Body::from(r#"{"error":{"message":"boom"}}"#))
                                .unwrap();
                        }
                        let sse = "data: {\"choices\":[{\"text\":\"こんにちは\",\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n";
                        Response::builder()
                            .status(StatusCode::OK)
                            .header(header::CONTENT_TYPE, "text/event-stream")
                            .body(Body::from_stream(stream::iter([Ok::<_, Infallible>(
                                axum::body::Bytes::from_static(sse.as_bytes()),
                            )])))
                            .unwrap()
                    }
                }),
            );
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let profile = ApiProfile {
            id: providers::MANAGED_LLAMA_PROFILE_ID.into(),
            provider: providers::LOCAL_LLAMA_PROVIDER.into(),
            enabled_capabilities: vec![CAPABILITY_TEXT_TRANSLATION.into()],
            auth_mode: crate::config::ApiAuthMode::None,
            is_local: true,
            ..ApiProfile::default()
        };
        let prompt = TranslationPromptConfig::default();
        let mut target = TranslationTargetConfig::new("ja");
        target.profile_id = Some(profile.id.clone());
        target.model = "mock-model".into();
        let request = TranslationRequest {
            target_config: &target,
            prompt: &prompt,
            profiles: &[],
            text: "Hello",
            source_language: Some("en"),
            context: &[],
            room_context: None,
            on_progress: None,
            skip_same_language_check: false,
        };

        // 1. StandardChat
        let std_backend =
            MockManagedLlamaBackend::new(LocalTranslationProtocol::StandardChat, origin.clone());
        let std_res = translate_managed_llama_with(
            ManagedLlamaExecutor::Mock(&std_backend),
            &profile,
            &request,
        )
        .await
        .unwrap();
        assert_eq!(std_res.text, "standard-chat-output");
        assert_eq!(
            std_backend.standard_chat_calls.lock().unwrap().as_slice(),
            ["Hello"]
        );

        // 2. PlamoPfml3 (success + idle unload, unsupported language, and error + idle unload)
        let plamo_backend =
            MockManagedLlamaBackend::new(LocalTranslationProtocol::PlamoPfml3, origin.clone());
        let plamo_res = translate_managed_llama_with(
            ManagedLlamaExecutor::Mock(&plamo_backend),
            &profile,
            &request,
        )
        .await
        .unwrap();
        assert_eq!(plamo_res.text, "こんにちは");
        assert_eq!(plamo_res.provider, providers::LOCAL_LLAMA_PROVIDER);
        assert_eq!(plamo_res.model.as_deref(), Some("mock-model"));
        assert_eq!(
            plamo_backend.unload_calls.lock().unwrap().as_slice(),
            [(90, 7)]
        );

        let mut unsupported_target = target.clone();
        unsupported_target.target_language = "sv".into();
        let unsupported_req = TranslationRequest {
            target_config: &unsupported_target,
            ..request
        };
        let unsupported_err = translate_managed_llama_with(
            ManagedLlamaExecutor::Mock(&plamo_backend),
            &profile,
            &unsupported_req,
        )
        .await
        .unwrap_err();
        assert_eq!(unsupported_err.code, "translation.invalid_target_language");
        assert_eq!(plamo_backend.unload_calls.lock().unwrap().len(), 1);

        fail_completions.store(true, std::sync::atomic::Ordering::SeqCst);
        let plamo_err = translate_managed_llama_with(
            ManagedLlamaExecutor::Mock(&plamo_backend),
            &profile,
            &request,
        )
        .await
        .unwrap_err();
        assert_eq!(plamo_err.code, "translation.provider_unavailable");
        assert_eq!(plamo_backend.unload_calls.lock().unwrap().len(), 2);
        fail_completions.store(false, std::sync::atomic::Ordering::SeqCst);

        // 3. TranslateGemma (success + idle unload, and error + idle unload)
        let gemma_backend =
            MockManagedLlamaBackend::new(LocalTranslationProtocol::TranslateGemma, origin.clone());
        let gemma_res = translate_managed_llama_with(
            ManagedLlamaExecutor::Mock(&gemma_backend),
            &profile,
            &request,
        )
        .await
        .unwrap();
        assert_eq!(gemma_res.text, "こんにちは");
        assert_eq!(
            gemma_backend.unload_calls.lock().unwrap().as_slice(),
            [(90, 7)]
        );

        fail_completions.store(true, std::sync::atomic::Ordering::SeqCst);
        let gemma_err = translate_managed_llama_with(
            ManagedLlamaExecutor::Mock(&gemma_backend),
            &profile,
            &request,
        )
        .await
        .unwrap_err();
        assert_eq!(gemma_err.code, "translation.provider_unavailable");
        assert_eq!(gemma_backend.unload_calls.lock().unwrap().len(), 2);
        fail_completions.store(false, std::sync::atomic::Ordering::SeqCst);

        // 4. IndexTranslate (greedy sampling + official prompt)
        let index_backend =
            MockManagedLlamaBackend::new(LocalTranslationProtocol::IndexTranslate, origin.clone());
        let index_res = translate_managed_llama_with(
            ManagedLlamaExecutor::Mock(&index_backend),
            &profile,
            &request,
        )
        .await
        .unwrap();
        assert_eq!(index_res.text, "translated-sampling");
        {
            let calls = index_backend.sampling_calls.lock().unwrap();
            assert_eq!(calls.len(), 1);
            assert_eq!(calls[0].model, "mock-model");
            assert!(calls[0].instructions.is_empty());
            assert!(!calls[0].thinking_enabled);
            assert!(calls[0].input.contains("Hello"));
            let sampling = calls[0].sampling.as_ref().unwrap();
            assert_eq!(sampling.temperature, Some(0.0));
            assert_eq!(sampling.top_p, None);
        }

        // 5. HunyuanMt (hunyuan_mt sampling + official prompt)
        let hymt_backend =
            MockManagedLlamaBackend::new(LocalTranslationProtocol::HunyuanMt, origin.clone());
        let hymt_res = translate_managed_llama_with(
            ManagedLlamaExecutor::Mock(&hymt_backend),
            &profile,
            &request,
        )
        .await
        .unwrap();
        assert_eq!(hymt_res.text, "translated-sampling");
        {
            let calls = hymt_backend.sampling_calls.lock().unwrap();
            assert_eq!(calls.len(), 1);
            assert_eq!(calls[0].model, "mock-model");
            assert!(calls[0].instructions.is_empty());
            assert!(!calls[0].thinking_enabled);
            assert!(calls[0].input.contains("Hello"));
            let sampling = calls[0].sampling.as_ref().unwrap();
            assert_eq!(sampling.temperature, Some(0.7));
            assert_eq!(sampling.top_p, Some(0.6));
            assert_eq!(sampling.top_k, Some(20));
            assert_eq!(sampling.repeat_penalty, Some(1.05));
        }

        server.abort();
    }

    #[tokio::test]
    async fn translate_managed_llama_dispatches_via_real_service_for_all_five_protocols() {
        use axum::{Json, Router, routing::post};

        let app = Router::new().route(
            "/chat/completions",
            post(|| async {
                Json(serde_json::json!({
                    "choices": [{
                        "finish_reason": "stop",
                        "message": { "content": "こんにちは" }
                    }]
                }))
            }),
        );
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let dir = tempfile::tempdir().unwrap();
        let models = Arc::new(CustomLocalModels::load(dir.path().join("reg.json")).unwrap());
        let import = |name: &str, arch: &str, model_name: &str| {
            let path = write_test_gguf(dir.path(), name, arch, model_name);
            models
                .import(ImportLocalModelInput {
                    model_path: path,
                    mmproj_path: None,
                    name: None,
                    capabilities: None,
                    options: None,
                })
                .unwrap()
                .record
                .id
        };
        let qwen_id = import("qwen3-4b.gguf", "qwen3", "Qwen3 4B");
        let plamo_id = import(
            "plamo-3-translate-2b.gguf",
            "plamo3",
            "PLaMo 3 Translate 2B",
        );
        let gemma_id = import("translategemma-4b.gguf", "gemma3", "TranslateGemma 4B");
        let index_id = import("Index-Translate-2B.gguf", "qwen3", "Index-Translate-2B");
        let hymt_id = import("HY-MT1.5-1.8B.gguf", "hunyuan", "HY-MT1.5-1.8B");

        let runtime = Arc::new(crate::llm::local_runtime::LocalLlamaRuntime::new(
            dir.path().to_path_buf(),
            models,
        ));
        let service = TranslationService::new().unwrap().with_local_llama(runtime);
        let prompt = TranslationPromptConfig::default();

        // StandardChat routes through TranslationService::llm against loopback profile.
        let chat_profile = ApiProfile {
            id: "std-chat".into(),
            provider: providers::OPENAI_COMPATIBLE_PROVIDER.into(),
            base_url: Some(origin),
            enabled_capabilities: vec![CAPABILITY_TEXT_TRANSLATION.into()],
            auth_mode: crate::config::ApiAuthMode::None,
            is_local: true,
            ..ApiProfile::default()
        };
        let mut std_target = TranslationTargetConfig::new("ja");
        std_target.model = qwen_id;
        let std_result = service
            .translate_managed_llama(
                &chat_profile,
                &TranslationRequest {
                    target_config: &std_target,
                    prompt: &prompt,
                    profiles: &[],
                    text: "Hello",
                    source_language: Some("en"),
                    context: &[],
                    room_context: None,
                    on_progress: None,
                    skip_same_language_check: false,
                },
            )
            .await
            .unwrap();
        assert_eq!(std_result.text, "こんにちは");

        // PlamoPfml3 validates language before acquiring a runtime slot.
        let managed_profile = ApiProfile {
            id: providers::MANAGED_LLAMA_PROFILE_ID.into(),
            provider: providers::LOCAL_LLAMA_PROVIDER.into(),
            enabled_capabilities: vec![CAPABILITY_TEXT_TRANSLATION.into()],
            auth_mode: crate::config::ApiAuthMode::None,
            is_local: true,
            ..ApiProfile::default()
        };
        let mut plamo_bad_lang = TranslationTargetConfig::new("sv");
        plamo_bad_lang.model = plamo_id.clone();
        let err = service
            .translate_managed_llama(
                &managed_profile,
                &TranslationRequest {
                    target_config: &plamo_bad_lang,
                    prompt: &prompt,
                    profiles: &[],
                    text: "Hello",
                    source_language: Some("en"),
                    context: &[],
                    room_context: None,
                    on_progress: None,
                    skip_same_language_check: false,
                },
            )
            .await
            .unwrap_err();
        assert_eq!(err.code, "translation.invalid_target_language");

        // Dedicated protocols convert LlmError from LocalLlamaRuntime via From<LlmError>.
        for model_id in [plamo_id, gemma_id, index_id, hymt_id] {
            let mut target = TranslationTargetConfig::new("ja");
            target.model = model_id;
            let err = service
                .translate_managed_llama(
                    &managed_profile,
                    &TranslationRequest {
                        target_config: &target,
                        prompt: &prompt,
                        profiles: &[],
                        text: "Hello",
                        source_language: Some("en"),
                        context: &[],
                        room_context: None,
                        on_progress: None,
                        skip_same_language_check: false,
                    },
                )
                .await
                .unwrap_err();
            assert!(
                matches!(err.code, "llm.request_failed" | "llm.unsupported_provider"),
                "unexpected error code: {}",
                err.code
            );
        }

        server.abort();
    }

    #[tokio::test]
    async fn raw_completion_runner_supports_translategemma_and_plamo_limits() {
        use axum::{
            Json, Router,
            body::Body,
            http::{StatusCode, header},
            response::Response,
            routing::post,
        };
        use futures_util::stream;
        use std::convert::Infallible;

        let captured = Arc::new(Mutex::new(Vec::<serde_json::Value>::new()));
        let captured_post = Arc::clone(&captured);
        let app = Router::new()
            .route(
                "/tokenize",
                post(|| async { Json(serde_json::json!({ "tokens": [1, 2, 3] })) }),
            )
            .route(
                "/v1/completions",
                post(move |Json(body): Json<serde_json::Value>| {
                    let captured_post = Arc::clone(&captured_post);
                    async move {
                        captured_post.lock().unwrap().push(body);
                        let sse = "data: {\"choices\":[{\"text\":\"こんにちは\",\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n";
                        Response::builder()
                            .status(StatusCode::OK)
                            .header(header::CONTENT_TYPE, "text/event-stream")
                            .body(Body::from_stream(stream::iter([Ok::<_, Infallible>(
                                axum::body::Bytes::from_static(sse.as_bytes()),
                            )])))
                            .unwrap()
                    }
                }),
            );
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let http = crate::http_client_builder().no_proxy().build().unwrap();

        let plamo_out = plamo::translate_with_limits(
            &http,
            &origin,
            "tok",
            plamo::CompletionRequest {
                text: "Hello",
                source: Some("en"),
                target: "ja",
                context: &[],
                glossary: &[],
                max_chars: 1_000,
                room_context: None,
            },
            2_048,
            Duration::from_secs(15),
            None,
        )
        .await
        .unwrap();
        assert_eq!(plamo_out, "こんにちは");

        let gemma_out = local_adapters::translate_gemma(
            &http,
            &origin,
            "tok",
            "Hello",
            Some("en"),
            "ja",
            Duration::from_secs(15),
            None,
        )
        .await
        .unwrap();
        server.abort();
        assert_eq!(gemma_out, "こんにちは");

        let reqs = captured.lock().unwrap();
        assert_eq!(reqs.len(), 2);
        assert_eq!(
            reqs[0]["stop"],
            serde_json::json!(["<|plamo:tag|>", "<|plamo:bos|>"])
        );
        assert!(
            reqs[0]["prompt"]
                .as_str()
                .unwrap()
                .contains("<|plamo:tag|>dataset")
        );
        assert_eq!(
            reqs[1]["stop"],
            serde_json::json!(["<end_of_turn>", "<eos>"])
        );
        assert!(
            reqs[1]["prompt"]
                .as_str()
                .unwrap()
                .starts_with("<start_of_turn>user\n")
        );
        assert!(!reqs[1]["prompt"].as_str().unwrap().contains("<bos>"));
    }
}
