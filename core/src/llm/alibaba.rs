use std::time::Duration;

use crate::config::ApiProfile;
use crate::providers::OpenAiProtocolBehavior;

use super::http::list_models as parse_models;
use super::openai_compatible;
use super::{LlmError, LlmProgress, LlmRequest};

pub(super) async fn generate(
    http: &reqwest::Client,
    profile: &ApiProfile,
    api_key: &str,
    request: LlmRequest<'_>,
    on_progress: Option<&LlmProgress>,
) -> Result<String, LlmError> {
    openai_compatible::generate_standard(
        http,
        profile,
        openai_compatible::chat_completions_url(profile)?,
        api_key,
        request,
        crate::providers::definition(&profile.provider)
            .map_or("Alibaba Cloud", |provider| provider.display_name),
        OpenAiProtocolBehavior::Alibaba,
        on_progress,
    )
    .await
}

pub(super) async fn list_models(
    http: &reqwest::Client,
    profile: &ApiProfile,
    api_key: &str,
) -> Result<Vec<String>, LlmError> {
    parse_models(
        http.get(openai_compatible::models_url(profile)?)
            .timeout(Duration::from_millis(profile.timeout_ms))
            .bearer_auth(api_key),
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::ALIBABA_PROVIDER;

    #[test]
    fn qwen_ai_uses_its_own_endpoint_without_workspace_or_region() {
        let profile = ApiProfile {
            provider: crate::providers::QWEN_AI_PROVIDER.into(),
            ..Default::default()
        };
        assert_eq!(
            openai_compatible::models_url(&profile).unwrap(),
            "https://maas.qianwenaiapi.com/compatible-mode/v1/models"
        );
    }

    #[test]
    fn builds_workspace_endpoints_for_supported_regions() {
        for region in [
            "ap-southeast-1",
            "cn-beijing",
            "cn-hongkong",
            "eu-central-1",
            "ap-northeast-1",
            "us-east-1",
        ] {
            let profile = ApiProfile {
                provider: ALIBABA_PROVIDER.into(),
                region: Some(region.into()),
                workspace_id: Some("ws-example".into()),
                ..Default::default()
            };
            let base = format!("https://ws-example.{region}.maas.aliyuncs.com/compatible-mode/v1");
            assert_eq!(
                openai_compatible::chat_completions_url(&profile).unwrap(),
                format!("{base}/chat/completions")
            );
            assert_eq!(
                openai_compatible::models_url(&profile).unwrap(),
                format!("{base}/models")
            );
        }
    }

    #[test]
    fn only_uses_documented_dashscope_hosts_without_a_workspace() {
        for (region, host) in [
            ("singapore", "dashscope-intl.aliyuncs.com"),
            ("china_beijing", "dashscope.aliyuncs.com"),
            ("cn-hongkong", "cn-hongkong.dashscope.aliyuncs.com"),
            ("us-east-1", "dashscope-us.aliyuncs.com"),
        ] {
            let profile = ApiProfile {
                provider: ALIBABA_PROVIDER.into(),
                region: Some(region.into()),
                ..Default::default()
            };
            assert_eq!(
                openai_compatible::models_url(&profile).unwrap(),
                format!("https://{host}/compatible-mode/v1/models")
            );
        }
        for region in ["eu-central-1", "ap-northeast-1"] {
            let profile = ApiProfile {
                provider: ALIBABA_PROVIDER.into(),
                region: Some(region.into()),
                enabled_capabilities: vec![crate::providers::CAPABILITY_TEXT_GENERATION.into()],
                ..Default::default()
            };
            assert_eq!(
                openai_compatible::models_url(&profile).unwrap_err().code,
                "llm.invalid_profile"
            );
            assert_eq!(
                crate::providers::validate_profile_fields(&profile)
                    .unwrap_err()
                    .field,
                "workspace_id"
            );
        }
    }
}
