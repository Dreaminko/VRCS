//! Prompt formatters and raw-completion runners for dedicated translation models.

use std::time::Duration;

use crate::glossary::ResolvedGlossaryRule;
use crate::language_detect;
use crate::providers;

use super::{
    LlmProgress, RoomTranslationContext, TranslationContextEntry, TranslationError, plamo,
};

const TRANSLATEGEMMA_MAX_OUTPUT_TOKENS: u32 = 1_024;
const TRANSLATEGEMMA_STOP_MARKERS: [&str; 2] = ["<end_of_turn>", "<eos>"];

pub(crate) fn is_chinese_code(code: &str) -> bool {
    let normalized = code.trim().replace('_', "-").to_ascii_lowercase();
    let base = normalized.split('-').next().unwrap_or("");
    matches!(base, "zh" | "cmn" | "yue")
}

pub(crate) fn chinese_language_name(code: &str) -> String {
    let trimmed = code.trim();
    let normalized = trimmed.replace('_', "-").to_ascii_lowercase();
    let mapped = match normalized.as_str() {
        "zh-hans" | "zh-cn" | "zh-sg" => "简体中文",
        "zh-hant" | "zh-tw" | "zh-hk" | "zh-mo" => "繁体中文",
        "zh" | "cmn" => "中文",
        "yue-hant" | "yue" => "粤语（繁体）",
        "en" | "en-us" | "en-gb" => "英语",
        "ja" | "ja-jp" => "日语",
        "ko" | "ko-kr" => "韩语",
        "es" | "es-es" | "es-mx" => "西班牙语",
        "fr" | "fr-fr" => "法语",
        "de" | "de-de" => "德语",
        "ru" | "ru-ru" => "俄语",
        "ar" => "阿拉伯语",
        "bg" => "保加利亚语",
        "cs" => "捷克语",
        "da" => "丹麦语",
        "el" => "希腊语",
        "he" | "iw" => "希伯来语",
        "hi" => "印地语",
        "id" | "in" => "印尼语",
        "it" => "意大利语",
        "ms" => "马来语",
        "nb" | "no" => "挪威语",
        "nl" => "荷兰语",
        "pl" => "波兰语",
        "pt-br" => "巴西葡萄牙语",
        "pt-pt" | "pt" => "葡萄牙语",
        "ro" => "罗马尼亚语",
        "sv" => "瑞典语",
        "th" => "泰语",
        "tr" => "土耳其语",
        "uk" => "乌克兰语",
        "vi" => "越南语",
        "fil" | "tl" => "菲律宾语",
        "hu" => "匈牙利语",
        "fi" => "芬兰语",
        _ => "",
    };
    if !mapped.is_empty() {
        return mapped.to_owned();
    }
    if let Some(name) = providers::translation_language_name(trimmed) {
        return name.to_owned();
    }
    let base = normalized.split('-').next().unwrap_or("");
    if let Some(name) = providers::translation_language_name(base) {
        return name.to_owned();
    }
    trimmed.to_owned()
}

pub(crate) fn english_language_name_and_code(code: &str) -> (String, String) {
    let trimmed = code.trim();
    let canonical = trimmed.replace('_', "-");
    let lower = canonical.to_ascii_lowercase();
    let (name, normalized_code) = match lower.as_str() {
        "zh-hans" | "zh-cn" | "zh-sg" => ("Chinese (Simplified)", "zh-Hans"),
        "zh-hant" | "zh-tw" | "zh-hk" | "zh-mo" => ("Chinese (Traditional)", "zh-Hant"),
        "zh" | "cmn" => ("Chinese", "zh"),
        "yue-hant" => ("Cantonese (Traditional)", "yue-Hant"),
        "yue" => ("Cantonese", "yue"),
        "pt-br" => ("Portuguese (Brazil)", "pt-BR"),
        "pt-pt" => ("Portuguese (Portugal)", "pt-PT"),
        "pt" => ("Portuguese", "pt"),
        "tl" => ("Tagalog", "tl"),
        "fil" => ("Filipino", "fil"),
        "iw" => ("Hebrew", "he"),
        "in" => ("Indonesian", "id"),
        "no" => ("Norwegian", "nb"),
        _ => {
            if let Some(name) = providers::translation_language_name(&canonical) {
                return (name.to_owned(), canonical);
            }
            let base = lower.split('-').next().unwrap_or("");
            if let Some(name) = providers::translation_language_name(base) {
                return (name.to_owned(), canonical);
            }
            return (canonical.clone(), canonical);
        }
    };
    (name.to_owned(), normalized_code.to_owned())
}

fn resolve_source_language<'a>(source: Option<&'a str>, text: &str) -> Option<&'a str> {
    let _ = text;
    source.filter(|lang| language_detect::has_explicit_language(Some(lang)))
}

fn resolved_source_or_detected(source: Option<&str>, text: &str) -> Option<String> {
    resolve_source_language(source, text)
        .map(str::to_owned)
        .or_else(|| language_detect::detect_language(text).map(str::to_owned))
}

fn filter_glossary<'a>(
    glossary: &'a [ResolvedGlossaryRule],
    text: &str,
) -> Vec<(&'a str, &'a str)> {
    let text_trimmed = text.trim();
    let text_lower = (!text_trimmed.is_empty()).then(|| text_trimmed.to_lowercase());
    glossary
        .iter()
        .filter_map(|rule| {
            let source = rule.source.trim();
            if source.is_empty() {
                return None;
            }
            if let Some(lower_text) = text_lower.as_deref() {
                let matched = if rule.case_sensitive {
                    text_trimmed.contains(source)
                } else {
                    lower_text.contains(&source.to_lowercase())
                };
                if !matched {
                    return None;
                }
            }
            let target = rule
                .target
                .as_deref()
                .map(str::trim)
                .filter(|t| !t.is_empty())
                .unwrap_or(source);
            Some((source, target))
        })
        .collect()
}

fn format_context_lines(
    context: &[TranslationContextEntry],
    room_context: Option<&RoomTranslationContext>,
    max_chars: usize,
) -> Vec<String> {
    let mut lines = Vec::new();
    let mut speaker_line = None;
    if let Some(room) = room_context {
        if let Some(world) = room
            .world_name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            lines.push(format!("World: {world}"));
        }
        let mut sorted_participants: Vec<_> = room.participants.iter().collect();
        sorted_participants.sort_by(|a, b| {
            crate::room_context::label_sort_key(&a.label)
                .cmp(&crate::room_context::label_sort_key(&b.label))
                .then_with(|| a.display_name.cmp(&b.display_name))
        });
        let participants: Vec<String> = sorted_participants
            .into_iter()
            .filter_map(|member| {
                let label = member.label.trim();
                let display = member.display_name.trim();
                (!label.is_empty() && !display.is_empty()).then(|| format!("{label} ({display})"))
            })
            .collect();
        if !participants.is_empty() {
            lines.push(format!("Participants: {}", participants.join(", ")));
        }
        if let Some(speaker) = room.current_speaker.as_ref() {
            let label = speaker.label.trim();
            let display = speaker.display_name.trim();
            if !label.is_empty() && !display.is_empty() {
                speaker_line = Some(format!("Speaker: {label} ({display})"));
            }
        }
    }

    let mut used_chars = lines
        .iter()
        .chain(speaker_line.iter())
        .map(|line| line.chars().count() + 1)
        .sum::<usize>();
    let mut recent = Vec::new();
    for entry in context.iter().rev() {
        let text = entry.text.trim();
        if text.is_empty() {
            continue;
        }
        let formatted = if let Some(label) =
            room_context.and_then(|room| room.label_for(entry.speaker.as_ref()))
        {
            format!("[{label}] {text}")
        } else {
            text.to_owned()
        };
        let entry_chars = formatted.chars().count() + 1;
        if max_chars > 0 && used_chars + entry_chars > max_chars {
            break;
        }
        used_chars += entry_chars;
        recent.push(formatted);
    }
    recent.reverse();
    lines.extend(recent);
    if let Some(speaker) = speaker_line {
        lines.push(speaker);
    }
    lines
}

/// Builds a raw Gemma 3 turn prompt for TranslateGemma (without leading `<bos>`,
/// because `llama-server` `/v1/completions` prepends BOS automatically).
pub(crate) fn build_translategemma_prompt(
    text: &str,
    source: Option<&str>,
    target: &str,
) -> String {
    let text = text.trim();
    let (tgt_name, tgt_code) = english_language_name_and_code(target);
    let instruction = if let Some(src_raw) = resolved_source_or_detected(source, text) {
        let (src_name, src_code) = english_language_name_and_code(&src_raw);
        format!(
            "You are a professional {src_name} ({src_code}) to {tgt_name} ({tgt_code}) translator. \
Your goal is to accurately convey the meaning and nuances of the original {src_name} text while adhering to {tgt_name} grammar, vocabulary, and cultural sensitivities. \
Produce only the {tgt_name} translation, without any additional explanations or commentary. \
Please translate the following {src_name} text into {tgt_name}:"
        )
    } else {
        format!(
            "You are a professional translator into {tgt_name} ({tgt_code}). \
Your goal is to accurately convey the meaning and nuances of the original text while adhering to {tgt_name} grammar, vocabulary, and cultural sensitivities. \
Produce only the {tgt_name} translation, without any additional explanations or commentary. \
Please translate the following text into {tgt_name}:"
        )
    };
    format!("<start_of_turn>user\n{instruction}\n\n\n{text}<end_of_turn>\n<start_of_turn>model\n")
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn translate_gemma(
    http: &reqwest::Client,
    origin: &str,
    token: &str,
    text: &str,
    source: Option<&str>,
    target: &str,
    timeout: Duration,
    on_progress: Option<&LlmProgress>,
) -> Result<String, TranslationError> {
    let prompt = build_translategemma_prompt(text, source, target);
    plamo::stream_raw_completion(
        http,
        origin,
        token,
        &prompt,
        0.0,
        TRANSLATEGEMMA_MAX_OUTPUT_TOKENS,
        &TRANSLATEGEMMA_STOP_MARKERS,
        timeout,
        "Local TranslateGemma",
        on_progress,
    )
    .await
}

/// Builds the official single-user prompt for Index-Translate (plain or `instTrans`).
/// Caller must send `instructions = ""` so no separate `system` message is emitted.
pub(crate) fn build_index_translate_prompt(
    text: &str,
    source: Option<&str>,
    target: &str,
    context: &[TranslationContextEntry],
    glossary: &[ResolvedGlossaryRule],
    room_context: Option<&RoomTranslationContext>,
    max_context_chars: usize,
) -> String {
    let text = text.trim();
    let target_zh = chinese_language_name(target);
    let matched_glossary = filter_glossary(glossary, text);
    let context_lines = format_context_lines(context, room_context, max_context_chars);
    let is_hant = language_detect::is_traditional_chinese_locale(target);

    if matched_glossary.is_empty() && context_lines.is_empty() && !is_hant {
        return match resolve_source_language(source, text) {
            Some(src) => {
                let source_zh = chinese_language_name(src);
                format!(
                    "请将以下{source_zh}文本翻译为{target_zh}，直接输出翻译结果，不要进行任何解释。\n{text}"
                )
            }
            None => format!(
                "请将以下文本翻译为{target_zh}，直接输出翻译结果，不要进行任何解释。\n{text}"
            ),
        };
    }

    let mut constraints = Vec::new();
    if !matched_glossary.is_empty() {
        let pairs = matched_glossary
            .into_iter()
            .map(|(src, tgt)| format!("{src}:{tgt}"))
            .collect::<Vec<_>>()
            .join(", ");
        constraints.push(format!("【硬性要求】严格执行以下术语翻译：{pairs}"));
    }
    if !context_lines.is_empty() {
        constraints.push(format!(
            "【参考上下文，仅用于消除歧义，不要翻译】{}",
            context_lines.join(" | ")
        ));
    }
    if is_hant {
        constraints.push(
            "【硬性要求】严格使用自然的标准繁体中文（偏好台湾用词），不要使用粤语词汇或语法。"
                .to_owned(),
        );
    }
    constraints.push("【硬性要求】直接输出翻译结果，不要进行任何解释。".to_owned());

    let numbered = constraints
        .into_iter()
        .enumerate()
        .map(|(idx, line)| format!("{}. {line}", idx + 1))
        .collect::<Vec<_>>()
        .join("\n");

    format!(
        "请将以下文本翻译成{target_zh}，并且严格遵循所有约束要求。\n\
【源文】\n\
{text}\n\
【约束要求】\n\
{numbered}"
    )
}

/// Builds the official single-user prompt for Tencent HY-MT / Hunyuan-MT models.
/// Caller must send `instructions = ""` so no separate `system` message is emitted.
pub(crate) fn build_hunyuan_mt_prompt(
    text: &str,
    source: Option<&str>,
    target: &str,
    context: &[TranslationContextEntry],
    glossary: &[ResolvedGlossaryRule],
    room_context: Option<&RoomTranslationContext>,
    max_context_chars: usize,
) -> String {
    let text = text.trim();
    let effective_source = resolved_source_or_detected(source, text);
    let involves_chinese =
        is_chinese_code(target) || effective_source.as_deref().is_some_and(is_chinese_code);
    let matched_glossary = filter_glossary(glossary, text);
    let context_lines = format_context_lines(context, room_context, max_context_chars);

    let mut sections = Vec::new();
    if involves_chinese {
        let target_zh = chinese_language_name(target);
        if !matched_glossary.is_empty() {
            let lines = matched_glossary
                .into_iter()
                .map(|(src, tgt)| format!("{src} 翻译成{tgt}"))
                .collect::<Vec<_>>()
                .join("\n");
            sections.push(format!("参考下面的翻译：\n{lines}"));
        }
        let hant_note = if language_detect::is_traditional_chinese_locale(target) {
            "请严格使用自然的标准繁体中文，不要使用粤语。"
        } else {
            ""
        };
        if !context_lines.is_empty() {
            let ctx = context_lines.join("\n");
            sections.push(format!(
                "{ctx}\n参考上面的信息，把下面的文本翻译成{target_zh}，注意不需要翻译上文，也不要额外解释{hant_note}：\n{text}"
            ));
        } else {
            sections.push(format!(
                "将以下文本翻译为{target_zh}，注意只需要输出翻译后的结果，不要额外解释{hant_note}：\n{text}"
            ));
        }
    } else {
        let (target_en, _) = english_language_name_and_code(target);
        if !matched_glossary.is_empty() {
            let lines = matched_glossary
                .into_iter()
                .map(|(src, tgt)| format!("{src} => {tgt}"))
                .collect::<Vec<_>>()
                .join("\n");
            sections.push(format!("Refer to the following glossary:\n{lines}"));
        }
        if !context_lines.is_empty() {
            let ctx = context_lines.join("\n");
            sections.push(format!(
                "{ctx}\nBased on the context above (do not translate the context), translate the following segment into {target_en}, without additional explanation.\n{text}"
            ));
        } else {
            sections.push(format!(
                "Translate the following segment into {target_en}, without additional explanation.\n{text}"
            ));
        }
    }
    sections.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::GlossaryCategory;
    use crate::translation::prompt::RoomSpeakerRef;

    fn glossary_rule(source: &str, target: Option<&str>) -> ResolvedGlossaryRule {
        ResolvedGlossaryRule {
            source: source.into(),
            target: target.map(str::to_owned),
            category: GlossaryCategory::Custom,
            case_sensitive: false,
            note: None,
        }
    }

    fn ctx(text: &str) -> TranslationContextEntry {
        TranslationContextEntry {
            source: "speaker".into(),
            text: text.into(),
            created_at: String::new(),
            speaker: None,
        }
    }

    #[test]
    fn translategemma_uses_explicit_source_detected_source_and_fallback() {
        let explicit = build_translategemma_prompt("Hello world", Some("en"), "ko");
        assert!(explicit.starts_with(
            "<start_of_turn>user\nYou are a professional English (en) to Korean (ko) translator."
        ));
        assert!(explicit.ends_with("\n\n\nHello world<end_of_turn>\n<start_of_turn>model\n"));
        assert!(!explicit.contains("<bos>"));

        let detected = build_translategemma_prompt("こんにちは、元気ですか？", None, "en");
        assert!(detected.contains("Japanese (ja) to English (en)"));

        let fallback = build_translategemma_prompt("Hi", None, "zh-Hans");
        assert!(
            fallback
                .contains("You are a professional translator into Chinese (Simplified) (zh-Hans).")
        );
    }

    #[test]
    fn index_translate_formats_plain_and_insttrans_prompts() {
        let plain_auto = build_index_translate_prompt("Hello", None, "ko", &[], &[], None, 500);
        assert_eq!(
            plain_auto,
            "请将以下文本翻译为韩语，直接输出翻译结果，不要进行任何解释。\nHello"
        );

        let plain_src =
            build_index_translate_prompt("Hello", Some("en"), "ja", &[], &[], None, 500);
        assert_eq!(
            plain_src,
            "请将以下英语文本翻译为日语，直接输出翻译结果，不要进行任何解释。\nHello"
        );

        let room = RoomTranslationContext {
            world_name: Some("Cafe".into()),
            current_speaker: Some(RoomSpeakerRef {
                label: "p1".into(),
                display_name: "Alice".into(),
            }),
            participants: Vec::new(),
            speaker_labels: Default::default(),
        };
        let constrained = build_index_translate_prompt(
            "Meet in VRChat.",
            Some("en"),
            "zh-Hant",
            &[ctx("See you soon")],
            &[
                glossary_rule("VRChat", None),
                glossary_rule("Unused", Some("不用")),
            ],
            Some(&room),
            500,
        );
        assert!(constrained.contains("请将以下文本翻译成繁体中文"));
        assert!(constrained.contains("【源文】\nMeet in VRChat."));
        assert!(constrained.contains("VRChat:VRChat"));
        assert!(!constrained.contains("Unused"));
        assert!(constrained.contains("World: Cafe"));
        assert!(constrained.contains("See you soon"));
        assert!(constrained.contains("繁体中文"));
    }

    #[test]
    fn hunyuan_mt_switches_between_chinese_and_english_templates() {
        let zh_plain =
            build_hunyuan_mt_prompt("Hello world", Some("en"), "zh-Hans", &[], &[], None, 500);
        assert_eq!(
            zh_plain,
            "将以下文本翻译为简体中文，注意只需要输出翻译后的结果，不要额外解释：\nHello world"
        );

        let zh_full = build_hunyuan_mt_prompt(
            "Open the VRChat menu",
            Some("en"),
            "zh-Hant",
            &[ctx("We are in a world.")],
            &[glossary_rule("VRChat", Some("VRChat"))],
            None,
            500,
        );
        assert!(zh_full.contains("参考下面的翻译：\nVRChat 翻译成VRChat"));
        assert!(zh_full.contains("We are in a world."));
        assert!(zh_full.contains("参考上面的信息，把下面的文本翻译成繁体中文"));
        assert!(zh_full.contains("不要使用粤语"));

        let non_zh = build_hunyuan_mt_prompt("Good morning", Some("en"), "ko", &[], &[], None, 500);
        assert_eq!(
            non_zh,
            "Translate the following segment into Korean, without additional explanation.\nGood morning"
        );

        let non_zh_ctx = build_hunyuan_mt_prompt(
            "Open VRChat",
            Some("en"),
            "ja",
            &[ctx("Talking to friends")],
            &[glossary_rule("VRChat", Some("VRChat"))],
            None,
            500,
        );
        assert!(non_zh_ctx.contains("Refer to the following glossary:\nVRChat => VRChat"));
        assert!(non_zh_ctx.contains("Talking to friends"));
        assert!(non_zh_ctx.contains("translate the following segment into Japanese"));
    }
}
