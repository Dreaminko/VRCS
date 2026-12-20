use super::reducer::PendingMessage;

#[cfg(test)]
pub(super) use crate::chatbox::CHATBOX_LIMIT;

#[cfg(test)]
pub(super) fn format_chatbox(
    original: &str,
    translation: Option<&str>,
    preserve_original_text: bool,
) -> String {
    format_chatbox_preview(
        original,
        translation,
        preserve_original_text,
        crate::chatbox::ChatboxMessageFormat::OriginalNewlineTranslation,
        None,
        crate::chatbox::ChatboxOverflowPolicy::SmartTruncate,
    )
    .text
}

pub(super) fn format_chatbox_preview(
    original: &str,
    translation: Option<&str>,
    preserve_original_text: bool,
    message_format: crate::chatbox::ChatboxMessageFormat,
    custom_format: Option<&str>,
    overflow_policy: crate::chatbox::ChatboxOverflowPolicy,
) -> crate::chatbox::ChatboxPreview {
    let compact_original = crate::chatbox::compact_text(original);
    let compact_translation = translation.map(crate::chatbox::compact_text);
    let translation = compact_translation
        .as_deref()
        .filter(|value| !value.is_empty() && *value != compact_original.as_str());
    crate::chatbox::automatic_chatbox_preview(
        original,
        translation,
        preserve_original_text,
        message_format,
        custom_format,
        overflow_policy,
    )
}

pub(super) fn selected_original<'a>(message: &'a PendingMessage, strategy: &str) -> &'a str {
    if strategy == "all_languages" {
        if let Some(original) = message
            .completed_targets
            .iter()
            .find_map(|target| message.translation_originals.get(target))
        {
            return original;
        }
    } else if let Some(original) = selected_target_language(message, strategy)
        .as_ref()
        .and_then(|target| message.translation_originals.get(target))
    {
        return original;
    }
    &message.original
}

pub(super) fn selected_translation(message: &PendingMessage) -> Option<&String> {
    selected_translation_target(message).and_then(|target| message.translations.get(target))
}

fn selected_translation_target(message: &PendingMessage) -> Option<&str> {
    message
        .desired_target
        .as_deref()
        .filter(|target| message.translations.contains_key(*target))
        .or_else(|| {
            message
                .preferred_target
                .as_deref()
                .filter(|target| message.translations.contains_key(*target))
        })
        .or_else(|| {
            message
                .completed_targets
                .iter()
                .map(String::as_str)
                .find(|target| message.translations.contains_key(*target))
        })
}

pub(super) fn selected_translation_text(
    message: &PendingMessage,
    strategy: &str,
) -> Option<String> {
    if strategy != "all_languages" {
        let target = selected_translation_target(message)?;
        return message.translations.get(target).cloned();
    }
    let original = crate::chatbox::compact_text(&message.original);
    let mut translations = Vec::new();
    for target in &message.expected_targets {
        let Some(value) = message.translations.get(target) else {
            continue;
        };
        let value = crate::chatbox::compact_text(value);
        if value.is_empty() || value == original || translations.contains(&value) {
            continue;
        }
        translations.push(value);
    }
    (!translations.is_empty()).then(|| translations.join(" / "))
}

pub(super) fn selected_target_language(message: &PendingMessage, strategy: &str) -> Option<String> {
    if strategy != "all_languages" {
        return message
            .desired_target
            .clone()
            .or_else(|| message.preferred_target.clone());
    }
    let targets = message
        .expected_targets
        .iter()
        .filter(|target| message.translations.contains_key(*target))
        .cloned()
        .collect::<Vec<_>>();
    (!targets.is_empty()).then(|| targets.join(","))
}

pub(super) fn all_targets_resolved(message: &PendingMessage) -> bool {
    !message.expected_targets.is_empty()
        && message.expected_targets.iter().all(|target| {
            message.translations.contains_key(target) || message.failed_targets.contains(target)
        })
}

pub(super) fn select_translation_target(
    strategy: &str,
    target_languages: &[String],
    round_robin_index: &mut usize,
) -> Option<String> {
    if strategy == "all_languages" {
        return None;
    }
    if strategy != "round_robin" || target_languages.is_empty() {
        return target_languages.first().cloned();
    }
    let selected = target_languages[*round_robin_index % target_languages.len()].clone();
    *round_robin_index = round_robin_index.wrapping_add(1);
    Some(selected)
}
