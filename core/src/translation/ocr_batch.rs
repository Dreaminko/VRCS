//! OCR batch translation, glossary fingerprinting, and JSON array response parsing.

use crate::config::{
    ApiProfile, TranslationBackend, TranslationPromptConfig, TranslationTargetConfig,
};
use crate::llm::{LlmCacheHints, LlmRequest};
use crate::providers::{self, CAPABILITY_TEXT_TRANSLATION, ServiceAdapter};

use super::{
    TranslationError, TranslationPromptBuilder, TranslationService, error, language,
    remote::build_prompt_cache_key,
};

impl TranslationService {
    pub(crate) fn ocr_glossary_text(&self, target_languages: &[&str]) -> String {
        let Some(store) = self.glossary.as_ref() else {
            return String::new();
        };
        if target_languages.is_empty() {
            return String::new();
        }
        if target_languages.len() == 1 {
            return store
                .llm_snapshot_for(None, target_languages[0])
                .formatted()
                .to_owned();
        }
        let mut sections = Vec::new();
        for lang in target_languages {
            let formatted = store.llm_snapshot_for(None, lang).formatted().to_owned();
            if !formatted.trim().is_empty() {
                sections.push(format!("[target: {lang}]\n{}", formatted.trim()));
            }
        }
        sections.join("\n")
    }

    pub(crate) fn ocr_glossary_fingerprint(&self, target_languages: &[&str]) -> [u8; 32] {
        use sha2::{Digest, Sha256};
        Sha256::digest(self.ocr_glossary_text(target_languages).as_bytes()).into()
    }

    pub(crate) fn supports_ocr_batch(
        &self,
        target_config: &TranslationTargetConfig,
        profiles: &[ApiProfile],
    ) -> bool {
        if target_config.backend == TranslationBackend::PlamoLocal {
            return false;
        }
        let Some(profile_id) = target_config.profile_id.as_deref() else {
            return false;
        };
        let Some(profile) = providers::find_profile(profiles, profile_id) else {
            return false;
        };
        if profile.provider == providers::INDEX_TRANSLATE_PROVIDER {
            return false;
        }
        let Ok(resolved) =
            providers::resolve_profile_capability(profile.as_ref(), CAPABILITY_TEXT_TRANSLATION)
        else {
            return false;
        };
        if resolved.service.adapter == ServiceAdapter::ManagedLlamaChatCompletions
            && self
                .llm
                .local_llama_model(&target_config.model)
                .is_some_and(|record| record.resolved_translation_protocol().is_dedicated())
        {
            return false;
        }
        if resolved.service.adapter == ServiceAdapter::VrcsLanChatCompletions
            && target_config.model == providers::VRCS_LAN_PLAMO_MODEL_ID
        {
            return false;
        }
        matches!(
            resolved.service.adapter,
            ServiceAdapter::OpenAiResponses
                | ServiceAdapter::OpenAiChatCompletions { .. }
                | ServiceAdapter::ManagedLlamaChatCompletions
                | ServiceAdapter::VrcsLanChatCompletions
                | ServiceAdapter::AlibabaChatCompletions
                | ServiceAdapter::GeminiGenerateContent
        )
    }

    pub(crate) async fn translate_ocr_batch(
        &self,
        target_config: &TranslationTargetConfig,
        prompt_config: &TranslationPromptConfig,
        profiles: &[ApiProfile],
        texts: &[&str],
    ) -> Result<Vec<String>, TranslationError> {
        if texts.is_empty() {
            return Ok(Vec::new());
        }
        let target = &target_config.target_language;
        language::validate_target_language(target)?;
        let (profile, api_key, adapter) =
            self.resolve_remote_profile(target_config, profiles).await?;
        if !matches!(
            adapter,
            ServiceAdapter::OpenAiResponses
                | ServiceAdapter::OpenAiChatCompletions { .. }
                | ServiceAdapter::ManagedLlamaChatCompletions
                | ServiceAdapter::AlibabaChatCompletions
                | ServiceAdapter::GeminiGenerateContent
        ) {
            return Err(error(
                "translation.unsupported_provider",
                "OCR batch translation requires an LLM provider",
                false,
            ));
        }
        let glossary = self
            .glossary
            .as_ref()
            .map(|glossary| glossary.llm_snapshot_for(None, target));
        let builder = TranslationPromptBuilder::new(prompt_config);
        let builder = match glossary.as_ref() {
            Some(glossary) => builder.with_formatted_glossary(glossary.formatted()),
            None => builder,
        };
        let mut prompt = builder.build(None, target, &[], "");
        let target_label = providers::translation_language_name(target)
            .map(|name| format!("{name} [{target}]"))
            .unwrap_or_else(|| target.to_owned());
        prompt.instructions = format!(
            "{}\n\nTranslate each string in the input JSON array into {target_label}. \
Return ONLY a valid JSON array of translated strings in the exact same order and length as the input array, with no markdown fences or extra text.",
            prompt.instructions,
        );
        let input = serde_json::to_string(texts).map_err(|detail| {
            error(
                "translation.invalid_text",
                format!("Could not serialize batch texts: {detail}"),
                false,
            )
        })?;
        let model = target_config.model.as_str();
        let cache_key = prompt_config
            .cache_optimization_enabled
            .then(|| build_prompt_cache_key(&profile.id, model, target, Some("ocr-batch")));
        let cache_hints = if prompt_config.cache_optimization_enabled {
            LlmCacheHints {
                static_prefix_len: prompt.instructions.len(),
                prompt_cache_key: cache_key.as_deref(),
            }
        } else {
            LlmCacheHints::default()
        };
        let raw = self
            .llm
            .generate_for_capability_with_cache(
                profile.as_ref(),
                &api_key,
                CAPABILITY_TEXT_TRANSLATION,
                LlmRequest {
                    model,
                    instructions: &prompt.instructions,
                    input: &input,
                    max_output_tokens: None,
                    thinking_enabled: target_config.thinking_enabled,
                    reasoning_control: target_config.reasoning_control.clone(),
                },
                cache_hints,
                None,
            )
            .await?;
        parse_batch_translations(&raw, texts.len()).ok_or_else(|| {
            error(
                "translation.batch_parse_failed",
                "Batch LLM output did not match requested JSON array length",
                false,
            )
        })
    }
}

pub(super) fn parse_batch_translations(raw: &str, expected: usize) -> Option<Vec<String>> {
    let trimmed = raw.trim();
    let candidate = trimmed
        .strip_prefix("```")
        .and_then(|rest| {
            let body = rest
                .strip_prefix("json")
                .or_else(|| rest.strip_prefix("JSON"))
                .unwrap_or(rest);
            body.trim_start().strip_suffix("```")
        })
        .unwrap_or(trimmed)
        .trim();
    let items: Vec<String> = serde_json::from_str(candidate).ok()?;
    if items.len() != expected || items.iter().any(|item| item.trim().is_empty()) {
        return None;
    }
    Some(items)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    #[test]
    fn ocr_batch_disabled_for_dedicated_local_gguf_and_enabled_for_standard_chat() {
        use crate::llm::local_models::{CustomLocalModels, ImportLocalModelInput};
        let dir = tempfile::tempdir().unwrap();
        let write_gguf = |name: &str, arch: &str, model_name: &str| {
            let path = dir.path().join(name);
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
            path
        };
        let plamo = write_gguf(
            "plamo-3-translate-2b.gguf",
            "plamo3",
            "PLaMo 3 Translate 2B",
        );
        let gemma = write_gguf("translategemma-4b.gguf", "gemma3", "TranslateGemma 4B");
        let idx = write_gguf("Index-Translate-2B.gguf", "qwen3", "Index-Translate-2B");
        let hymt = write_gguf("HY-MT1.5-1.8B.gguf", "hunyuan", "HY-MT1.5-1.8B");
        let qwen = write_gguf("qwen3-4b.gguf", "qwen3", "Qwen3 4B");

        let models = Arc::new(CustomLocalModels::load(dir.path().join("reg.json")).unwrap());
        let import = |path: std::path::PathBuf| {
            models
                .import(ImportLocalModelInput {
                    model_path: path.to_string_lossy().into_owned(),
                    mmproj_path: None,
                    name: None,
                    capabilities: None,
                    options: None,
                })
                .unwrap()
                .record
                .id
        };
        let dedicated_ids = [import(plamo), import(gemma), import(idx), import(hymt)];
        let standard_id = import(qwen);
        let runtime = Arc::new(crate::llm::local_runtime::LocalLlamaRuntime::new(
            dir.path().to_path_buf(),
            models,
        ));
        let service = TranslationService::new().unwrap().with_local_llama(runtime);

        for id in dedicated_ids {
            let mut target = TranslationTargetConfig::new("ja");
            target.profile_id = Some(providers::MANAGED_LLAMA_PROFILE_ID.into());
            target.model = id;
            assert!(!service.supports_ocr_batch(&target, &[]));
        }
        let mut standard = TranslationTargetConfig::new("ja");
        standard.profile_id = Some(providers::MANAGED_LLAMA_PROFILE_ID.into());
        standard.model = standard_id;
        assert!(service.supports_ocr_batch(&standard, &[]));
    }

    #[test]
    fn parse_batch_translations_handles_json_fences_mismatches_and_empty_items() {
        assert_eq!(
            parse_batch_translations(r#"["こんにちは", "世界"]"#, 2),
            Some(vec!["こんにちは".into(), "世界".into()])
        );
        assert_eq!(
            parse_batch_translations("```json\n[\"こんにちは\", \"世界\"]\n```", 2),
            Some(vec!["こんにちは".into(), "世界".into()])
        );
        assert_eq!(
            parse_batch_translations("```JSON\n[\"Bonjour\"]\n```", 1),
            Some(vec!["Bonjour".into()])
        );
        assert_eq!(
            parse_batch_translations("  ```\n[\"Hola\"]\n```  ", 1),
            Some(vec!["Hola".into()])
        );
        // Length mismatches
        assert_eq!(parse_batch_translations(r#"["only-one"]"#, 2), None);
        assert_eq!(parse_batch_translations(r#"["a", "b", "c"]"#, 2), None);
        // Empty or whitespace-only items
        assert_eq!(parse_batch_translations(r#"["ok", ""]"#, 2), None);
        assert_eq!(parse_batch_translations(r#"["ok", "   "]"#, 2), None);
        // Malformed JSON
        assert_eq!(parse_batch_translations("not json", 1), None);
        assert_eq!(parse_batch_translations(r#"{"a": "b"}"#, 1), None);
    }

    #[tokio::test]
    async fn translate_ocr_batch_validates_inputs_and_rejects_unsupported_providers() {
        let service = TranslationService::new().unwrap();
        let prompt = TranslationPromptConfig::default();

        // Empty input returns empty vector without needing a profile.
        let empty = service
            .translate_ocr_batch(&TranslationTargetConfig::new("ja"), &prompt, &[], &[])
            .await
            .unwrap();
        assert!(empty.is_empty());

        // Invalid target language fails fast.
        let err = service
            .translate_ocr_batch(
                &TranslationTargetConfig::new("bad lang!"),
                &prompt,
                &[],
                &["Hello"],
            )
            .await
            .unwrap_err();
        assert_eq!(err.code, "translation.invalid_target_language");

        // Dedicated non-LLM providers (DeepL, Microsoft) are rejected.
        for (id, provider) in [
            ("deepl-test", providers::DEEPL_PROVIDER),
            ("ms-test", providers::MICROSOFT_PROVIDER),
        ] {
            let profile = ApiProfile {
                id: id.into(),
                provider: provider.into(),
                enabled_capabilities: vec![CAPABILITY_TEXT_TRANSLATION.into()],
                auth_mode: crate::config::ApiAuthMode::None,
                ..ApiProfile::default()
            };
            let mut target = TranslationTargetConfig::new("ja");
            target.profile_id = Some(profile.id.clone());
            let err = service
                .translate_ocr_batch(&target, &prompt, &[profile], &["Hello"])
                .await
                .unwrap_err();
            assert_eq!(err.code, "translation.unsupported_provider");
        }
    }

    #[tokio::test]
    async fn translate_ocr_batch_translates_array_and_handles_parse_failures() {
        use axum::{Json, Router, routing::post};

        let responses = Arc::new(std::sync::Mutex::new(std::collections::VecDeque::from([
            r#"["こんにちは", "ありがとう"]"#.to_owned(),
            "```json\n[\"おはよう\", \"おやすみ\"]\n```".to_owned(),
            r#"["only-one"]"#.to_owned(),
            r#"["ok", "   "]"#.to_owned(),
        ])));
        let captured = Arc::new(std::sync::Mutex::new(Vec::<serde_json::Value>::new()));
        let responses_post = Arc::clone(&responses);
        let captured_post = Arc::clone(&captured);
        let app = Router::new().route(
            "/chat/completions",
            post(move |Json(body): Json<serde_json::Value>| {
                let responses_post = Arc::clone(&responses_post);
                let captured_post = Arc::clone(&captured_post);
                async move {
                    captured_post.lock().unwrap().push(body);
                    let content = responses_post.lock().unwrap().pop_front().unwrap();
                    Json(serde_json::json!({
                        "choices": [{
                            "finish_reason": "stop",
                            "message": { "content": content }
                        }]
                    }))
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        let profile = ApiProfile {
            id: "ocr-llm".into(),
            provider: providers::OPENAI_COMPATIBLE_PROVIDER.into(),
            base_url: Some(origin),
            enabled_capabilities: vec![CAPABILITY_TEXT_TRANSLATION.into()],
            auth_mode: crate::config::ApiAuthMode::None,
            is_local: true,
            ..ApiProfile::default()
        };
        let mut target = TranslationTargetConfig::new("ja");
        target.profile_id = Some(profile.id.clone());
        target.model = "test-model".into();
        let prompt = TranslationPromptConfig::default();
        let service = TranslationService::new().unwrap();

        let plain = service
            .translate_ocr_batch(
                &target,
                &prompt,
                std::slice::from_ref(&profile),
                &["Hello", "Thanks"],
            )
            .await
            .unwrap();
        assert_eq!(plain, vec!["こんにちは", "ありがとう"]);

        let fenced = service
            .translate_ocr_batch(
                &target,
                &prompt,
                std::slice::from_ref(&profile),
                &["Good morning", "Good night"],
            )
            .await
            .unwrap();
        assert_eq!(fenced, vec!["おはよう", "おやすみ"]);

        let mismatch_err = service
            .translate_ocr_batch(
                &target,
                &prompt,
                std::slice::from_ref(&profile),
                &["A", "B"],
            )
            .await
            .unwrap_err();
        assert_eq!(mismatch_err.code, "translation.batch_parse_failed");

        let empty_item_err = service
            .translate_ocr_batch(
                &target,
                &prompt,
                std::slice::from_ref(&profile),
                &["A", "B"],
            )
            .await
            .unwrap_err();
        assert_eq!(empty_item_err.code, "translation.batch_parse_failed");

        server.abort();

        let reqs = captured.lock().unwrap();
        assert_eq!(reqs.len(), 4);
        let messages = reqs[0]["messages"].as_array().unwrap();
        assert_eq!(messages[1]["content"], r#"["Hello","Thanks"]"#);
        assert!(
            messages[0]["content"]
                .as_str()
                .unwrap()
                .contains("exact same order and length as the input array")
        );
    }
}
