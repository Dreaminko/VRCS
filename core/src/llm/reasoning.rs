use serde_json::{Value, json};

use crate::config::ReasoningSetting;
use crate::providers::{self, BudgetWireStyle, EffortWireStyle, OpenAiProtocolBehavior};

pub(super) use crate::providers::ThinkingControl;

use super::model_catalog::{ModelDetails, ReasoningControl, ReasoningOptions};
use super::{LlmError, LlmRequest};

fn control_error(code: &'static str, detail: impl Into<String>) -> LlmError {
    LlmError {
        code,
        detail: detail.into(),
        retryable: false,
        retry_after: None,
    }
}

fn current_field(details: &ModelDetails, field: &str) -> bool {
    !details.stale
        || details
            .field_sources
            .get(field)
            .or_else(|| details.field_sources.get("reasoning"))
            .is_some_and(|source| matches!(source.as_str(), "provider_api" | "builtin"))
}

/// Use only rules verified for the native endpoint. A compatible endpoint is not
/// the native provider, even when its model ID has the same spelling.
pub(super) fn builtin_options(provider: &str, model: &str) -> Option<ReasoningOptions> {
    let model = providers::normalize_model_id(provider, model);
    providers::llm_hooks(provider)
        .builtin_reasoning_options
        .and_then(|resolve| resolve(model))
}

pub(super) fn add_builtin_options(details: &mut ModelDetails, provider: &str, model: &str) {
    let Some(fallback) = builtin_options(provider, model) else {
        return;
    };
    let public_field = |field: &str| {
        details
            .field_sources
            .get(field)
            .or_else(|| details.field_sources.get("reasoning"))
            .is_some_and(|source| source == "models_dev")
    };
    if details
        .reasoning
        .as_ref()
        .is_some_and(|options| options.supported == Some(false))
        && current_field(details, "reasoning")
        && !public_field("reasoning")
    {
        return;
    }
    let fields = [
        "reasoning",
        "reasoning.controls",
        "reasoning.supported_efforts",
        "reasoning.can_disable",
        "reasoning.supports_dynamic_budget",
    ];
    let current = fields.map(|field| current_field(details, field) && !public_field(field));
    let options = details
        .reasoning
        .get_or_insert_with(ReasoningOptions::default);
    if !current[0] || options.supported.is_none() {
        options.supported = fallback.supported;
    }
    if !current[0] || options.mandatory.is_none() {
        options.mandatory = fallback.mandatory;
        details
            .field_sources
            .insert("reasoning.mandatory".into(), "builtin".into());
    }
    for (index, missing) in [
        (1, options.controls.is_empty()),
        (2, options.supported_efforts.is_none()),
        (3, options.can_disable.is_none()),
        (4, options.supports_dynamic_budget.is_none()),
    ] {
        if !current[index] || missing {
            match index {
                1 => options.controls.clone_from(&fallback.controls),
                2 => options
                    .supported_efforts
                    .clone_from(&fallback.supported_efforts),
                3 => options.can_disable = fallback.can_disable,
                4 => options.supports_dynamic_budget = fallback.supports_dynamic_budget,
                _ => unreachable!(),
            }
            details
                .field_sources
                .insert(fields[index].into(), "builtin".into());
        }
    }
    if !current[0] || !details.field_sources.contains_key("reasoning") {
        details
            .field_sources
            .insert("reasoning".into(), "builtin".into());
    }
}

/// Apply explicit settings once, after legacy mapping and output-cap constraints.
/// An absent setting deliberately leaves the existing request unchanged.
/// Returns whether an explicit setting was active for this request.
pub(super) fn apply_explicit_control(
    body: &mut Value,
    provider: &str,
    request: &LlmRequest<'_>,
    details: Option<&ModelDetails>,
) -> Result<bool, LlmError> {
    let Some(setting) = request.reasoning_control.as_ref() else {
        return Ok(false);
    };
    let hooks = providers::llm_hooks(provider);
    let protocol = hooks.reasoning;
    if !protocol.supports_explicit_control {
        return Err(control_error(
            "llm.reasoning_unsupported",
            "This endpoint has no verified reasoning adjustment protocol",
        ));
    }
    let mut details = details.cloned().unwrap_or_default();
    add_builtin_options(&mut details, provider, request.model);
    if let Some(thinking_control) = hooks.thinking_control
        && let Some(options) = &mut details.reasoning
        && options.mandatory.is_none()
        && thinking_control(request.model) == ThinkingControl::HideOnly
    {
        options.mandatory = Some(true);
    }
    let options = details.reasoning.as_ref().ok_or_else(|| {
        control_error(
            "llm.reasoning_capability_unavailable",
            "Reasoning controls are not confirmed for this model",
        )
    })?;
    if !current_field(&details, "reasoning") {
        return Err(control_error(
            "llm.reasoning_capability_unavailable",
            "Reasoning metadata is out of date",
        ));
    }
    if options.supported == Some(false) {
        return Err(control_error(
            "llm.reasoning_unsupported",
            "This model does not support reasoning controls",
        ));
    }
    let can_disable =
        current_field(&details, "reasoning.can_disable") && options.can_disable == Some(true);
    let has_toggle = current_field(&details, "reasoning.controls")
        && options
            .controls
            .iter()
            .any(|control| matches!(control, ReasoningControl::Toggle));
    if !request.thinking_enabled && options.mandatory != Some(true) && (can_disable || has_toggle) {
        return Ok(false);
    }
    if hooks.output_limit_pointer.starts_with("/generationConfig/")
        && let Some(request_limit) = request.max_output_tokens
        && let Some(limit) = body.pointer_mut(hooks.output_limit_pointer)
        && let Some(current) = limit.as_u64()
    {
        *limit = json!(current.min(u64::from(request_limit)));
    }
    setting.validate().map_err(|detail| {
        control_error(
            match setting {
                ReasoningSetting::BudgetTokens(_) => "llm.reasoning_budget_invalid",
                _ => "llm.reasoning_unsupported",
            },
            detail,
        )
    })?;
    match setting {
        ReasoningSetting::Effort(effort) => {
            if !current_field(&details, "reasoning.supported_efforts")
                || (protocol.requires_provider_api_source
                    && details
                        .field_sources
                        .get("reasoning.supported_efforts")
                        .or_else(|| details.field_sources.get("reasoning"))
                        .is_none_or(|source| source != "provider_api"))
            {
                return Err(control_error(
                    "llm.reasoning_capability_unavailable",
                    "Reasoning effort metadata is out of date",
                ));
            }
            let supported = options.supported_efforts.as_ref().or_else(|| {
                options.controls.iter().find_map(|control| match control {
                    ReasoningControl::Effort { values }
                        if current_field(&details, "reasoning.controls") =>
                    {
                        Some(values)
                    }
                    _ => None,
                })
            });
            if effort == "none" || !supported.is_some_and(|values| values.contains(effort)) {
                return Err(control_error(
                    "llm.reasoning_unsupported",
                    format!("Reasoning effort {effort} is not supported by this model"),
                ));
            }
            // Public metadata cannot broaden the native protocol's verified values.
            if builtin_options(provider, request.model).is_some_and(|native| {
                native
                    .supported_efforts
                    .is_none_or(|values| !values.contains(effort))
            }) {
                return Err(control_error(
                    "llm.reasoning_unsupported",
                    "This effort is not supported by the native model protocol",
                ));
            }
            match protocol.effort_wire {
                EffortWireStyle::OpenAiReasoningObject => {
                    body["reasoning"] = json!({"effort": effort});
                }
                EffortWireStyle::GeminiThinkingLevel => {
                    body["generationConfig"]["thinkingConfig"] = json!({"thinkingLevel": effort});
                }
                EffortWireStyle::OpenRouterReasoning => {
                    body["reasoning"] = json!({"effort": effort, "exclude": true});
                }
                EffortWireStyle::ReasoningEffortField => {
                    body["reasoning_effort"] = json!(effort);
                }
            }
        }
        ReasoningSetting::BudgetTokens(budget) => {
            if protocol.budget_wire == BudgetWireStyle::None {
                return Err(control_error(
                    "llm.reasoning_unsupported",
                    "This endpoint does not support a thinking token budget",
                ));
            }
            if !current_field(&details, "reasoning.controls")
                || (protocol.requires_provider_api_source
                    && !current_field(&details, "reasoning.supports_max_tokens"))
            {
                return Err(control_error(
                    "llm.reasoning_capability_unavailable",
                    "Reasoning budget metadata is out of date",
                ));
            }
            let bounds = options.controls.iter().find_map(|control| match control {
                ReasoningControl::BudgetTokens { min, max } => Some((*min, *max)),
                _ => None,
            });
            let bounds = if protocol.requires_provider_api_source
                && options.supports_max_tokens == Some(true)
            {
                bounds.or(Some((Some(1), None)))
            } else {
                bounds
            };
            let (min, max) = bounds.ok_or_else(|| {
                control_error(
                    "llm.reasoning_unsupported",
                    "This model has no confirmed reasoning budget control",
                )
            })?;
            if protocol.requires_provider_api_source && options.supports_max_tokens != Some(true) {
                return Err(control_error(
                    "llm.reasoning_unsupported",
                    "The gateway does not confirm token budget support",
                ));
            }
            if protocol.requires_provider_api_source
                && details
                    .field_sources
                    .get("reasoning.supports_max_tokens")
                    .or_else(|| details.field_sources.get("reasoning"))
                    .is_none_or(|source| source != "provider_api")
            {
                return Err(control_error(
                    "llm.reasoning_capability_unavailable",
                    "The gateway token-budget declaration is unavailable",
                ));
            }
            let dynamic = *budget == -1
                && protocol.supports_dynamic_budget
                && current_field(&details, "reasoning.supports_dynamic_budget")
                && options.supports_dynamic_budget == Some(true);
            let native_bounds = builtin_options(provider, request.model).and_then(|native| {
                native
                    .controls
                    .into_iter()
                    .find_map(|control| match control {
                        ReasoningControl::BudgetTokens { min, max } => Some((min, max)),
                        _ => None,
                    })
            });
            let in_range = |(min, max): (Option<i64>, Option<u32>)| {
                *budget > 0
                    && min.is_none_or(|min| *budget >= min.max(1))
                    && max.is_none_or(|max| *budget <= i64::from(max))
            };
            if !dynamic
                && (!in_range((min, max)) || native_bounds.is_some_and(|bounds| !in_range(bounds)))
            {
                return Err(control_error(
                    "llm.reasoning_budget_invalid",
                    "Thinking budget is outside the supported model range",
                ));
            }
            let limit = body.pointer(hooks.output_limit_pointer);
            let limit_violation = match limit.and_then(Value::as_i64) {
                Some(limit) => *budget >= limit,
                None => request.max_output_tokens.is_some(),
            };
            if !dynamic && limit_violation {
                return Err(control_error(
                    "llm.reasoning_budget_invalid",
                    "Thinking budget must be smaller than the final total output token limit",
                ));
            }
            match protocol.budget_wire {
                BudgetWireStyle::GeminiThinkingBudget => {
                    body["generationConfig"]["thinkingConfig"] = json!({"thinkingBudget": budget});
                }
                BudgetWireStyle::OpenRouterMaxTokens => {
                    body["reasoning"] = json!({"max_tokens": budget, "exclude": true});
                }
                BudgetWireStyle::ThinkingBudgetField => {
                    body["thinking_budget"] = json!(budget);
                }
                BudgetWireStyle::None => unreachable!(),
            }
        }
    }
    if let Some(post) = hooks.post_explicit_reasoning {
        post(body, setting, options, has_toggle, can_disable);
    }
    Ok(true)
}

#[cfg(test)]
pub(super) fn thinking_control(behavior: OpenAiProtocolBehavior, model: &str) -> ThinkingControl {
    providers::llm_hooks_for_behavior(behavior)
        .thinking_control
        .map_or(ThinkingControl::Unsupported, |resolve| resolve(model))
}

pub(super) fn apply_chat_completion_reasoning(
    body: &mut Value,
    behavior: OpenAiProtocolBehavior,
    model: &str,
    enabled: bool,
    stream: bool,
) {
    if let Some(apply) = providers::llm_hooks_for_behavior(behavior).apply_chat_reasoning {
        apply(body, model, enabled, stream);
    }
}

pub(super) fn should_filter_inline_reasoning(
    behavior: OpenAiProtocolBehavior,
    model: &str,
) -> bool {
    providers::llm_hooks_for_behavior(behavior)
        .should_filter_inline_reasoning
        .is_some_and(|filter| filter(model))
}

pub(super) fn sanitize_response_text(
    behavior: OpenAiProtocolBehavior,
    model: &str,
    text: &str,
) -> String {
    if !should_filter_inline_reasoning(behavior, model) {
        return text.trim().to_owned();
    }
    let text = match (text.find("</think>"), text.find("<think>")) {
        (Some(close), open) if open.is_none_or(|open| close < open) => {
            &text[close + "</think>".len()..]
        }
        _ => text,
    };
    let mut filter = InlineReasoningFilter::default();
    let mut output = filter.push(text);
    output.push_str(&filter.finish());
    output.trim().to_owned()
}

#[derive(Debug, Default)]
pub(super) struct InlineReasoningFilter {
    inside_think: bool,
    pending: String,
}

impl InlineReasoningFilter {
    pub(super) fn push(&mut self, text: &str) -> String {
        const OPEN: &str = "<think>";
        const CLOSE: &str = "</think>";

        self.pending.push_str(text);
        let mut visible = String::new();
        loop {
            let tag = if self.inside_think { CLOSE } else { OPEN };
            if let Some(position) = self.pending.find(tag) {
                if !self.inside_think {
                    visible.push_str(&self.pending[..position]);
                }
                self.pending.drain(..position + tag.len());
                self.inside_think.toggle();
                continue;
            }

            let keep = partial_tag_suffix_len(&self.pending, tag);
            if self.inside_think {
                if keep == 0 {
                    self.pending.clear();
                } else {
                    self.pending.drain(..self.pending.len() - keep);
                }
            } else {
                let visible_end = self.pending.len() - keep;
                visible.push_str(&self.pending[..visible_end]);
                self.pending.drain(..visible_end);
            }
            return visible;
        }
    }

    pub(super) fn finish(&mut self) -> String {
        if self.inside_think {
            self.pending.clear();
            return String::new();
        }
        std::mem::take(&mut self.pending)
    }
}

fn partial_tag_suffix_len(text: &str, tag: &str) -> usize {
    (1..tag.len())
        .rev()
        .find(|length| text.ends_with(&tag[..*length]))
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mimo_reasoning_exposes_only_verified_toggles() {
        for model in [
            "mimo-v2.6-flash",
            "mimo-v2.6-pro",
            "mimo-v2.6-pro-ultraspeed",
        ] {
            let options = builtin_options("mimo", model).unwrap();
            assert_eq!(options.can_disable, Some(true));
            assert_eq!(options.mandatory, Some(false));
            assert!(matches!(
                options.controls.as_slice(),
                [ReasoningControl::Toggle]
            ));
            assert!(options.supported_efforts.is_none());
        }
        for model in ["mimo-v2.5-asr", "mimo-v2.5", "mimo-future"] {
            assert!(builtin_options("mimo", model).is_none());
        }
        assert!(builtin_options("openai_compatible", "mimo-v2.6-flash").is_none());
    }

    #[test]
    fn deepseek_alias_efforts_work_without_catalog_metadata_and_preserve_the_toggle() {
        for model in [
            "deepseek-flash",
            "deepseek-v4-flash",
            "deepseek-v4-flash-vision-exp",
            "deepseek-v4-pro",
        ] {
            for effort in ["low", "high", "max"] {
                let mut request = LlmRequest {
                    model,
                    instructions: "Answer",
                    input: "Hello",
                    max_output_tokens: Some(1024),
                    thinking_enabled: true,
                    reasoning_control: Some(ReasoningSetting::Effort(effort.into())),
                };
                let mut body = json!({"max_tokens": 1024, "temperature": 0.7});
                assert!(apply_explicit_control(&mut body, "deepseek", &request, None).unwrap());
                assert_eq!(body["reasoning_effort"], effort, "{model}");
                assert_eq!(body["thinking"]["type"], "enabled");
                assert!(body.get("temperature").is_none());

                request.thinking_enabled = false;
                let original = json!({"max_tokens": 1024, "thinking": {"type": "disabled"}});
                let mut body = original.clone();
                assert!(!apply_explicit_control(&mut body, "deepseek", &request, None).unwrap());
                assert_eq!(body, original, "{model}");

                request.thinking_enabled = true;
                request.reasoning_control = Some(ReasoningSetting::Effort("medium".into()));
                assert_eq!(
                    apply_explicit_control(&mut body, "deepseek", &request, None)
                        .unwrap_err()
                        .code,
                    "llm.reasoning_unsupported"
                );
            }
        }
    }

    #[test]
    fn explicit_controls_use_native_fields_and_keep_mandatory_reasoning_active() {
        use crate::config::ReasoningSetting;
        for (provider, model, setting, pointer, expected) in [
            (
                "openai",
                "gpt-5-mini",
                ReasoningSetting::Effort("high".into()),
                "/reasoning/effort",
                json!("high"),
            ),
            (
                "gemini",
                "gemini-2.5-pro",
                ReasoningSetting::BudgetTokens(128),
                "/generationConfig/thinkingConfig/thinkingBudget",
                json!(128),
            ),
            (
                "groq",
                "openai/gpt-oss-120b",
                ReasoningSetting::Effort("low".into()),
                "/reasoning_effort",
                json!("low"),
            ),
        ] {
            let request = super::super::LlmRequest {
                model,
                instructions: "Answer",
                input: "Hello",
                max_output_tokens: Some(1024),
                thinking_enabled: false,
                reasoning_control: Some(setting),
            };
            let mut body = json!({"max_output_tokens": 1024, "max_tokens": 1024, "generationConfig": {"maxOutputTokens": 1024}});
            apply_explicit_control(&mut body, provider, &request, None).unwrap();
            assert_eq!(body.pointer(pointer), Some(&expected), "{provider}");
        }
    }

    #[test]
    fn verified_fallback_survives_stale_public_fields_without_inventing_models() {
        let stale = ModelDetails {
            stale: true,
            reasoning: Some(ReasoningOptions {
                supported: Some(true),
                supported_efforts: Some(vec!["invented".into()]),
                ..Default::default()
            }),
            field_sources: [("reasoning".into(), "models_dev".into())].into(),
            ..Default::default()
        };
        let mut request = LlmRequest {
            model: "gpt-5-mini-2025-08-07",
            instructions: "Answer",
            input: "Hello",
            max_output_tokens: Some(1024),
            thinking_enabled: false,
            reasoning_control: Some(ReasoningSetting::Effort("high".into())),
        };
        let mut body = json!({"max_output_tokens": 1024});
        apply_explicit_control(&mut body, "openai", &request, Some(&stale)).unwrap();
        assert_eq!(body["reasoning"]["effort"], "high");
        request.model = "gpt-5-2099-custom";
        assert_eq!(
            apply_explicit_control(&mut body, "openai", &request, Some(&stale))
                .unwrap_err()
                .code,
            "llm.reasoning_capability_unavailable"
        );
        request.model = "gemini-2.5-pro";
        request.reasoning_control = Some(ReasoningSetting::BudgetTokens(128));
        let mut body = json!({"generationConfig": {"maxOutputTokens": 2048}});
        apply_explicit_control(&mut body, "gemini", &request, Some(&stale)).unwrap();
        assert_eq!(body["generationConfig"]["maxOutputTokens"], 1024);
    }

    #[test]
    fn gateway_missing_fields_cannot_inherit_explicit_controls_from_public_metadata() {
        let mut catalog = super::super::openrouter::parse_catalog(&json!({"data": [{
            "id": "gateway-model", "architecture": {"output_modalities": ["text"]},
            "reasoning": {"mandatory": true}
        }]}));
        let details = catalog.model_details.get_mut("gateway-model").unwrap();
        details.supplement(&ModelDetails {
            reasoning: Some(ReasoningOptions {
                supported: Some(true),
                supported_efforts: Some(vec!["high".into()]),
                controls: vec![ReasoningControl::BudgetTokens {
                    min: Some(1),
                    max: Some(1024),
                }],
                supports_max_tokens: Some(true),
                ..Default::default()
            }),
            ..Default::default()
        });
        let mut request = LlmRequest {
            model: "gateway-model",
            instructions: "Answer",
            input: "Hello",
            max_output_tokens: Some(1024),
            thinking_enabled: false,
            reasoning_control: Some(ReasoningSetting::Effort("high".into())),
        };
        let mut body = json!({"max_tokens": 1024});
        assert_eq!(
            apply_explicit_control(&mut body, "openrouter", &request, Some(details))
                .unwrap_err()
                .code,
            "llm.reasoning_capability_unavailable"
        );
        request.reasoning_control = Some(ReasoningSetting::BudgetTokens(128));
        assert_eq!(
            apply_explicit_control(&mut body, "openrouter", &request, Some(details))
                .unwrap_err()
                .code,
            "llm.reasoning_unsupported"
        );
    }

    #[test]
    fn explicit_settings_are_ignored_only_when_a_hybrid_model_is_disabled() {
        let request = super::super::LlmRequest {
            model: "qwen/qwen3.8-27b",
            instructions: "Answer",
            input: "Hello",
            max_output_tokens: Some(1024),
            thinking_enabled: false,
            reasoning_control: Some(crate::config::ReasoningSetting::Effort("invalid".into())),
        };
        let original = json!({"max_tokens": 1024, "reasoning_effort": "none"});
        let mut body = original.clone();
        apply_explicit_control(&mut body, "groq", &request, None).unwrap();
        assert_eq!(body, original);
        assert_eq!(
            apply_explicit_control(&mut body, "openai_compatible", &request, None)
                .unwrap_err()
                .code,
            "llm.reasoning_unsupported"
        );
    }

    #[test]
    fn explicit_budget_validates_model_range_dynamic_mode_and_final_total_limit() {
        let mut request = super::super::LlmRequest {
            model: "gemini-2.5-flash-lite",
            instructions: "Answer",
            input: "Hello",
            max_output_tokens: Some(1024),
            thinking_enabled: true,
            reasoning_control: Some(crate::config::ReasoningSetting::BudgetTokens(128)),
        };
        let mut body = json!({"generationConfig": {"maxOutputTokens": 1024}});
        assert_eq!(
            apply_explicit_control(&mut body, "gemini", &request, None)
                .unwrap_err()
                .code,
            "llm.reasoning_budget_invalid"
        );
        request.reasoning_control = Some(crate::config::ReasoningSetting::BudgetTokens(-1));
        apply_explicit_control(&mut body, "gemini", &request, None).unwrap();
        assert_eq!(
            body.pointer("/generationConfig/thinkingConfig/thinkingBudget"),
            Some(&json!(-1))
        );
        request.reasoning_control = Some(crate::config::ReasoningSetting::BudgetTokens(512));
        body["generationConfig"]["maxOutputTokens"] = json!(512);
        assert_eq!(
            apply_explicit_control(&mut body, "gemini", &request, None)
                .unwrap_err()
                .code,
            "llm.reasoning_budget_invalid"
        );
        body["generationConfig"]["maxOutputTokens"] = json!(513);
        apply_explicit_control(&mut body, "gemini", &request, None).unwrap();
        assert_eq!(body["generationConfig"]["maxOutputTokens"], 513);

        request.max_output_tokens = None;
        request.reasoning_control = Some(crate::config::ReasoningSetting::BudgetTokens(512));
        let mut unlimited_body = json!({"generationConfig": {}});
        apply_explicit_control(&mut unlimited_body, "gemini", &request, None).unwrap();
        assert_eq!(
            unlimited_body.pointer("/generationConfig/thinkingConfig/thinkingBudget"),
            Some(&json!(512))
        );
        assert!(
            unlimited_body["generationConfig"]
                .get("maxOutputTokens")
                .is_none()
        );
    }

    #[test]
    fn explicit_protocol_mapping_requires_confirmed_metadata_and_preserves_user_effort() {
        use super::super::model_catalog::{ModelDetails, ReasoningControl, ReasoningOptions};
        let details = ModelDetails {
            reasoning: Some(ReasoningOptions {
                supported: Some(true),
                mandatory: Some(false),
                can_disable: Some(true),
                supported_efforts: Some(vec!["low".into(), "high".into()]),
                controls: vec![ReasoningControl::BudgetTokens {
                    min: Some(128),
                    max: Some(2048),
                }],
                supports_max_tokens: Some(true),
                ..Default::default()
            }),
            field_sources: [("reasoning".into(), "provider_api".into())].into(),
            ..Default::default()
        };
        let mut request = super::super::LlmRequest {
            model: "verified-model",
            instructions: "Answer",
            input: "Hello",
            max_output_tokens: Some(1024),
            thinking_enabled: true,
            reasoning_control: Some(crate::config::ReasoningSetting::Effort("high".into())),
        };
        for (provider, pointer) in [
            ("deepseek", "/reasoning_effort"),
            ("alibaba_cloud", "/reasoning_effort"),
            ("openrouter", "/reasoning/effort"),
        ] {
            let mut body = json!({"max_tokens": 1024});
            details.apply_request(&mut body, provider, true);
            apply_explicit_control(&mut body, provider, &request, Some(&details)).unwrap();
            assert_eq!(body.pointer(pointer), Some(&json!("high")));
        }
        request.reasoning_control = Some(crate::config::ReasoningSetting::BudgetTokens(256));
        for (provider, pointer) in [
            ("alibaba_cloud", "/thinking_budget"),
            ("openrouter", "/reasoning/max_tokens"),
        ] {
            let mut body = json!({"max_tokens": 1024, "reasoning_effort": "low"});
            apply_explicit_control(&mut body, provider, &request, Some(&details)).unwrap();
            assert_eq!(body.pointer(pointer), Some(&json!(256)));
            assert!(body.get("reasoning_effort").is_none());
        }
        let stale = ModelDetails {
            stale: true,
            field_sources: [
                ("reasoning".into(), "provider_api".into()),
                ("reasoning.controls".into(), "models_dev".into()),
            ]
            .into(),
            ..details.clone()
        };
        let mut body = json!({"max_tokens": 1024});
        assert_eq!(
            apply_explicit_control(&mut body, "alibaba_cloud", &request, Some(&stale))
                .unwrap_err()
                .code,
            "llm.reasoning_capability_unavailable"
        );
        assert_eq!(
            apply_explicit_control(&mut body, "qwen_ai", &request, Some(&details))
                .unwrap_err()
                .code,
            "llm.reasoning_unsupported"
        );
    }

    #[test]
    fn classifies_supported_thinking_controls() {
        assert_eq!(
            thinking_control(OpenAiProtocolBehavior::Groq, "qwen/qwen3.6-27b"),
            ThinkingControl::DisableSupported
        );
        assert_eq!(
            thinking_control(OpenAiProtocolBehavior::Groq, "openai/gpt-oss-120b"),
            ThinkingControl::HideOnly
        );
        assert_eq!(
            thinking_control(OpenAiProtocolBehavior::Alibaba, "qwen-plus"),
            ThinkingControl::DisableSupported
        );
        assert_eq!(
            thinking_control(OpenAiProtocolBehavior::Alibaba, "qwen3.8-max"),
            ThinkingControl::DisableSupported
        );
        assert_eq!(
            thinking_control(OpenAiProtocolBehavior::Alibaba, "deepseek-r1"),
            ThinkingControl::HideOnly
        );
        assert_eq!(
            thinking_control(OpenAiProtocolBehavior::Standard, "qwen/qwen3.6-27b"),
            ThinkingControl::Unsupported
        );
    }

    #[test]
    fn qwen_vision_thinking_controls_preserve_fixed_mode_models() {
        for (model, expected) in [
            ("qwen3.8-flash", ThinkingControl::DisableSupported),
            ("qwen3-vl-plus", ThinkingControl::DisableSupported),
            ("qwen3-vl-8b-thinking", ThinkingControl::HideOnly),
            ("qwen3-vl-8b-instruct", ThinkingControl::Unsupported),
        ] {
            assert_eq!(
                thinking_control(OpenAiProtocolBehavior::Alibaba, model),
                expected
            );
            for enabled in [false, true] {
                let mut body = json!({});
                apply_chat_completion_reasoning(
                    &mut body,
                    OpenAiProtocolBehavior::Alibaba,
                    model,
                    enabled,
                    false,
                );
                let toggle =
                    (expected == ThinkingControl::DisableSupported).then(|| json!(enabled));
                assert_eq!(body.get("enable_thinking"), toggle.as_ref(), "{model}");
            }
        }
    }

    #[test]
    fn removes_complete_inline_thinking() {
        assert_eq!(
            sanitize_response_text(
                OpenAiProtocolBehavior::Groq,
                "qwen/qwen3.6-27b",
                "<think>private reasoning</think>Visible answer"
            ),
            "Visible answer"
        );
    }

    #[test]
    fn removes_inline_thinking_when_tags_cross_chunks() {
        let mut filter = InlineReasoningFilter::default();
        assert_eq!(filter.push("<thi"), "");
        assert_eq!(filter.push("nk>private"), "");
        assert_eq!(filter.push(" reasoning</thi"), "");
        assert_eq!(filter.push("nk>Visible"), "Visible");
        assert_eq!(filter.push(" answer"), " answer");
        assert_eq!(filter.finish(), "");
    }

    #[test]
    fn llama_cpp_reasoning_controls_thinking_and_strips_inline_tags() {
        assert_eq!(
            thinking_control(OpenAiProtocolBehavior::LlamaCpp, "local-model"),
            ThinkingControl::DisableSupported
        );

        let mut disabled = json!({});
        apply_chat_completion_reasoning(
            &mut disabled,
            OpenAiProtocolBehavior::LlamaCpp,
            "local-model",
            false,
            false,
        );
        assert_eq!(disabled["chat_template_kwargs"]["enable_thinking"], false);
        assert_eq!(disabled["reasoning_effort"], "none");

        let mut enabled = json!({});
        apply_chat_completion_reasoning(
            &mut enabled,
            OpenAiProtocolBehavior::LlamaCpp,
            "local-model",
            true,
            false,
        );
        assert_eq!(enabled["chat_template_kwargs"]["enable_thinking"], true);
        assert!(enabled.get("reasoning_effort").is_none());

        assert_eq!(
            sanitize_response_text(
                OpenAiProtocolBehavior::LlamaCpp,
                "local-model",
                "<think>internal thoughts</think>OK"
            ),
            "OK"
        );
    }

    #[test]
    fn openai_compatible_reasoning_disables_thinking_via_reasoning_effort() {
        assert_eq!(
            thinking_control(
                OpenAiProtocolBehavior::OpenAiCompatible,
                "workbuddy/fast-model"
            ),
            ThinkingControl::DisableSupported
        );

        let mut disabled = json!({});
        apply_chat_completion_reasoning(
            &mut disabled,
            OpenAiProtocolBehavior::OpenAiCompatible,
            "workbuddy/fast-model",
            false,
            true,
        );
        assert_eq!(disabled["reasoning_effort"], "none");
        assert!(disabled.get("thinking").is_none());
        assert!(disabled.get("enable_thinking").is_none());
        assert!(disabled.get("chat_template_kwargs").is_none());

        let mut enabled = json!({});
        apply_chat_completion_reasoning(
            &mut enabled,
            OpenAiProtocolBehavior::OpenAiCompatible,
            "workbuddy/fast-model",
            true,
            true,
        );
        assert!(enabled.get("reasoning_effort").is_none());
        assert!(enabled.get("thinking").is_none());
        assert!(enabled.get("enable_thinking").is_none());
    }
}
