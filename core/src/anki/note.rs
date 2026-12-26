use std::sync::LazyLock;

use regex::Regex;
use serde_json::{Value, json};

use crate::config::AnkiConfig;
use crate::learning::LearningCardType;
use crate::models::CardRequest;

const FONT_STACK: &str = "-apple-system, BlinkMacSystemFont, 'Segoe UI', 'Hiragino Sans', \
    'Yu Gothic UI', 'Apple SD Gothic Neo', 'Malgun Gothic', 'PingFang SC', 'Noto Sans CJK SC', sans-serif";

const VRCS_CARD_STYLE: &str = r#"
.vrcs-note {
  --vrcs-accent: #3d73a8;
  --vrcs-accent-soft: rgba(61, 115, 168, 0.12);
  --vrcs-accent-border: rgba(61, 115, 168, 0.28);
  --vrcs-surface: rgba(127, 127, 127, 0.06);
  --vrcs-surface-hover: rgba(61, 115, 168, 0.09);
  --vrcs-border: rgba(127, 127, 127, 0.18);
  --vrcs-divider: rgba(127, 127, 127, 0.16);
  --vrcs-muted: rgba(0, 0, 0, 0.62);
  --vrcs-ok: #1f8b4c;
  --vrcs-ok-soft: rgba(31, 139, 76, 0.13);
  --vrcs-ok-border: rgba(31, 139, 76, 0.48);
  --vrcs-bad: #c93b3b;
  --vrcs-bad-soft: rgba(201, 59, 59, 0.13);
  --vrcs-bad-border: rgba(201, 59, 59, 0.48);
  max-width: 42rem;
  margin: 0 auto;
  color: inherit;
  overflow-wrap: anywhere;
  box-sizing: border-box;
}
.nightMode .vrcs-note,
.night_mode .vrcs-note {
  --vrcs-accent: #74b0e8;
  --vrcs-accent-soft: rgba(116, 176, 232, 0.16);
  --vrcs-accent-border: rgba(116, 176, 232, 0.36);
  --vrcs-surface: rgba(255, 255, 255, 0.05);
  --vrcs-surface-hover: rgba(116, 176, 232, 0.14);
  --vrcs-border: rgba(255, 255, 255, 0.12);
  --vrcs-divider: rgba(255, 255, 255, 0.12);
  --vrcs-muted: rgba(255, 255, 255, 0.64);
  --vrcs-ok: #5cd38b;
  --vrcs-ok-soft: rgba(92, 211, 139, 0.16);
  --vrcs-ok-border: rgba(92, 211, 139, 0.52);
  --vrcs-bad: #ff7b7b;
  --vrcs-bad-soft: rgba(255, 123, 123, 0.16);
  --vrcs-bad-border: rgba(255, 123, 123, 0.52);
}
.vrcs-note-front {
  padding: 0.4rem 0;
  text-align: center;
}
.vrcs-note-back {
  padding: 0.25rem 0;
  text-align: left;
  font-size: 1rem;
  line-height: 1.7;
}
.vrcs-term {
  font-weight: 700;
  line-height: 1.38;
  letter-spacing: -0.01em;
}
.vrcs-term.is-word { font-size: 2rem; }
.vrcs-term.is-sentence { font-size: 1.45rem; line-height: 1.5; }
.vrcs-reading {
  margin-top: 0.45rem;
  font-size: 0.96rem;
  line-height: 1.5;
  color: var(--vrcs-muted);
}
.vrcs-blank {
  display: inline-block;
  min-width: 2.6em;
  padding: 0 0.36em;
  margin: 0 0.1em;
  border-radius: 0.34rem;
  background: var(--vrcs-accent-soft);
  border: 1px solid var(--vrcs-accent-border);
  vertical-align: baseline;
  transition: background-color 140ms ease, border-color 140ms ease, color 140ms ease;
}
.vrcs-blank.is-blank-correct {
  background: var(--vrcs-ok-soft);
  border-color: var(--vrcs-ok-border);
  color: var(--vrcs-ok);
}
.vrcs-blank.is-blank-wrong {
  background: var(--vrcs-bad-soft);
  border-color: var(--vrcs-bad-border);
  color: var(--vrcs-bad);
}
.vrcs-front-notes {
  margin-top: 1rem;
  padding-top: 0.9rem;
  border-top: 1px solid var(--vrcs-divider);
  text-align: left;
  font-size: 0.94rem;
  line-height: 1.6;
}
.vrcs-choice-list {
  display: flex;
  flex-direction: column;
  gap: 0.48rem;
}
.vrcs-choice {
  display: flex;
  align-items: center;
  gap: 0.7rem;
  width: 100%;
  padding: 0.6rem 0.8rem;
  border-radius: 0.62rem;
  border: 1px solid var(--vrcs-border);
  background: var(--vrcs-surface);
  color: inherit;
  font: inherit;
  text-align: left;
  cursor: pointer;
  box-sizing: border-box;
  transition: background-color 120ms ease, border-color 120ms ease, transform 80ms ease;
}
.vrcs-choice:hover {
  border-color: var(--vrcs-accent-border);
  background: var(--vrcs-surface-hover);
}
.vrcs-choice:active { transform: scale(0.99); }
.vrcs-choice-index {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  flex: 0 0 auto;
  width: 1.55rem;
  height: 1.55rem;
  border-radius: 999px;
  background: var(--vrcs-accent-soft);
  color: var(--vrcs-accent);
  font-size: 0.8rem;
  font-weight: 700;
}
.vrcs-choice-text {
  flex: 1 1 auto;
  min-width: 0;
  line-height: 1.45;
}
.vrcs-choice-badge {
  flex: 0 0 auto;
  font-size: 0.9rem;
  font-weight: 700;
}
.vrcs-choice.is-picked-correct,
.vrcs-choice.is-reveal-correct {
  border-color: var(--vrcs-ok-border);
  background: var(--vrcs-ok-soft);
}
.vrcs-choice.is-picked-correct .vrcs-choice-index,
.vrcs-choice.is-reveal-correct .vrcs-choice-index {
  background: var(--vrcs-ok);
  color: #fff;
}
.vrcs-choice.is-picked-correct .vrcs-choice-badge::after,
.vrcs-choice.is-reveal-correct .vrcs-choice-badge::after {
  content: '\2713';
  color: var(--vrcs-ok);
}
.vrcs-choice.is-picked-wrong {
  border-color: var(--vrcs-bad-border);
  background: var(--vrcs-bad-soft);
}
.vrcs-choice.is-picked-wrong .vrcs-choice-index {
  background: var(--vrcs-bad);
  color: #fff;
}
.vrcs-choice.is-picked-wrong .vrcs-choice-badge::after {
  content: '\2715';
  color: var(--vrcs-bad);
}
.vrcs-choice.is-picked-neutral {
  border-color: var(--vrcs-accent-border);
  background: var(--vrcs-accent-soft);
}
.vrcs-section-label {
  display: flex;
  align-items: center;
  gap: 0.45rem;
  margin-bottom: 0.65rem;
  font-size: 0.76rem;
  font-weight: 700;
  line-height: 1.4;
  color: var(--vrcs-muted);
}
.vrcs-section-dot {
  display: inline-block;
  width: 0.42rem;
  height: 0.42rem;
  border-radius: 999px;
  background: var(--vrcs-accent);
}
.vrcs-definition-block { margin-top: 0.95rem; }
.vrcs-definition-block:first-child { margin-top: 0; }
.vrcs-definition-block.has-heading,
.vrcs-definition-plain {
  padding: 0.8rem 0.95rem;
  border-radius: 0.72rem;
  border: 1px solid var(--vrcs-border);
  background: var(--vrcs-surface);
}
.vrcs-definition-block.vrcs-answer-block {
  border-color: var(--vrcs-ok-border);
  background: var(--vrcs-ok-soft);
}
.vrcs-dictionary-label {
  display: inline-block;
  padding: 0.16rem 0.56rem;
  border-radius: 999px;
  background: var(--vrcs-accent-soft);
  color: var(--vrcs-accent);
  font-size: 0.75rem;
  font-weight: 700;
  line-height: 1.45;
}
.vrcs-answer-block .vrcs-dictionary-label {
  background: var(--vrcs-ok-soft);
  color: var(--vrcs-ok);
}
.vrcs-definition-text { margin-top: 0.58rem; line-height: 1.68; }
.vrcs-definition-block:not(.has-heading) .vrcs-definition-text { margin-top: 0; }
.vrcs-answer-block .vrcs-definition-text { font-weight: 600; }
.vrcs-gloss-list {
  margin: 0.58rem 0 0;
  padding-left: 1.4rem;
}
.vrcs-definition-block:not(.has-heading) .vrcs-gloss-list { margin-top: 0; }
.vrcs-gloss-list li { margin: 0.3rem 0; padding-left: 0.18rem; }
.vrcs-bullet-list {
  margin: 0.55rem 0 0;
  padding-left: 0;
  list-style: none;
}
.vrcs-definition-block:not(.has-heading) .vrcs-bullet-list.is-first { margin-top: 0; }
.vrcs-bullet-list li {
  position: relative;
  padding: 0.28rem 0 0.28rem 0.95rem;
  border-top: 1px solid var(--vrcs-divider);
}
.vrcs-bullet-list li:first-child { border-top: 0; padding-top: 0.08rem; }
.vrcs-bullet-list li::before {
  content: '';
  position: absolute;
  left: 0.15rem;
  top: 0.76rem;
  width: 0.34rem;
  height: 0.34rem;
  border-radius: 999px;
  background: var(--vrcs-accent);
  opacity: 0.72;
}
.vrcs-bullet-list li:first-child::before { top: 0.58rem; }
.vrcs-note-group-title {
  margin-top: 0.8rem;
  padding-left: 0.55rem;
  border-left: 2px solid var(--vrcs-accent);
  font-weight: 700;
  line-height: 1.45;
}
.vrcs-note-group-title.is-first { margin-top: 0.58rem; }
.vrcs-definition-block:not(.has-heading) .vrcs-note-group-title.is-first { margin-top: 0; }
.vrcs-context {
  margin-top: 1.15rem;
  padding-top: 1rem;
  border-top: 1px solid var(--vrcs-divider);
}
.vrcs-context-content {
  padding: 0.8rem 0.95rem;
  border-radius: 0.65rem;
  border-left: 3px solid var(--vrcs-accent);
  background: var(--vrcs-accent-soft);
  font-size: 0.95rem;
  line-height: 1.7;
}
.vrcs-source {
  margin-top: 1.05rem;
  font-size: 0.75rem;
  line-height: 1.5;
  color: var(--vrcs-muted);
}
"#;

const VRCS_CHOICE_ONCLICK: &str = "(function(b){var r=b.closest('.vrcs-note-front');if(!r)return;var st=b.getAttribute('data-correct'),ws=[];try{ws=JSON.parse(b.getAttribute('data-words')||'[]')}catch(e){}var cs=r.querySelectorAll('.vrcs-choice');for(var i=0;i!==cs.length;i++){cs[i].classList.remove('is-picked-correct','is-picked-wrong','is-reveal-correct','is-picked-neutral');if(st==='0'){if(cs[i].getAttribute('data-correct')==='1'){cs[i].classList.add('is-reveal-correct')}}}b.classList.add(st==='1'?'is-picked-correct':st==='0'?'is-picked-wrong':'is-picked-neutral');var bs=r.querySelectorAll('.vrcs-blank');for(var j=0;j!==bs.length;j++){bs[j].textContent=ws[j]!=null?ws[j]:(ws[0]||'\\u00a0');bs[j].classList.remove('is-blank-correct','is-blank-wrong');if(st==='1'){bs[j].classList.add('is-blank-correct')}else if(st==='0'){bs[j].classList.add('is-blank-wrong')}}})(this)";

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

fn lang_attr(language: Option<&str>) -> String {
    let Some(lang) = language.map(str::trim).filter(|lang| !lang.is_empty()) else {
        return String::new();
    };
    format!(r#" lang="{}""#, escape_html(lang))
}

fn section_label(label: &str) -> String {
    let label = escape_html(label);
    format!(
        r#"<div class="vrcs-section-label"><span class="vrcs-section-dot" aria-hidden="true"></span>{label}</div>"#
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

fn answer_line_pattern() -> &'static Regex {
    static PATTERN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^#(?P<num>\d+)\.").unwrap());
    &PATTERN
}

fn parse_answer_choice_index(definition: &str) -> Option<usize> {
    definition.lines().find_map(|line| {
        let caps = answer_line_pattern().captures(line.trim())?;
        let num: usize = caps["num"].parse().ok()?;
        num.checked_sub(1)
    })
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
    definition_html_for(value, false)
}

fn definition_html_for(value: &str, highlight_answer_block: bool) -> String {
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
        let is_answer_block = highlight_answer_block
            && has_heading
            && content_lines.len() == 1
            && answer_line_pattern().is_match(content_lines[0]);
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
        let mut block_classes = String::from("vrcs-definition-block");
        if has_heading {
            block_classes.push_str(" has-heading");
        }
        if is_answer_block {
            block_classes.push_str(" vrcs-answer-block");
        }
        rendered.push_str(&format!(r#"<div class="{block_classes}">"#));
        if let Some(heading) = heading {
            rendered.push_str(&format!(
                r#"<div class="vrcs-dictionary-label">{}</div>"#,
                escape_html(&heading["label"])
            ));
        }
        if is_numbered_list {
            rendered.push_str(r#"<ol class="vrcs-gloss-list">"#);
            for gloss in glosses.iter().flatten() {
                rendered.push_str(&format!(r#"<li>{}</li>"#, escape_html(&gloss["text"])));
            }
            rendered.push_str("</ol>");
        } else if is_bullet_list {
            rendered.push_str(r#"<ul class="vrcs-bullet-list is-first">"#);
            for bullet in bullets.iter().flatten() {
                rendered.push_str(&format!(
                    r#"<li>{}</li>"#,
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
                        let ul_class = if first_group {
                            "vrcs-bullet-list is-first"
                        } else {
                            "vrcs-bullet-list"
                        };
                        rendered.push_str(&format!(r#"<ul class="{ul_class}">"#));
                        in_ul = true;
                        first_group = false;
                    }
                    rendered.push_str(&format!(
                        r#"<li>{}</li>"#,
                        format_bullet_item(&bullet["text"])
                    ));
                } else {
                    if in_ul {
                        rendered.push_str("</ul>");
                        in_ul = false;
                    }
                    let title_class = if first_group {
                        "vrcs-note-group-title is-first"
                    } else {
                        "vrcs-note-group-title"
                    };
                    first_group = false;
                    rendered.push_str(&format!(
                        r#"<div class="{title_class}">{}</div>"#,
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
            rendered.push_str(&format!(
                r#"<div class="vrcs-definition-text">{content}</div>"#
            ));
        }
        rendered.push_str("</div>");
    }
    rendered
}

fn split_choice_words(raw_choice: &str, blank_count: usize) -> Vec<String> {
    let trimmed = raw_choice.trim();
    if blank_count <= 1 {
        return vec![trimmed.to_owned()];
    }
    let parts: Vec<String> = if trimmed.contains(", ") {
        trimmed
            .split(", ")
            .map(|part| part.trim().to_owned())
            .collect()
    } else if trimmed.contains('、') {
        trimmed
            .split('、')
            .map(|part| part.trim().to_owned())
            .collect()
    } else {
        vec![trimmed.to_owned()]
    };
    if parts.is_empty() {
        vec![trimmed.to_owned()]
    } else {
        parts
    }
}

fn render_front_notes_html(front_notes: &str, card: &CardRequest, blank_count: usize) -> String {
    if card.card_type != Some(LearningCardType::FillBlank) {
        return definition_html(front_notes);
    }
    let normalized = front_notes.replace("\r\n", "\n").replace('\r', "\n");
    let mut rendered = String::new();
    for raw_block in block_splitter_pattern().split(normalized.trim()) {
        let lines: Vec<&str> = raw_block
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .collect();
        if lines.is_empty() {
            continue;
        }
        let has_heading = dictionary_heading_pattern().is_match(lines[0]);
        let glosses: Vec<Option<regex::Captures>> = lines
            .iter()
            .map(|line| numbered_gloss_pattern().captures(line))
            .collect();
        if !has_heading && !glosses.is_empty() && glosses.iter().all(Option::is_some) {
            let structured = card.fill_blank.as_ref().filter(|fb| {
                fb.choices.len() == glosses.len() && fb.correct_choice_index < fb.choices.len()
            });
            let correct_index = structured
                .map(|fb| fb.correct_choice_index)
                .or_else(|| parse_answer_choice_index(&card.definition));
            rendered
                .push_str(r#"<div class="vrcs-definition-block"><div class="vrcs-choice-list">"#);
            for (idx, gloss) in glosses.iter().flatten().enumerate() {
                let raw_choice = gloss["text"].trim();
                let words = match structured.and_then(|fb| fb.choices.get(idx)) {
                    Some(fb_words) if fb_words.join(", ") == raw_choice => fb_words.clone(),
                    _ => split_choice_words(raw_choice, blank_count),
                };
                let words_json =
                    escape_html(&serde_json::to_string(&words).unwrap_or_else(|_| "[]".to_owned()));
                let correct_flag = match correct_index {
                    Some(answer_idx) if idx == answer_idx => "1",
                    Some(_) => "0",
                    None => "",
                };
                rendered.push_str(&format!(
                    r#"<button type="button" class="vrcs-choice" data-correct="{correct_flag}" data-words="{words_json}" onclick="{VRCS_CHOICE_ONCLICK}"><span class="vrcs-choice-index">{}</span><span class="vrcs-choice-text">{}</span><span class="vrcs-choice-badge" aria-hidden="true"></span></button>"#,
                    idx + 1,
                    escape_html(raw_choice),
                ));
            }
            rendered.push_str("</div></div>");
        } else {
            rendered.push_str(&definition_html(raw_block));
        }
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
    let term_scale_class = if use_sentence_scale {
        "vrcs-term is-sentence"
    } else {
        "vrcs-term is-word"
    };
    let lang = lang_attr(card.language.as_deref());
    let blank_count = if card.card_type == Some(LearningCardType::FillBlank) {
        primary_term.matches("____").count()
    } else {
        0
    };
    let primary_term_html = if card.card_type == Some(LearningCardType::FillBlank) {
        escaped_lines(primary_term).replace(
            "____",
            r#"<span class="vrcs-blank" aria-label="blank">&nbsp;</span>"#,
        )
    } else {
        escaped_lines(primary_term)
    };
    let mut front = format!(
        r#"<div class="vrcs-note vrcs-note-front" style="font-family:{FONT_STACK};"><style class="vrcs-style">{VRCS_CARD_STYLE}</style><div class="{term_scale_class}"{lang}>{primary_term_html}</div>"#,
    );
    if let Some(reading) = &card.reading {
        front.push_str(&format!(
            r#"<div class="vrcs-reading"{lang}>{}</div>"#,
            escaped_lines(reading)
        ));
    }
    if !front_notes.trim().is_empty() {
        front.push_str(&format!(
            r#"<div class="vrcs-front-notes">{}</div>"#,
            render_front_notes_html(&front_notes, card, blank_count)
        ));
    }
    front.push_str("</div>");
    let trimmed_def = card.definition.trim_start();
    let is_fill_blank = card.card_type == Some(LearningCardType::FillBlank);
    let omit_outer_definition_label = matches!(
        card.card_type,
        Some(LearningCardType::WordForWordBreakdown | LearningCardType::FillBlank)
    ) && trimmed_def.starts_with('【');
    let definition_heading = if omit_outer_definition_label {
        String::new()
    } else {
        section_label(definition_label)
    };
    let definition_wrapper_class = if trimmed_def.starts_with('【') {
        "vrcs-definition-content"
    } else {
        "vrcs-definition-content vrcs-definition-plain"
    };
    let mut back = format!(
        r#"<div class="vrcs-note vrcs-note-back" style="font-family:{FONT_STACK};"><style class="vrcs-style">{VRCS_CARD_STYLE}</style><section class="vrcs-definition">{definition_heading}<div class="{definition_wrapper_class}">{}</div></section>"#,
        definition_html_for(&card.definition, is_fill_blank)
    );
    let trimmed_context = card.context.trim();
    if !trimmed_context.is_empty() && trimmed_context != primary_term.trim() {
        back.push_str(&format!(
            r#"<section class="vrcs-context">{}<div class="vrcs-context-content"{lang}>{}</div></section>"#,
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
            r#"<footer class="vrcs-source">{metadata}</footer>"#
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

    fn sample_anki_config() -> AnkiConfig {
        AnkiConfig {
            deck: "VRCS".into(),
            model: "Basic".into(),
            front_field: "Front".into(),
            back_field: "Back".into(),
            ..AnkiConfig::default()
        }
    }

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
            fill_blank: None,
        };
        let config = sample_anki_config();
        let note = build_note(&card, &config);
        let fields = &note["fields"];
        let front = fields["Front"].as_str().unwrap();
        let back = fields["Back"].as_str().unwrap();
        assert!(front.contains("食べる"));
        assert!(front.contains("たべる"));
        assert!(front.contains(r#"lang="ja""#));
        assert!(front.contains(".nightMode .vrcs-note"));
        assert!(back.contains("ご飯を食べる"));
        assert!(back.contains(r#"lang="ja""#));
        assert!(back.contains("vrcs-definition-plain"));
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
            fill_blank: None,
        };
        let config = sample_anki_config();
        let note = build_note(&card, &config);
        let front = note["fields"]["Front"].as_str().unwrap();
        let back = note["fields"]["Back"].as_str().unwrap();
        assert!(front.contains(r#"class="vrcs-front-notes""#));
        assert!(front.contains("<strong>〜てます</strong>：礼貌进行时"));
        assert!(back.contains(r#"class="vrcs-bullet-list"#));
        assert!(back.contains("<strong>猫が &lt;tag&gt;</strong>：猫"));
        assert!(!back.contains(r#"class="vrcs-section-label""#));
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
            fill_blank: None,
        };
        let config = sample_anki_config();
        let note = build_note(&card, &config);
        let front = note["fields"]["Front"].as_str().unwrap();
        let back = note["fields"]["Back"].as_str().unwrap();
        assert_eq!(front.matches(r#"class="vrcs-blank""#).count(), 3);
        assert!(!front.contains("____"));
        assert_eq!(front.matches(r#"class="vrcs-choice""#).count(), 2);
        assert!(front.contains(r#"data-correct="0""#));
        assert!(front.contains(r#"data-correct="1""#));
        assert!(front.contains("data-words="));
        assert!(front.contains("onclick="));
        assert!(front.contains(r#"data-correct="1" data-words="[&quot;우주선&quot;,&quot;넣어진&quot;,&quot;갔다&quot;]""#));
        assert!(front.contains("우주선, 넣어진, 갔다"));
        assert!(!back.contains(r#"class="vrcs-section-label""#));
        assert!(back.contains("vrcs-answer-block"));
        assert_eq!(back.matches(r#"class="vrcs-note-group-title"#).count(), 2);
        assert!(back.contains("<strong>우주</strong>: Outer space."));
        assert_eq!(note["tags"], json!(["vrcs", "vrcs::fill_blank"]));
    }

    #[test]
    fn fill_blank_uses_structured_choices_and_escapes_words_safely() {
        use crate::learning::{FillBlankCardData, FillBlankSpan};

        let card = CardRequest {
            card_type: Some(LearningCardType::FillBlank),
            term: "Say ____ to ____.\n\n【Full Translation】\n说出特定短语。\n\n1. hi, <you>\n2. \"hello, world\", me".into(),
            definition: "【Sentence & Translation】\nSay \"hello, world\" to me.\n说出特定短语。\n\n【Correct Answer】\n#2. \"hello, world\", me.".into(),
            context: String::new(),
            reading: None,
            dictionary: None,
            language: Some("en".into()),
            labels: None,
            fill_blank: Some(FillBlankCardData {
                learning_sentence: "Say \"hello, world\" to me.".into(),
                native_sentence: "说出特定短语。".into(),
                blanks: vec![
                    FillBlankSpan {
                        start: 4,
                        end: 18,
                        text: "\"hello, world\"".into(),
                    },
                    FillBlankSpan {
                        start: 22,
                        end: 24,
                        text: "me".into(),
                    },
                ],
                include_native_on_front: true,
                choices: vec![
                    vec!["hi".into(), "<you>".into()],
                    vec!["\"hello, world\"".into(), "me".into()],
                ],
                correct_choice_index: 1,
                vocabulary_breakdown: Vec::new(),
                grammar_notes: Vec::new(),
            }),
        };
        let config = sample_anki_config();
        let note = build_note(&card, &config);
        let front = note["fields"]["Front"].as_str().unwrap();
        assert_eq!(front.matches(r#"class="vrcs-blank""#).count(), 2);
        assert!(front.contains(r#"lang="en""#));
        assert!(front.contains("说出特定短语。"));
        assert!(
            front.contains(
                r#"data-correct="0" data-words="[&quot;hi&quot;,&quot;&lt;you&gt;&quot;]""#
            )
        );
        assert!(front.contains(r#"data-correct="1" data-words="[&quot;\&quot;hello, world\&quot;&quot;,&quot;me&quot;]""#));
    }
}
