use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PartialLearningSegment {
    #[serde(default)]
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reading: Option<String>,
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub explanation: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PartialLearningGrammarPoint {
    #[serde(default)]
    pub form: String,
    #[serde(default)]
    pub meaning: String,
    #[serde(default)]
    pub note: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PartialLearningExample {
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub translation: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PartialLearningCustomBlockOutput {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub content: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PartialLearningAnalysis {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_type: Option<String>,
    #[serde(default)]
    pub summary: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sentence_translation: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_meaning: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reading: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_form: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part_of_speech: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub register: Option<String>,
    #[serde(default)]
    pub segments: Vec<PartialLearningSegment>,
    #[serde(default)]
    pub grammar_points: Vec<PartialLearningGrammarPoint>,
    #[serde(default)]
    pub uncertainties: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_tip: Option<String>,
    #[serde(default)]
    pub examples: Vec<PartialLearningExample>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub custom_blocks: Vec<PartialLearningCustomBlockOutput>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum AnalysisStreamEvent {
    Stage(&'static str),
    Partial(Box<PartialLearningAnalysis>),
}

pub fn extract_partial_analysis(raw: &str) -> Option<PartialLearningAnalysis> {
    let mut trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("```") {
        let nl = rest.find('\n')?;
        trimmed = rest[nl + 1..].trim();
        trimmed = trimmed.strip_suffix("```").unwrap_or(trimmed).trim();
    }
    let start = trimmed.find('{')?;
    let src = &trimmed[start..];

    #[derive(Clone, Copy)]
    enum Frame {
        Array,
        Object {
            key_start: Option<usize>,
            has_colon: bool,
        },
    }

    let mut stack = Vec::<Frame>::new();
    let mut in_string = false;
    let mut str_start = 0usize;
    let mut escape = false;
    let mut escape_start = 0usize;
    let mut u_needed = 0u8;
    let mut end = src.len();

    for (idx, ch) in src.char_indices() {
        if in_string {
            if escape {
                escape = false;
                if ch == 'u' {
                    u_needed = 4;
                }
            } else if u_needed > 0 {
                if ch.is_ascii_hexdigit() {
                    u_needed -= 1;
                } else {
                    u_needed = 0;
                }
            } else if ch == '\\' {
                escape = true;
                escape_start = idx;
            } else if ch == '"' {
                in_string = false;
                if let Some(Frame::Object {
                    key_start,
                    has_colon: false,
                }) = stack.last_mut()
                {
                    *key_start = Some(str_start);
                }
            }
            continue;
        }
        match ch {
            '"' => {
                in_string = true;
                str_start = idx;
                u_needed = 0;
            }
            '{' => stack.push(Frame::Object {
                key_start: None,
                has_colon: false,
            }),
            '[' => stack.push(Frame::Array),
            '}' | ']' => {
                stack.pop();
                if stack.is_empty() {
                    end = idx + ch.len_utf8();
                    break;
                }
            }
            ':' => {
                if let Some(Frame::Object { has_colon, .. }) = stack.last_mut() {
                    *has_colon = true;
                }
            }
            ',' => {
                if let Some(Frame::Object {
                    key_start,
                    has_colon,
                }) = stack.last_mut()
                {
                    *key_start = None;
                    *has_colon = false;
                }
            }
            _ => {}
        }
    }

    let mut out = if in_string {
        if matches!(
            stack.last(),
            Some(Frame::Object {
                has_colon: false,
                ..
            })
        ) {
            let prefix = src[..str_start].trim_end();
            prefix
                .strip_suffix(',')
                .unwrap_or(prefix)
                .trim_end()
                .to_owned()
        } else {
            let cut = if escape || u_needed > 0 {
                escape_start
            } else {
                end
            };
            let mut s = src[..cut].to_owned();
            s.push('"');
            s
        }
    } else {
        let mut s = src[..end].trim_end();
        if let Some(last_delim) = s.rfind([':', ',', '[', '{', '}']) {
            let tail = s[last_delim + 1..].trim();
            let incomplete_token = matches!(
                tail,
                "t" | "tr" | "tru" | "f" | "fa" | "fal" | "fals" | "n" | "nu" | "nul" | "-"
            ) || (!tail.is_empty()
                && tail.ends_with(['.', 'e', 'E', '+', '-']));
            if incomplete_token {
                s = s[..=last_delim].trim_end();
            }
        }
        if let Some(Frame::Object {
            key_start: Some(ks),
            has_colon,
        }) = stack.last()
            && (s.ends_with(':') || !*has_colon)
        {
            s = src[..*ks].trim_end();
        }
        s.strip_suffix(',').unwrap_or(s).trim_end().to_owned()
    };

    for frame in stack.iter().rev() {
        out.push(match frame {
            Frame::Array => ']',
            Frame::Object { .. } => '}',
        });
    }

    let mut parsed: PartialLearningAnalysis = serde_json::from_str(&out).ok()?;
    parsed.segments.retain(|s| {
        !s.text.trim().is_empty() || !s.role.trim().is_empty() || !s.explanation.trim().is_empty()
    });
    parsed.grammar_points.retain(|g| {
        !g.form.trim().is_empty() || !g.meaning.trim().is_empty() || !g.note.trim().is_empty()
    });
    parsed
        .examples
        .retain(|e| !e.source.trim().is_empty() || !e.translation.trim().is_empty());
    parsed
        .custom_blocks
        .retain(|b| !b.id.trim().is_empty() && !b.content.trim().is_empty());
    parsed.uncertainties.retain(|u| !u.trim().is_empty());
    Some(parsed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_partial_learning_analysis_from_incomplete_json_prefixes() {
        assert_eq!(extract_partial_analysis("   "), None);
        let fenced = "```json\n{\"task_type\":\"sentence_\",\"summary\":\"Hello\\";
        let partial = extract_partial_analysis(fenced).unwrap();
        assert_eq!(partial.summary, "Hello");

        let partial = extract_partial_analysis(
            r#"{"summary":"Meaning","segments":[{"text":"猫","role":"noun","explanation":"cat"},{"text":"が","incomplete_key":"#,
        )
        .unwrap();
        assert_eq!(partial.summary, "Meaning");
        assert_eq!(partial.segments.len(), 2);
        assert_eq!(partial.segments[1].text, "が");

        let partial = extract_partial_analysis(
            r#"{"summary":"Done","uncertainties":["one",""],"confidence":"hi"#,
        )
        .unwrap();
        assert_eq!(partial.summary, "Done");
        assert_eq!(partial.uncertainties, vec!["one"]);
    }
}
