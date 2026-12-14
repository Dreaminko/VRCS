use serde::{Deserialize, Serialize};

pub const CHATBOX_LIMIT: usize = 144;
pub(crate) const MAX_TEXT_LENGTH: usize = 5_000;
pub(crate) const MAX_CUSTOM_FORMAT_LENGTH: usize = 200;

#[derive(Debug, Clone, Copy, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ChatboxOutputTarget {
    Osc,
    Unitext,
    #[default]
    Both,
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ChatboxSendMode {
    Original,
    Translation,
    Bilingual,
}

impl ChatboxSendMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Original => "original",
            Self::Translation => "translation",
            Self::Bilingual => "bilingual",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ChatboxMessageFormat {
    #[default]
    OriginalNewlineTranslation,
    TranslationNewlineOriginal,
    SlashSeparated,
    Custom,
}

impl ChatboxMessageFormat {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::OriginalNewlineTranslation => "original_newline_translation",
            Self::TranslationNewlineOriginal => "translation_newline_original",
            Self::SlashSeparated => "slash_separated",
            Self::Custom => "custom",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ChatboxOverflowPolicy {
    Block,
    SmartTruncate,
    #[default]
    Split,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct ChatboxPreferences {
    pub follow_translation_settings: bool,
    pub target_language: String,
    pub send_mode: ChatboxSendMode,
    pub output_target: ChatboxOutputTarget,
    pub overflow_policy: ChatboxOverflowPolicy,
}

impl Default for ChatboxPreferences {
    fn default() -> Self {
        Self {
            follow_translation_settings: true,
            target_language: "ja".into(),
            send_mode: ChatboxSendMode::Bilingual,
            output_target: ChatboxOutputTarget::Both,
            overflow_policy: ChatboxOverflowPolicy::Split,
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ChatboxTranslationOrigin {
    pub provider: String,
    #[serde(default)]
    pub model: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ChatboxComposeInput {
    pub original: String,
    #[serde(default)]
    pub translation: Option<String>,
    #[serde(default)]
    pub translation_origin: Option<ChatboxTranslationOrigin>,
    #[serde(default)]
    pub source_language: Option<String>,
    #[serde(default)]
    pub target_language: Option<String>,
    pub send_mode: ChatboxSendMode,
    #[serde(default)]
    pub output_target: ChatboxOutputTarget,
    pub message_format: ChatboxMessageFormat,
    #[serde(default)]
    pub custom_format: Option<String>,
    pub overflow_policy: ChatboxOverflowPolicy,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ChatboxPreview {
    pub text: String,
    pub char_count: usize,
    pub limit: Option<usize>,
    pub over_limit: bool,
    pub truncated: bool,
    pub sendable: bool,
    pub chunks: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct ChatboxValidationError {
    pub code: &'static str,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ChatboxMessage {
    pub id: i64,
    pub source: String,
    pub original: String,
    pub translation: Option<String>,
    pub source_language: Option<String>,
    pub target_language: Option<String>,
    pub send_mode: String,
    pub message_format: String,
    pub custom_format: Option<String>,
    pub rendered_text: String,
    pub char_count: usize,
    pub truncated: bool,
    pub status: String,
    pub error_code: Option<String>,
    pub error_detail: Option<String>,
    pub resent_from_id: Option<i64>,
    pub created_at: String,
    pub sent_at: Option<String>,
}

#[derive(Debug, Clone)]
pub struct NewChatboxMessage {
    pub source: String,
    pub original: String,
    pub translation: Option<String>,
    pub source_language: Option<String>,
    pub target_language: Option<String>,
    pub send_mode: String,
    pub message_format: String,
    pub custom_format: Option<String>,
    pub rendered_text: String,
    pub char_count: usize,
    pub truncated: bool,
    pub status: String,
    pub error_code: Option<String>,
    pub error_detail: Option<String>,
    pub resent_from_id: Option<i64>,
    pub created_at: String,
    pub sent_at: Option<String>,
}

pub fn preview_chatbox(
    input: &ChatboxComposeInput,
) -> Result<ChatboxPreview, ChatboxValidationError> {
    preview_chatbox_with_limit(input, true)
}

pub fn preview_chatbox_with_limit(
    input: &ChatboxComposeInput,
    enforce_osc_limit: bool,
) -> Result<ChatboxPreview, ChatboxValidationError> {
    let (original, translation) = validate_input(input)?;
    let template = if enforce_osc_limit {
        format_template(input.send_mode, input)?
    } else {
        match input.send_mode {
            ChatboxSendMode::Original => "{original}".into(),
            ChatboxSendMode::Translation => "{translation}".into(),
            ChatboxSendMode::Bilingual => "{original}\n{translation}".into(),
        }
    };
    let full_text = render(&template, &original, translation.as_deref());
    let full_length = full_text.chars().count();

    if !enforce_osc_limit {
        return Ok(ChatboxPreview {
            chunks: vec![full_text.clone()],
            text: full_text,
            char_count: full_length,
            limit: None,
            over_limit: false,
            truncated: false,
            sendable: true,
        });
    }

    if full_length <= CHATBOX_LIMIT {
        return Ok(ChatboxPreview {
            chunks: vec![full_text.clone()],
            text: full_text,
            char_count: full_length,
            limit: Some(CHATBOX_LIMIT),
            over_limit: false,
            truncated: false,
            sendable: true,
        });
    }

    if input.overflow_policy == ChatboxOverflowPolicy::Block {
        return Ok(ChatboxPreview {
            chunks: Vec::new(),
            text: full_text,
            char_count: full_length,
            limit: Some(CHATBOX_LIMIT),
            over_limit: true,
            truncated: false,
            sendable: false,
        });
    }

    if input.overflow_policy == ChatboxOverflowPolicy::Split {
        let chunks = split_chatbox(
            input.send_mode,
            &template,
            &original,
            translation.as_deref().unwrap_or_default(),
        )?;
        return Ok(ChatboxPreview {
            chunks,
            text: full_text,
            char_count: full_length,
            limit: Some(CHATBOX_LIMIT),
            over_limit: true,
            truncated: false,
            sendable: true,
        });
    }

    let text = match input.send_mode {
        ChatboxSendMode::Original => truncate(&original, CHATBOX_LIMIT),
        ChatboxSendMode::Translation => {
            truncate(translation.as_deref().unwrap_or_default(), CHATBOX_LIMIT)
        }
        ChatboxSendMode::Bilingual => truncate_bilingual(
            &template,
            &original,
            translation.as_deref().unwrap_or_default(),
        )?,
    };
    Ok(ChatboxPreview {
        chunks: vec![text.clone()],
        char_count: text.chars().count(),
        text,
        limit: Some(CHATBOX_LIMIT),
        over_limit: true,
        truncated: true,
        sendable: true,
    })
}

pub fn automatic_chatbox_preview(
    original: &str,
    translation: Option<&str>,
    preserve_original_text: bool,
    message_format: ChatboxMessageFormat,
    custom_format: Option<&str>,
    overflow_policy: ChatboxOverflowPolicy,
) -> ChatboxPreview {
    let mut input = ChatboxComposeInput {
        original: original.into(),
        translation: translation.map(str::to_owned),
        translation_origin: None,
        source_language: None,
        target_language: None,
        send_mode: match (translation.is_some(), preserve_original_text) {
            (true, true) => ChatboxSendMode::Bilingual,
            (true, false) => ChatboxSendMode::Translation,
            (false, _) => ChatboxSendMode::Original,
        },
        output_target: ChatboxOutputTarget::Both,
        message_format,
        custom_format: custom_format.map(str::to_owned),
        overflow_policy: match overflow_policy {
            ChatboxOverflowPolicy::Block => ChatboxOverflowPolicy::SmartTruncate,
            other => other,
        },
    };
    preview_chatbox(&input).unwrap_or_else(|_| {
        if input.message_format == ChatboxMessageFormat::Custom {
            input.message_format = ChatboxMessageFormat::OriginalNewlineTranslation;
            input.custom_format = None;
            if let Ok(preview) = preview_chatbox(&input) {
                return preview;
            }
        }
        ChatboxPreview {
            text: String::new(),
            char_count: 0,
            limit: Some(CHATBOX_LIMIT),
            over_limit: false,
            truncated: false,
            sendable: false,
            chunks: Vec::new(),
        }
    })
}

fn validate_input(
    input: &ChatboxComposeInput,
) -> Result<(String, Option<String>), ChatboxValidationError> {
    validate_optional_language(
        input.source_language.as_deref(),
        crate::providers::MAX_TRANSLATION_LANGUAGE_LENGTH,
    )?;
    validate_optional_language(
        input.target_language.as_deref(),
        crate::providers::MAX_TRANSLATION_LANGUAGE_LENGTH,
    )?;
    validate_text("original", &input.original)?;
    if let Some(translation) = input.translation.as_deref() {
        validate_text("translation", translation)?;
    }

    let original = compact_text(&input.original);
    let translation = input.translation.as_deref().map(compact_text);
    match input.send_mode {
        ChatboxSendMode::Original if original.is_empty() => Err(validation(
            "chatbox.missing_original",
            "Original text is required",
        )),
        ChatboxSendMode::Translation if translation.as_deref().unwrap_or_default().is_empty() => {
            Err(validation(
                "chatbox.missing_translation",
                "Translation text is required",
            ))
        }
        ChatboxSendMode::Bilingual
            if original.is_empty() || translation.as_deref().unwrap_or_default().is_empty() =>
        {
            Err(validation(
                "chatbox.missing_bilingual_text",
                "Original and translation text are required",
            ))
        }
        _ => Ok((original, translation)),
    }
}

fn validate_text(label: &str, value: &str) -> Result<(), ChatboxValidationError> {
    if value.chars().count() > MAX_TEXT_LENGTH {
        return Err(validation(
            "chatbox.text_too_long",
            format!("{label} cannot exceed {MAX_TEXT_LENGTH} characters"),
        ));
    }
    Ok(())
}

fn validate_optional_language(
    value: Option<&str>,
    limit: usize,
) -> Result<(), ChatboxValidationError> {
    if value.is_some_and(|language| {
        language.chars().count() > limit || language.chars().any(char::is_control)
    }) {
        return Err(validation(
            "chatbox.invalid_language",
            format!("Language code cannot contain control characters or exceed {limit} characters"),
        ));
    }
    Ok(())
}

fn format_template(
    send_mode: ChatboxSendMode,
    input: &ChatboxComposeInput,
) -> Result<String, ChatboxValidationError> {
    match send_mode {
        ChatboxSendMode::Original => Ok("{original}".into()),
        ChatboxSendMode::Translation => Ok("{translation}".into()),
        ChatboxSendMode::Bilingual => match input.message_format {
            ChatboxMessageFormat::OriginalNewlineTranslation => {
                Ok("{original}\n{translation}".into())
            }
            ChatboxMessageFormat::TranslationNewlineOriginal => {
                Ok("{translation}\n{original}".into())
            }
            ChatboxMessageFormat::SlashSeparated => Ok("{original} / {translation}".into()),
            ChatboxMessageFormat::Custom => {
                validate_custom_format(input.custom_format.as_deref().unwrap_or_default())
            }
        },
    }
}

pub(crate) fn validate_custom_format(value: &str) -> Result<String, ChatboxValidationError> {
    let length = value.chars().count();
    let original_count = value.matches("{original}").count();
    let translation_count = value.matches("{translation}").count();
    if length == 0
        || length > MAX_CUSTOM_FORMAT_LENGTH
        || original_count != 1
        || translation_count != 1
    {
        return Err(validation(
            "chatbox.invalid_format",
            "Custom format must contain {original} and {translation} exactly once",
        ));
    }
    let remainder = value.replace("{original}", "").replace("{translation}", "");
    if remainder.contains('{') || remainder.contains('}') || remainder.chars().any(char::is_control)
    {
        return Err(validation(
            "chatbox.invalid_format",
            "Custom format contains unsupported placeholders or control characters",
        ));
    }
    Ok(value.into())
}

fn split_chatbox(
    send_mode: ChatboxSendMode,
    template: &str,
    original: &str,
    translation: &str,
) -> Result<Vec<String>, ChatboxValidationError> {
    with_chunk_prefixes(|limit| match send_mode {
        ChatboxSendMode::Original => Ok(split_single(original, limit)),
        ChatboxSendMode::Translation => Ok(split_single(translation, limit)),
        ChatboxSendMode::Bilingual => split_bilingual(template, original, translation, limit),
    })
}

fn with_chunk_prefixes(
    mut build: impl FnMut(usize) -> Result<Vec<String>, ChatboxValidationError>,
) -> Result<Vec<String>, ChatboxValidationError> {
    let mut reserve = 6usize; // Fits "(1/9) "
    for _ in 0..3 {
        let Some(limit) = CHATBOX_LIMIT.checked_sub(reserve) else {
            return Err(validation(
                "chatbox.invalid_format",
                "Message format leaves no room for text",
            ));
        };
        let chunks = build(limit)?;
        let total = chunks.len();
        if total <= 1 {
            return Ok(chunks);
        }
        let needed = format!("({total}/{total}) ").chars().count();
        if needed <= reserve {
            return Ok(chunks
                .into_iter()
                .enumerate()
                .map(|(index, chunk)| format!("({}/{total}) {chunk}", index + 1))
                .collect());
        }
        reserve = needed;
    }
    Err(validation(
        "chatbox.invalid_format",
        "Message requires too many chunks",
    ))
}

fn split_single(text: &str, limit: usize) -> Vec<String> {
    let mut remaining = text.trim();
    let mut chunks = Vec::new();
    while !remaining.is_empty() {
        let (chunk, rest) = take_chunk(remaining, limit);
        if !chunk.is_empty() {
            chunks.push(chunk.to_owned());
        }
        remaining = rest;
    }
    chunks
}

fn split_bilingual(
    template: &str,
    original: &str,
    translation: &str,
    limit: usize,
) -> Result<Vec<String>, ChatboxValidationError> {
    let fixed = template
        .replace("{original}", "")
        .replace("{translation}", "")
        .chars()
        .count();
    if fixed + 2 > limit {
        return Err(validation(
            "chatbox.invalid_format",
            "Message format leaves no room for text",
        ));
    }
    let available = limit - fixed;
    let mut rem_orig = original.trim();
    let mut rem_trans = translation.trim();
    let mut chunks = Vec::new();

    while !rem_orig.is_empty() || !rem_trans.is_empty() {
        if rem_orig.is_empty() {
            let (chunk, rest) = take_chunk(rem_trans, limit);
            if !chunk.is_empty() {
                chunks.push(chunk.to_owned());
            }
            rem_trans = rest;
            continue;
        }
        if rem_trans.is_empty() {
            let (chunk, rest) = take_chunk(rem_orig, limit);
            if !chunk.is_empty() {
                chunks.push(chunk.to_owned());
            }
            rem_orig = rest;
            continue;
        }

        let orig_len = rem_orig.chars().count();
        let trans_len = rem_trans.chars().count();
        let mut orig_budget =
            (available * orig_len / (orig_len + trans_len)).clamp(1, available - 1);
        let mut trans_budget = available - orig_budget;
        if orig_len < orig_budget {
            trans_budget += orig_budget - orig_len;
            orig_budget = orig_len;
        } else if trans_len < trans_budget {
            orig_budget += trans_budget - trans_len;
            trans_budget = trans_len;
        }

        let (o_chunk, next_orig) = take_chunk(rem_orig, orig_budget);
        let spare = orig_budget.saturating_sub(o_chunk.chars().count());
        let (t_chunk, next_trans) = take_chunk(rem_trans, trans_budget + spare);
        chunks.push(render(template, o_chunk, Some(t_chunk)));
        rem_orig = next_orig;
        rem_trans = next_trans;
    }

    Ok(chunks)
}

fn take_chunk(text: &str, max_chars: usize) -> (&str, &str) {
    let text = text.trim();
    if max_chars == 0 || text.is_empty() {
        return ("", text);
    }
    let mut byte_at_limit = None;
    let mut sentence_break = None;
    let mut clause_break = None;
    let mut space_break = None;
    let min_natural = max_chars / 2;

    for (char_idx, (byte_idx, ch)) in text.char_indices().enumerate() {
        if char_idx == max_chars {
            byte_at_limit = Some(byte_idx);
            break;
        }
        let next_byte = byte_idx + ch.len_utf8();
        if char_idx + 1 >= min_natural {
            if matches!(ch, '。' | '！' | '？' | '.' | '!' | '?' | '…') {
                sentence_break = Some(next_byte);
            } else if matches!(ch, '，' | '、' | '；' | ',' | ';' | ':') {
                clause_break = Some(next_byte);
            } else if ch.is_whitespace() && char_idx >= min_natural {
                space_break = Some(byte_idx);
            }
        }
    }

    let Some(limit_byte) = byte_at_limit else {
        return (text, "");
    };
    let split_byte = sentence_break
        .or(clause_break)
        .or(space_break)
        .unwrap_or(limit_byte);
    let (head, tail) = text.split_at(split_byte);
    let head = head.trim_end();
    let tail = tail.trim_start();
    if head.is_empty() {
        let (head, tail) = text.split_at(limit_byte);
        (head.trim_end(), tail.trim_start())
    } else {
        (head, tail)
    }
}

fn truncate_bilingual(
    template: &str,
    original: &str,
    translation: &str,
) -> Result<String, ChatboxValidationError> {
    let fixed = template
        .replace("{original}", "")
        .replace("{translation}", "")
        .chars()
        .count();
    if fixed >= CHATBOX_LIMIT {
        return Err(validation(
            "chatbox.invalid_format",
            "Message format leaves no room for text",
        ));
    }
    let available = CHATBOX_LIMIT - fixed;
    let original_length = original.chars().count();
    let translation_length = translation.chars().count();
    let mut original_budget = available / 2;
    let mut translation_budget = available - original_budget;
    if original_length < original_budget {
        translation_budget += original_budget - original_length;
        original_budget = original_length;
    } else if translation_length < translation_budget {
        original_budget += translation_budget - translation_length;
        translation_budget = translation_length;
    }
    Ok(render(
        template,
        &truncate(original, original_budget),
        Some(&truncate(translation, translation_budget)),
    ))
}

fn render(template: &str, original: &str, translation: Option<&str>) -> String {
    let translated = translation.unwrap_or_default();
    let mut rendered = String::with_capacity(template.len() + original.len() + translated.len());
    let mut rest = template;
    while !rest.is_empty() {
        let next_orig = rest.find("{original}");
        let next_trans = rest.find("{translation}");
        match (next_orig, next_trans) {
            (Some(o), Some(t)) if o <= t => {
                rendered.push_str(&rest[..o]);
                rendered.push_str(original);
                rest = &rest[o + "{original}".len()..];
            }
            (Some(_), Some(t)) | (None, Some(t)) => {
                rendered.push_str(&rest[..t]);
                rendered.push_str(translated);
                rest = &rest[t + "{translation}".len()..];
            }
            (Some(o), None) => {
                rendered.push_str(&rest[..o]);
                rendered.push_str(original);
                rest = &rest[o + "{original}".len()..];
            }
            (None, None) => {
                rendered.push_str(rest);
                break;
            }
        }
    }
    rendered
}

pub(crate) fn compact_text(value: &str) -> String {
    value
        .chars()
        .map(|character| {
            if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn truncate(value: &str, limit: usize) -> String {
    if value.chars().count() <= limit {
        return value.into();
    }
    if limit == 0 {
        return String::new();
    }
    value
        .chars()
        .take(limit - 1)
        .chain(std::iter::once('…'))
        .collect()
}

fn validation(code: &'static str, detail: impl Into<String>) -> ChatboxValidationError {
    ChatboxValidationError {
        code,
        detail: detail.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(original: &str, translation: Option<&str>) -> ChatboxComposeInput {
        ChatboxComposeInput {
            original: original.into(),
            translation: translation.map(str::to_owned),
            translation_origin: None,
            source_language: None,
            target_language: Some("ja".into()),
            send_mode: if translation.is_some() {
                ChatboxSendMode::Bilingual
            } else {
                ChatboxSendMode::Original
            },
            output_target: ChatboxOutputTarget::Both,
            message_format: ChatboxMessageFormat::OriginalNewlineTranslation,
            custom_format: None,
            overflow_policy: ChatboxOverflowPolicy::Block,
        }
    }

    #[test]
    fn previews_and_blocks_oversized_messages() {
        let preview = preview_chatbox(&input(&"原".repeat(145), None)).unwrap();
        assert_eq!(preview.char_count, 145);
        assert!(preview.over_limit);
        assert!(!preview.sendable);
    }

    #[test]
    fn accepts_long_custom_translation_targets() {
        let mut draft = input("hello", Some("translation"));
        draft.source_language = Some("sl-Latn-SI-rozaj-biske-1994".into());
        draft.target_language = Some("sl-Latn-SI-rozaj-biske-1994".into());
        assert!(preview_chatbox(&draft).unwrap().sendable);
        draft.target_language = Some("a".repeat(36));
        assert_eq!(
            preview_chatbox(&draft).unwrap_err().code,
            "chatbox.invalid_language"
        );
        draft.target_language = Some("ja".into());
        draft.source_language = Some("en\n".into());
        assert_eq!(
            preview_chatbox(&draft).unwrap_err().code,
            "chatbox.invalid_language"
        );
        draft.source_language = Some("a".repeat(36));
        assert_eq!(
            preview_chatbox(&draft).unwrap_err().code,
            "chatbox.invalid_language"
        );
    }

    #[test]
    fn smart_truncation_preserves_both_languages() {
        let mut input = input(&"原".repeat(100), Some(&"訳".repeat(100)));
        input.overflow_policy = ChatboxOverflowPolicy::SmartTruncate;
        let preview = preview_chatbox(&input).unwrap();
        let lines = preview.text.lines().collect::<Vec<_>>();
        assert_eq!(preview.char_count, CHATBOX_LIMIT);
        assert_eq!(lines[0].chars().count(), 71);
        assert_eq!(lines[1].chars().count(), 72);
        assert!(preview.truncated);
    }

    #[test]
    fn validates_custom_placeholders() {
        let mut input = input("hello", Some("こんにちは"));
        input.message_format = ChatboxMessageFormat::Custom;
        input.custom_format = Some("{original} → {translation}".into());
        assert_eq!(preview_chatbox(&input).unwrap().text, "hello → こんにちは");

        input.custom_format = Some("{original}".into());
        assert_eq!(
            preview_chatbox(&input).unwrap_err().code,
            "chatbox.invalid_format"
        );
    }

    #[test]
    fn does_not_add_a_source_marker_to_plamo_translations() {
        let mut input = input("hello", Some("こんにちは"));
        input.translation_origin = Some(ChatboxTranslationOrigin {
            provider: "plamo_local".into(),
            model: Some("plamo-3-translate-0.8b-q4_k_m".into()),
        });

        let preview = preview_chatbox(&input).unwrap();

        assert_eq!(preview.text, "hello\nこんにちは");
        assert_eq!(preview.char_count, preview.text.chars().count());
    }

    #[test]
    fn plamo_translation_truncation_does_not_add_a_source_marker() {
        let mut input = input("original", Some(&"訳".repeat(200)));
        input.translation_origin = Some(ChatboxTranslationOrigin {
            provider: "plamo_local".into(),
            model: Some("plamo-3-translate-0.8b-q4_k_m".into()),
        });
        input.overflow_policy = ChatboxOverflowPolicy::SmartTruncate;

        let preview = preview_chatbox(&input).unwrap();

        assert_eq!(preview.char_count, CHATBOX_LIMIT);
        assert!(!preview.text.contains("[PLaMo]"));
    }

    #[test]
    fn keeps_api_translations_in_the_chatbox_output() {
        let mut input = input("hello", Some("こんにちは"));
        input.translation_origin = Some(ChatboxTranslationOrigin {
            provider: "openai".into(),
            model: Some("gpt-5-mini".into()),
        });

        assert_eq!(preview_chatbox(&input).unwrap().text, "hello\nこんにちは");
    }

    #[test]
    fn unbounded_preview_skips_osc_limit_and_custom_format() {
        let mut draft = input(&"原".repeat(160), Some(&"訳".repeat(160)));
        draft.message_format = ChatboxMessageFormat::Custom;
        draft.custom_format = Some("broken".into());

        let preview = preview_chatbox_with_limit(&draft, false).unwrap();
        assert_eq!(preview.limit, None);
        assert!(!preview.over_limit);
        assert!(!preview.truncated);
        assert!(preview.sendable);
        assert_eq!(
            preview.text,
            format!("{}\n{}", "原".repeat(160), "訳".repeat(160))
        );
    }

    #[test]
    fn splits_long_single_language_with_prefixes_and_word_boundaries() {
        let mut draft = input(
            "This is a fairly long sentence that should split cleanly across multiple VRChat chatbox messages without cutting any word right down the middle of it.",
            None,
        );
        draft.overflow_policy = ChatboxOverflowPolicy::Split;
        let preview = preview_chatbox(&draft).unwrap();
        assert!(preview.over_limit);
        assert!(!preview.truncated);
        assert!(preview.sendable);
        assert_eq!(preview.chunks.len(), 2);
        assert!(preview.chunks[0].starts_with("(1/2) "));
        assert!(preview.chunks[1].starts_with("(2/2) "));
        for chunk in &preview.chunks {
            assert!(chunk.chars().count() <= CHATBOX_LIMIT);
        }
    }

    #[test]
    fn splits_bilingual_messages_preserving_both_languages_per_chunk() {
        let mut draft = input(&"原".repeat(100), Some(&"訳".repeat(100)));
        draft.overflow_policy = ChatboxOverflowPolicy::Split;
        let preview = preview_chatbox(&draft).unwrap();
        assert!(preview.sendable);
        assert!(!preview.truncated);
        assert!(preview.chunks.len() >= 2);
        let total = preview.chunks.len();
        for (idx, chunk) in preview.chunks.iter().enumerate() {
            assert!(chunk.starts_with(&format!("({}/{total}) ", idx + 1)));
            assert!(chunk.contains('原') && chunk.contains('訳'));
            assert!(chunk.chars().count() <= CHATBOX_LIMIT);
        }
    }
}
