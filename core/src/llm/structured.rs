//! Shared helpers for formatting conversational text-AI inputs and extracting
//! structured JSON responses from reasoning-capable or markdown-fenced model output.

use serde_json::Value;

/// Single conversational turn borrowed for prompt transcript formatting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ChatTurn<'a> {
    pub role: &'a str,
    pub content: &'a str,
}

/// Bounds and formatting controls for [`format_conversation_transcript`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TranscriptOptions {
    pub max_messages: usize,
    pub max_message_chars: usize,
    pub header: Option<&'static str>,
}

impl Default for TranscriptOptions {
    fn default() -> Self {
        Self {
            max_messages: 16,
            max_message_chars: 4000,
            header: Some("Conversation:"),
        }
    }
}

/// Formats recent conversation turns into a plain-text transcript for providers
/// invoked through `LlmRequest { instructions, input }`.
pub(crate) fn format_conversation_transcript(
    messages: &[ChatTurn<'_>],
    options: TranscriptOptions,
) -> String {
    let mut transcript = String::new();
    if let Some(header) = options.header {
        transcript.push_str(header);
        transcript.push('\n');
    }
    let start = messages.len().saturating_sub(options.max_messages);
    for msg in &messages[start..] {
        let role = if msg.role.eq_ignore_ascii_case("assistant") {
            "Assistant"
        } else {
            "User"
        };
        let content: String = msg
            .content
            .trim()
            .chars()
            .take(options.max_message_chars)
            .collect();
        if content.is_empty() {
            continue;
        }
        transcript.push_str(role);
        transcript.push_str(": ");
        transcript.push_str(&content);
        transcript.push('\n');
    }
    transcript
}

/// Strips inline `<think>...</think>` reasoning blocks (including a leading
/// orphan `</think>` or unclosed trailing `<think>`) from raw model output.
pub(crate) fn strip_think_tags(raw: &str) -> String {
    let raw = match (raw.find("</think>"), raw.find("<think>")) {
        (Some(close), open) if open.is_none_or(|open| close < open) => {
            &raw[close + "</think>".len()..]
        }
        _ => raw,
    };

    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(start) = rest.find("<think>") {
        out.push_str(&rest[..start]);
        let after = &rest[start + "<think>".len()..];
        if let Some(end) = after.find("</think>") {
            rest = &after[end + "</think>".len()..];
        } else {
            rest = "";
            break;
        }
    }
    out.push_str(rest);
    out
}

/// Extracts a top-level JSON object from raw LLM output, tolerating inline
/// `<think>` blocks, Markdown fenced code blocks, and surrounding prose.
pub(crate) fn extract_json_object(raw: &str) -> Option<Value> {
    let cleaned = strip_think_tags(raw);
    let trimmed = cleaned.trim();
    if let Ok(val) = serde_json::from_str::<Value>(trimmed)
        && val.is_object()
    {
        return Some(val);
    }

    // Try fenced code blocks (e.g. ```json ... ```).
    if let Some(val) = extract_fenced_json_object(trimmed) {
        return Some(val);
    }

    // Fallback: slice from first `{` to last `}`.
    let start = trimmed.find('{')?;
    let end = trimmed.rfind('}')?;
    if end > start
        && let Ok(val) = serde_json::from_str::<Value>(&trimmed[start..=end])
        && val.is_object()
    {
        return Some(val);
    }
    None
}

fn extract_fenced_json_object(trimmed: &str) -> Option<Value> {
    let mut rest = trimmed;
    while let Some(fence_start) = rest.find("```") {
        let after_fence = &rest[fence_start + 3..];
        let after_lang = after_fence
            .find('\n')
            .map(|idx| &after_fence[idx + 1..])
            .unwrap_or(after_fence);
        let Some(fence_end) = after_lang.find("```") else {
            break;
        };
        let candidate = after_lang[..fence_end].trim();
        if let Ok(val) = serde_json::from_str::<Value>(candidate)
            && val.is_object()
        {
            return Some(val);
        }
        rest = &after_lang[fence_end + 3..];
    }

    // Fallback for nested fences: first opening fence to last closing fence.
    let fence_start = trimmed.find("```")?;
    let after_fence = &trimmed[fence_start + 3..];
    let after_lang = after_fence
        .find('\n')
        .map(|idx| &after_fence[idx + 1..])
        .unwrap_or(after_fence);
    let fence_end = after_lang.rfind("```")?;
    serde_json::from_str::<Value>(after_lang[..fence_end].trim())
        .ok()
        .filter(Value::is_object)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_think_tags_handles_paired_unclosed_and_leading_close() {
        assert_eq!(strip_think_tags("<think>secret</think>hello"), "hello");
        assert_eq!(strip_think_tags("pre<think>unclosed"), "pre");
        assert_eq!(
            strip_think_tags("orphan reasoning</think>visible"),
            "visible"
        );
        assert_eq!(
            strip_think_tags("a<think>1</think>b<think>2</think>c"),
            "abc"
        );
    }

    #[test]
    fn extract_json_object_handles_raw_fenced_and_prose_wrapped() {
        let direct = extract_json_object(r#"{"ok": true}"#).unwrap();
        assert_eq!(direct["ok"], true);

        let fenced = extract_json_object(
            "<think>plan</think>\nHere you go:\n```json\n{\"action\":\"start\"}\n```\nDone.",
        )
        .unwrap();
        assert_eq!(fenced["action"], "start");

        let multi_fence =
            extract_json_object("```text\nnot json\n```\n```json\n{\"step\": 2}\n```").unwrap();
        assert_eq!(multi_fence["step"], 2);

        let prose = extract_json_object("Result -> {\"a\": 1, \"b\": {\"c\": 2}} thanks").unwrap();
        assert_eq!(prose["b"]["c"], 2);

        assert!(extract_json_object("[1, 2, 3]").is_none());
        assert!(extract_json_object("plain text only").is_none());
    }

    #[test]
    fn format_conversation_transcript_truncates_and_normalizes_roles() {
        let turns = [
            ChatTurn {
                role: "user",
                content: "first",
            },
            ChatTurn {
                role: "ASSISTANT",
                content: "   ",
            },
            ChatTurn {
                role: "assistant",
                content: "second reply",
            },
            ChatTurn {
                role: "user",
                content: "third message",
            },
        ];
        let formatted = format_conversation_transcript(
            &turns,
            TranscriptOptions {
                max_messages: 3,
                max_message_chars: 6,
                header: Some("Conversation:"),
            },
        );
        assert_eq!(
            formatted,
            "Conversation:\nAssistant: second\nUser: third \n"
        );
    }
}
