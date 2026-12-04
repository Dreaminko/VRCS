use std::sync::LazyLock;

use regex::Regex;
use serde_json::{Value, json};

use crate::config::AnkiConfig;
use crate::learning::LearningCardType;
use crate::models::CardRequest;

const FONT_STACK: &str = "-apple-system, BlinkMacSystemFont, 'Segoe UI', 'PingFang SC', \
    'Hiragino Sans GB', 'Noto Sans CJK SC', sans-serif";

fn escape_html(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#x27;")
}

fn escaped_lines(value: &str) -> String {
    escape_html(value)
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\n', "<br>")
}

fn section_label(label: &str) -> String {
    let label = escape_html(label);
    format!(
        r#"<div class="vrcs-section-label" style="display:flex;align-items:center;gap:0.45rem;margin-bottom:0.75rem;font-size:0.75rem;font-weight:700;line-height:1.4;opacity:0.62;"><span aria-hidden="true" style="display:inline-block;width:0.42rem;height:0.42rem;border-radius:999px;background:#3d73a8;"></span>{label}</div>"#
    )
}

fn dictionary_heading_pattern() -> &'static Regex {
    static PATTERN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^【(?P<label>.+)】$").unwrap());
    &PATTERN
}

fn numbered_gloss_pattern() -> &'static Regex {
    static PATTERN: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^\d+[.)、]\s*(?P<text>.+)$").unwrap());
    &PATTERN
}

fn bullet_list_pattern() -> &'static Regex {
    static PATTERN: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^(?:[-*]|•)\s+(?P<text>.+)$").unwrap());
    &PATTERN
}

fn block_splitter_pattern() -> &'static Regex {
    static PATTERN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\n\s*\n").unwrap());
    &PATTERN
}

fn format_bullet_item(raw_text: &str) -> String {
    let escaped = escape_html(raw_text);
    for separator in ["：", " — ", ": "] {
        if let Some((head, tail)) = escaped.split_once(separator)
            && !head.trim().is_empty()
        {
            return format!("<strong>{}</strong>{}{}", head, separator, tail);
        }
    }
    escaped
}

fn definition_html(value: &str) -> String {
    let normalized = value.replace("\r\n", "\n").replace('\r', "\n");
    let normalized = normalized.trim();
    let mut rendered = String::new();
    for raw_block in block_splitter_pattern().split(normalized) {
        let lines: Vec<&str> = raw_block
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .collect();
        if lines.is_empty() {
            continue;
        }
        let heading = dictionary_heading_pattern().captures(lines[0]);
        let has_heading = heading.is_some();
        let content_lines: &[&str] = if has_heading { &lines[1..] } else { &lines };
        let glosses: Vec<Option<regex::Captures>> = content_lines
            .iter()
            .map(|line| numbered_gloss_pattern().captures(line))
            .collect();
        let bullets: Vec<Option<regex::Captures>> = content_lines
            .iter()
            .map(|line| bullet_list_pattern().captures(line))
            .collect();
        let is_numbered_list = !glosses.is_empty() && glosses.iter().all(Option::is_some);
        let is_bullet_list =
            !is_numbered_list && !bullets.is_empty() && bullets.iter().all(Option::is_some);
        let has_mixed_bullets =
            !is_numbered_list && !is_bullet_list && bullets.iter().any(Option::is_some);
        let block_margin = if rendered.is_empty() { "0" } else { "1.15rem" };
        rendered.push_str(r#"<div class="vrcs-definition-block" style="margin-top:"#);
        rendered.push_str(block_margin);
        rendered.push_str(r#";">"#);
        if let Some(heading) = heading {
            rendered.push_str(&format!(
                r#"<div class="vrcs-dictionary-label" style="display:inline-block;padding:0.2rem 0.52rem;border-radius:999px;background:rgba(61,115,168,0.12);font-size:0.76rem;font-weight:600;line-height:1.45;opacity:0.82;">{}</div>"#,
                escape_html(&heading["label"])
            ));
        }
        if is_numbered_list {
            rendered.push_str(
                r#"<ol class="vrcs-gloss-list" style="margin:0.65rem 0 0;padding-left:1.45rem;">"#,
            );
            for gloss in glosses.iter().flatten() {
                rendered.push_str(&format!(
                    r#"<li style="margin:0.34rem 0;padding-left:0.18rem;">{}</li>"#,
                    escape_html(&gloss["text"])
                ));
            }
            rendered.push_str("</ol>");
        } else if is_bullet_list {
            rendered.push_str(
                r#"<ul class="vrcs-bullet-list" style="margin:0.65rem 0 0;padding-left:1.35rem;">"#,
            );
            for bullet in bullets.iter().flatten() {
                rendered.push_str(&format!(
                    r#"<li style="margin:0.34rem 0;padding-left:0.18rem;">{}</li>"#,
                    format_bullet_item(&bullet["text"])
                ));
            }
            rendered.push_str("</ul>");
        } else if has_mixed_bullets {
            let mut in_ul = false;
            let mut first_group = true;
            for (index, line) in content_lines.iter().enumerate() {
                if let Some(bullet) = &bullets[index] {
                    if !in_ul {
                        let ul_margin = if first_group && !has_heading {
                            "0"
                        } else if first_group {
                            "0.65rem"
                        } else {
                            "0.35rem"
                        };
                        rendered.push_str(&format!(
                            r#"<ul class="vrcs-bullet-list" style="margin:{ul_margin} 0 0;padding-left:1.35rem;">"#
                        ));
                        in_ul = true;
                        first_group = false;
                    }
                    rendered.push_str(&format!(
                        r#"<li style="margin:0.28rem 0;padding-left:0.18rem;">{}</li>"#,
                        format_bullet_item(&bullet["text"])
                    ));
                } else {
                    if in_ul {
                        rendered.push_str("</ul>");
                        in_ul = false;
                    }
                    let title_margin = if first_group && !has_heading {
                        "0"
                    } else if first_group {
                        "0.62rem"
                    } else {
                        "0.78rem"
                    };
                    first_group = false;
                    rendered.push_str(&format!(
                        r#"<div class="vrcs-note-group-title" style="margin-top:{title_margin};font-weight:700;">{}</div>"#,
                        escape_html(line)
                    ));
                }
            }
            if in_ul {
                rendered.push_str("</ul>");
            }
        } else if !content_lines.is_empty() {
            let content = content_lines
                .iter()
                .map(|line| escape_html(line))
                .collect::<Vec<_>>()
                .join("<br>");
            let content_margin = if has_heading { "0.62rem" } else { "0" };
            rendered.push_str(&format!(
                r#"<div class="vrcs-definition-text" style="margin-top:{content_margin};">{content}</div>"#
            ));
        }
        rendered.push_str("</div>");
    }
    rendered
}

pub(super) fn build_note(card: &CardRequest, config: &AnkiConfig) -> Value {
    let definition_label = card
        .labels
        .as_ref()
        .map(|labels| labels.definition.as_str())
        .unwrap_or("释义");
    let context_label = card
        .labels
        .as_ref()
        .map(|labels| labels.context.as_str())
        .unwrap_or("语境");
    let normalized_term = card.term.replace("\r\n", "\n").replace('\r', "\n");
    let mut term_blocks = block_splitter_pattern().split(normalized_term.trim());
    let primary_term = term_blocks.next().unwrap_or("");
    let front_notes = term_blocks.collect::<Vec<_>>().join("\n\n");
    let use_sentence_scale = matches!(
        card.card_type,
        Some(
            LearningCardType::Sentence
                | LearningCardType::FillBlank
                | LearningCardType::WordForWordBreakdown
        )
    ) || primary_term.chars().count() > 24;
    let term_font_size = if use_sentence_scale {
        "1.45rem"
    } else {
        "2rem"
    };
    let primary_term_html = if card.card_type == Some(LearningCardType::FillBlank) {
        escaped_lines(primary_term).replace(
            "____",
            r#"<span class="vrcs-blank" aria-label="blank" style="display:inline-block;min-width:2.6em;padding:0 0.28em;margin:0 0.1em;border-radius:0.28rem;background:rgba(61,115,168,0.16);border:1px solid rgba(61,115,168,0.28);vertical-align:baseline;">&nbsp;</span>"#,
        )
    } else {
        escaped_lines(primary_term)
    };
    let mut front = format!(
        r#"<div class="vrcs-note vrcs-note-front" style="max-width:42rem;margin:0 auto;padding:0.35rem 0;text-align:center;font-family:{FONT_STACK};color:inherit;overflow-wrap:anywhere;"><div class="vrcs-term" style="font-size:{term_font_size};font-weight:700;line-height:1.3;">{primary_term_html}</div>"#,
    );
    if let Some(reading) = &card.reading {
        front.push_str(&format!(
            r#"<div class="vrcs-reading" style="margin-top:0.48rem;font-size:0.95rem;line-height:1.5;opacity:0.62;">{}</div>"#,
            escaped_lines(reading)
        ));
    }
    if !front_notes.trim().is_empty() {
        front.push_str(&format!(
            r#"<div class="vrcs-front-notes" style="margin-top:0.95rem;padding-top:0.8rem;border-top:1px solid rgba(127,127,127,0.24);text-align:left;font-size:0.92rem;line-height:1.65;">{}</div>"#,
            definition_html(&front_notes)
        ));
    }
    front.push_str("</div>");
    let omit_outer_definition_label = matches!(
        card.card_type,
        Some(LearningCardType::WordForWordBreakdown | LearningCardType::FillBlank)
    ) && card.definition.trim_start().starts_with('【');
    let definition_heading = if omit_outer_definition_label {
        String::new()
    } else {
        section_label(definition_label)
    };
    let mut back = format!(
        r#"<div class="vrcs-note vrcs-note-back" style="max-width:42rem;margin:0 auto;text-align:left;font-family:{FONT_STACK};font-size:1rem;line-height:1.72;color:inherit;overflow-wrap:anywhere;"><section class="vrcs-definition">{definition_heading}<div class="vrcs-definition-content">{}</div></section>"#,
        definition_html(&card.definition)
    );
    let trimmed_context = card.context.trim();
    if !trimmed_context.is_empty() && trimmed_context != primary_term.trim() {
        back.push_str(&format!(
            r#"<section class="vrcs-context" style="margin-top:1.45rem;padding-top:1rem;border-top:1px solid rgba(127,127,127,0.24);">{}<div class="vrcs-context-content" style="padding:0.82rem 0.95rem;border-radius:0.65rem;background:rgba(61,115,168,0.08);font-size:0.95rem;line-height:1.7;">{}</div></section>"#,
            section_label(context_label),
            escaped_lines(&card.context)
        ));
    }
    let metadata = [
        card.dictionary.clone(),
        card.language
            .as_ref()
            .map(|language| language.to_uppercase()),
    ]
    .into_iter()
    .flatten()
    .map(|value| escaped_lines(&value))
    .collect::<Vec<_>>()
    .join(" · ");
    if !metadata.is_empty() {
        back.push_str(&format!(
            r#"<footer class="vrcs-source" style="margin-top:1.15rem;font-size:0.76rem;line-height:1.5;opacity:0.56;">{metadata}</footer>"#
        ));
    }
    back.push_str("</div>");
    let mut tags = vec!["vrcs"];
    match card.card_type {
        Some(LearningCardType::WordForWordBreakdown) => tags.push("vrcs::word_for_word_breakdown"),
        Some(LearningCardType::FillBlank) => tags.push("vrcs::fill_blank"),
        _ => {}
    }
    json!({
        "deckName": config.deck,
        "modelName": config.model,
        "fields": {
            config.front_field.clone(): front,
            config.back_field.clone(): back,
        },
        "options": { "allowDuplicate": false },
        "tags": tags,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_like_python_html_escape() {
        assert_eq!(
            escape_html("<a href=\"x\">'&'</a>"),
            "&lt;a href=&quot;x&quot;&gt;&#x27;&amp;&#x27;&lt;/a&gt;"
        );
    }

    #[test]
    fn definition_html_renders_numbered_glosses() {
        let html = definition_html("【TestDict】\n1. first\n2. second");
        assert!(html.contains("vrcs-dictionary-label"));
        assert!(html.contains("TestDict"));
        assert!(html.contains("<ol"));
        assert!(html.contains("first"));
        assert!(html.contains("second"));
    }

    #[test]
    fn definition_html_renders_plain_blocks() {
        let html = definition_html("alpha\nbeta\n\ngamma");
        assert_eq!(html.matches("vrcs-definition-block").count(), 2);
        assert!(html.contains("alpha<br>beta"));
        assert!(html.contains("gamma"));
    }

    #[test]
    fn note_contains_term_reading_context_and_metadata() {
        let card = CardRequest {
            card_type: None,
            term: "食べる".into(),
            definition: "1. 吃".into(),
            context: "ご飯を食べる".into(),
            reading: Some("たべる".into()),
            dictionary: Some("TestDict".into()),
            language: Some("ja".into()),
            labels: Some(crate::models::CardLabels {
                definition: "Definition & <Meaning>".into(),
                context: "Context".into(),
            }),
        };
        let config = AnkiConfig::default();
        let note = build_note(&card, &config);
        let fields = &note["fields"];
        let front = fields["Front"].as_str().unwrap();
        let back = fields["Back"].as_str().unwrap();
        assert!(front.contains("食べる"));
        assert!(front.contains("たべる"));
        assert!(back.contains("ご飯を食べる"));
        assert!(back.contains("TestDict · JA"));
        assert!(back.contains("Definition &amp; &lt;Meaning&gt;"));
        assert!(!back.contains("<Meaning>"));
        assert!(back.contains("Context"));
        assert_eq!(note["tags"], json!(["vrcs"]));
    }

    #[test]
    fn word_for_word_breakdown_and_front_notes_render_cleanly() {
        let card = CardRequest {
            card_type: Some(LearningCardType::WordForWordBreakdown),
            term: "猫が食べてます\n\n【语法说明】\n- 〜てます：礼貌进行时".into(),
            definition:
                "【原句与译文】\n猫が食べてます\n猫在吃。\n\n【逐词拆解】\n- 猫が <tag>：猫".into(),
            context: String::new(),
            reading: None,
            dictionary: None,
            language: Some("ja".into()),
            labels: None,
        };
        let config = AnkiConfig::default();
        let note = build_note(&card, &config);
        let front = note["fields"]["Front"].as_str().unwrap();
        let back = note["fields"]["Back"].as_str().unwrap();
        assert!(front.contains("vrcs-front-notes"));
        assert!(front.contains("<strong>〜てます</strong>：礼貌进行时"));
        assert!(back.contains("vrcs-bullet-list"));
        assert!(back.contains("<strong>猫が &lt;tag&gt;</strong>：猫"));
        assert!(!back.contains("vrcs-section-label"));
        assert_eq!(
            note["tags"],
            json!(["vrcs", "vrcs::word_for_word_breakdown"])
        );
    }

    #[test]
    fn fill_blank_renders_blanks_choices_and_grouped_grammar_notes() {
        let card = CardRequest {
            card_type: Some(LearningCardType::FillBlank),
            term: "고양이는 ____ 안에 ____ 후 우주로 ____.\n\n1. 개, 소방 호스, 핀란드\n2. 우주선, 넣어진, 갔다".into(),
            definition: "【Sentence & Translation】\n고양이는 우주선 안에 넣어진 후 우주로 갔다.\nThe cat went to outer space after being put in a spaceship.\n\n【Correct Answer】\n#2. 우주선, 넣어진, 갔다.\n\n【Grammar & Suffix Notes】\n우주선:\n- 우주: Outer space.\n- 선: Ship / vessel.\n넣어진 (from 넣어지다):\n- 넣-: Verb stem, \"to put.\"\n- -어지다: Passive construction.".into(),
            context: String::new(),
            reading: None,
            dictionary: None,
            language: Some("ko".into()),
            labels: None,
        };
        let config = AnkiConfig::default();
        let note = build_note(&card, &config);
        let front = note["fields"]["Front"].as_str().unwrap();
        let back = note["fields"]["Back"].as_str().unwrap();
        assert_eq!(front.matches("vrcs-blank").count(), 3);
        assert!(!front.contains("____"));
        assert!(front.contains("vrcs-gloss-list"));
        assert!(front.contains("우주선, 넣어진, 갔다"));
        assert!(!back.contains("vrcs-section-label"));
        assert_eq!(back.matches("vrcs-note-group-title").count(), 2);
        assert!(back.contains("<strong>우주</strong>: Outer space."));
        assert_eq!(note["tags"], json!(["vrcs", "vrcs::fill_blank"]));
    }
}
