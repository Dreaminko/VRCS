use std::path::Path;
use std::sync::Arc;

use sudachi::analysis::Mode;
use sudachi::analysis::stateful_tokenizer::StatefulTokenizer;
use sudachi::config::Config;
use sudachi::dic::dictionary::JapaneseDictionary;

use super::RubyRun;
use crate::config::JaRubyScript;

const MAX_CHUNK_CHARS: usize = 256;

pub(crate) struct JaSudachiEngine {
    dict: Arc<JapaneseDictionary>,
}

impl JaSudachiEngine {
    pub(crate) fn load(system_dic_path: &Path) -> Result<Self, String> {
        let cfg = Config::new(None, None, Some(system_dic_path.to_path_buf()))
            .map_err(|error| format!("Failed to build Sudachi config: {error}"))?;
        let dict = JapaneseDictionary::from_cfg(&cfg)
            .map_err(|error| format!("Failed to load Sudachi system.dic: {error}"))?;
        Ok(Self {
            dict: Arc::new(dict),
        })
    }

    pub(crate) fn annotate(&self, text: &str, script: JaRubyScript) -> Vec<RubyRun> {
        if text.is_empty() {
            return Vec::new();
        }
        match script {
            JaRubyScript::Hiragana | JaRubyScript::Katakana => {
                if !contains_kanji_or_iteration(text) {
                    return vec![RubyRun::Plain { t: text.to_owned() }];
                }
            }
            JaRubyScript::RomajiHepburn => {
                if !contains_japanese_script(text) {
                    return vec![RubyRun::Plain { t: text.to_owned() }];
                }
            }
        }

        let mut runs = Vec::new();
        for (is_url, span) in split_urls(text) {
            if is_url {
                push_plain(&mut runs, span);
                continue;
            }
            for chunk in split_chunks(span, MAX_CHUNK_CHARS) {
                self.annotate_chunk(chunk, script, &mut runs);
            }
        }
        runs
    }

    fn annotate_chunk(&self, chunk: &str, script: JaRubyScript, out: &mut Vec<RubyRun>) {
        if chunk.is_empty() {
            return;
        }
        if matches!(script, JaRubyScript::Hiragana | JaRubyScript::Katakana)
            && !contains_kanji_or_iteration(chunk)
        {
            push_plain(out, chunk);
            return;
        }
        if script == JaRubyScript::RomajiHepburn && !contains_japanese_script(chunk) {
            push_plain(out, chunk);
            return;
        }

        let mut tokenizer = StatefulTokenizer::new(&*self.dict, Mode::C);
        tokenizer.reset().push_str(chunk);
        if tokenizer.do_tokenize().is_err() {
            push_plain(out, chunk);
            return;
        }
        let Ok(mlist) = tokenizer.into_morpheme_list() else {
            push_plain(out, chunk);
            return;
        };
        let mut sub_list = mlist.empty_clone();
        let mut cursor = 0usize;

        for idx in 0..mlist.len() {
            let m = mlist.get(idx);
            let m_begin = m.begin();
            let m_end = m.end();
            if m_begin < cursor || m_end > chunk.len() || m_begin > m_end {
                continue;
            }
            if m_begin > cursor {
                push_plain(out, &chunk[cursor..m_begin]);
            }

            let parent_reading: Vec<char> = m.reading_form().chars().collect();
            sub_list.clear();
            let has_sub =
                m.split_into(Mode::A, &mut sub_list).unwrap_or(false) && sub_list.len() > 1;
            if has_sub
                && let Some(sub_slices) =
                    align_sub_readings(&sub_list, m_begin, m_end, &parent_reading)
            {
                for (sub_idx, (r_start, r_end)) in sub_slices.into_iter().enumerate() {
                    let sub = sub_list.get(sub_idx);
                    let surface = &chunk[sub.begin()..sub.end()];
                    let reading: String = parent_reading[r_start..r_end].iter().collect();
                    emit_morpheme(surface, &reading, sub.part_of_speech(), script, out);
                }
            } else {
                let surface = &chunk[m_begin..m_end];
                emit_morpheme(surface, m.reading_form(), m.part_of_speech(), script, out);
            }
            cursor = m_end;
        }

        if cursor < chunk.len() {
            push_plain(out, &chunk[cursor..]);
        }
    }
}

/// Partitions the Mode::C parent reading across Mode::A sub-morphemes so rendaku
/// and sokuon assimilations (e.g. `衝動買い` -> `がい`, `株式会社` -> `がいしゃ`) are preserved.
fn align_sub_readings<D: sudachi::dic::DictionaryAccess>(
    sub_list: &sudachi::prelude::MorphemeList<D>,
    expected_begin: usize,
    expected_end: usize,
    parent_reading: &[char],
) -> Option<Vec<(usize, usize)>> {
    let mut byte_cursor = expected_begin;
    let mut r_cursor = 0usize;
    let mut slices = Vec::with_capacity(sub_list.len());
    for idx in 0..sub_list.len() {
        let sub = sub_list.get(idx);
        if sub.begin() != byte_cursor || sub.end() < sub.begin() {
            return None;
        }
        byte_cursor = sub.end();
        let r_len = sub.reading_form().chars().count();
        if r_len == 0 || r_cursor + r_len > parent_reading.len() {
            return None;
        }
        slices.push((r_cursor, r_cursor + r_len));
        r_cursor += r_len;
    }
    (byte_cursor == expected_end && r_cursor == parent_reading.len()).then_some(slices)
}

fn emit_morpheme(
    surface: &str,
    reading_katakana: &str,
    pos: &[String],
    script: JaRubyScript,
    out: &mut Vec<RubyRun>,
) {
    if surface.is_empty() {
        return;
    }
    match script {
        JaRubyScript::Hiragana | JaRubyScript::Katakana => {
            if !contains_kanji_or_iteration(surface)
                || reading_katakana.is_empty()
                || !is_valid_kana_reading(reading_katakana)
            {
                push_plain(out, surface);
                return;
            }
            align_okurigana(surface, reading_katakana, script, out);
        }
        JaRubyScript::RomajiHepburn => {
            if !contains_japanese_script(surface) {
                push_plain(out, surface);
                return;
            }
            let is_particle = pos.first().is_some_and(|p| p == "助詞");
            let romaji = if is_particle && surface == "は" {
                "wa".to_owned()
            } else if is_particle && surface == "へ" {
                "e".to_owned()
            } else if is_particle && surface == "を" {
                "o".to_owned()
            } else if !reading_katakana.is_empty() && is_valid_kana_reading(reading_katakana) {
                kana_to_hepburn_romaji(reading_katakana)
            } else if surface.chars().all(is_kana_or_prolonged) {
                kana_to_hepburn_romaji(surface)
            } else {
                String::new()
            };

            if romaji.is_empty() {
                push_plain(out, surface);
            } else {
                out.push(RubyRun::Ruby {
                    b: surface.to_owned(),
                    r: romaji,
                });
            }
        }
    }
}

pub(crate) fn push_plain(out: &mut Vec<RubyRun>, text: &str) {
    if text.is_empty() {
        return;
    }
    if let Some(RubyRun::Plain { t }) = out.last_mut() {
        t.push_str(text);
    } else {
        out.push(RubyRun::Plain { t: text.to_owned() });
    }
}

fn push_ruby(out: &mut Vec<RubyRun>, base: &str, reading_hiragana: &str, script: JaRubyScript) {
    if base.is_empty() {
        return;
    }
    if reading_hiragana.is_empty() {
        push_plain(out, base);
        return;
    }
    let formatted = match script {
        JaRubyScript::Hiragana => reading_hiragana.to_owned(),
        JaRubyScript::Katakana => hiragana_to_katakana(reading_hiragana),
        JaRubyScript::RomajiHepburn => kana_to_hepburn_romaji(reading_hiragana),
    };
    if formatted == base {
        push_plain(out, base);
    } else {
        out.push(RubyRun::Ruby {
            b: base.to_owned(),
            r: formatted,
        });
    }
}

/// Aligns kanji stems and okurigana for a single morpheme, stripping matching
/// leading/trailing kana and uniquely-anchored middle okurigana (e.g. `申し込む`).
pub(crate) fn align_okurigana(
    surface: &str,
    reading: &str,
    script: JaRubyScript,
    out: &mut Vec<RubyRun>,
) {
    let s_chars: Vec<char> = surface.chars().collect();
    let r_hira_str = katakana_to_hiragana(reading);
    let r_chars: Vec<char> = r_hira_str.chars().collect();

    let mut s_start = 0usize;
    let mut r_start = 0usize;
    while s_start < s_chars.len()
        && r_start < r_chars.len()
        && !is_kanji_or_iteration(s_chars[s_start])
        && to_hiragana_char(s_chars[s_start]) == r_chars[r_start]
    {
        s_start += 1;
        r_start += 1;
    }

    let mut s_end = s_chars.len();
    let mut r_end = r_chars.len();
    while s_end > s_start
        && r_end > r_start
        && !is_kanji_or_iteration(s_chars[s_end - 1])
        && to_hiragana_char(s_chars[s_end - 1]) == r_chars[r_end - 1]
    {
        s_end -= 1;
        r_end -= 1;
    }

    if s_start > 0 {
        let prefix: String = s_chars[..s_start].iter().collect();
        push_plain(out, &prefix);
    }

    let core_s = &s_chars[s_start..s_end];
    let core_r = &r_chars[r_start..r_end];

    if core_s.is_empty() {
        // Entire surface matched kana literally.
    } else if core_r.is_empty() {
        let text: String = core_s.iter().collect();
        push_plain(out, &text);
    } else if core_s.iter().all(|&c| is_kanji_or_iteration(c)) {
        let base: String = core_s.iter().collect();
        let read: String = core_r.iter().collect();
        push_ruby(out, &base, &read, script);
    } else if let Some(split_runs) = match_internal_okurigana(core_s, core_r) {
        for (is_kanji, base, read) in split_runs {
            if is_kanji {
                push_ruby(out, &base, &read, script);
            } else {
                push_plain(out, &base);
            }
        }
    } else {
        let base: String = core_s.iter().collect();
        let read: String = core_r.iter().collect();
        push_ruby(out, &base, &read, script);
    }

    if s_end < s_chars.len() {
        let suffix: String = s_chars[s_end..].iter().collect();
        push_plain(out, &suffix);
    }
}

#[derive(Debug)]
struct SurfaceBlock {
    is_kanji: bool,
    surface: Vec<char>,
    hira_anchor: Vec<char>,
}

fn match_internal_okurigana(
    core_s: &[char],
    core_r: &[char],
) -> Option<Vec<(bool, String, String)>> {
    let mut blocks: Vec<SurfaceBlock> = Vec::new();
    for &ch in core_s {
        let is_kanji = is_kanji_or_iteration(ch);
        if let Some(last) = blocks.last_mut().filter(|b| b.is_kanji == is_kanji) {
            last.surface.push(ch);
            if !is_kanji {
                last.hira_anchor.push(to_hiragana_char(ch));
            }
        } else {
            blocks.push(SurfaceBlock {
                is_kanji,
                surface: vec![ch],
                hira_anchor: if is_kanji {
                    Vec::new()
                } else {
                    vec![to_hiragana_char(ch)]
                },
            });
        }
    }

    // Limit backtracking complexity on unusual noisy tokens.
    if blocks.len() < 3 || blocks.len() > 9 {
        return None;
    }

    // Find whether there is a UNIQUE assignment of reading slices to blocks where
    // every kanji block gets >= 1 reading char and every kana block matches its anchor.
    let mut unique_splits: Option<Vec<(usize, usize)>> = None;
    let mut current_splits = Vec::with_capacity(blocks.len());

    fn search(
        blocks: &[SurfaceBlock],
        block_idx: usize,
        r_pos: usize,
        core_r: &[char],
        current: &mut Vec<(usize, usize)>,
        found: &mut Option<Vec<(usize, usize)>>,
        match_count: &mut usize,
    ) {
        if *match_count > 1 {
            return;
        }
        if block_idx == blocks.len() {
            if r_pos == core_r.len() {
                *match_count += 1;
                if *match_count == 1 {
                    *found = Some(current.clone());
                } else {
                    *found = None;
                }
            }
            return;
        }

        let block = &blocks[block_idx];
        if !block.is_kanji {
            let anchor = &block.hira_anchor;
            if r_pos + anchor.len() <= core_r.len()
                && &core_r[r_pos..r_pos + anchor.len()] == anchor
            {
                current.push((r_pos, r_pos + anchor.len()));
                search(
                    blocks,
                    block_idx + 1,
                    r_pos + anchor.len(),
                    core_r,
                    current,
                    found,
                    match_count,
                );
                current.pop();
            }
            return;
        }

        // Kanji block: if last block, must consume all remaining reading (>= 1 char).
        if block_idx + 1 == blocks.len() {
            if r_pos < core_r.len() {
                current.push((r_pos, core_r.len()));
                search(
                    blocks,
                    block_idx + 1,
                    core_r.len(),
                    core_r,
                    current,
                    found,
                    match_count,
                );
                current.pop();
            }
            return;
        }

        // Reserve at least 1 char for each remaining kanji block and anchor len for remaining kana blocks.
        let min_remaining: usize = blocks[block_idx + 1..]
            .iter()
            .map(|b| if b.is_kanji { 1 } else { b.hira_anchor.len() })
            .sum();
        if r_pos + 1 + min_remaining > core_r.len() {
            return;
        }
        let max_end = core_r.len() - min_remaining;
        for end in (r_pos + 1)..=max_end {
            current.push((r_pos, end));
            search(
                blocks,
                block_idx + 1,
                end,
                core_r,
                current,
                found,
                match_count,
            );
            current.pop();
            if *match_count > 1 {
                return;
            }
        }
    }

    let mut match_count = 0usize;
    search(
        &blocks,
        0,
        0,
        core_r,
        &mut current_splits,
        &mut unique_splits,
        &mut match_count,
    );

    let splits = unique_splits?;
    Some(
        blocks
            .into_iter()
            .zip(splits)
            .map(|(block, (r_s, r_e))| {
                let surface: String = block.surface.iter().collect();
                let reading: String = core_r[r_s..r_e].iter().collect();
                (block.is_kanji, surface, reading)
            })
            .collect(),
    )
}

pub(crate) fn is_kanji_or_iteration(ch: char) -> bool {
    matches!(
        ch,
        '\u{4E00}'..='\u{9FFF}'
            | '\u{3400}'..='\u{4DBF}'
            | '\u{F900}'..='\u{FAFF}'
            | '\u{20000}'..='\u{2CEAF}'
            | '々'
            | 'ヶ'
            | 'ヵ'
            | '〆'
    )
}

pub(crate) fn contains_kanji_or_iteration(text: &str) -> bool {
    text.chars().any(is_kanji_or_iteration)
}

fn is_hiragana(ch: char) -> bool {
    matches!(ch, '\u{3041}'..='\u{3096}' | '\u{309D}'..='\u{309E}')
}

fn is_katakana(ch: char) -> bool {
    matches!(ch, '\u{30A1}'..='\u{30FA}' | '\u{30FD}'..='\u{30FE}')
}

fn is_kana_or_prolonged(ch: char) -> bool {
    is_hiragana(ch) || is_katakana(ch) || ch == 'ー'
}

pub(crate) fn contains_japanese_script(text: &str) -> bool {
    text.chars()
        .any(|ch| is_kanji_or_iteration(ch) || is_hiragana(ch) || is_katakana(ch))
}

fn is_valid_kana_reading(reading: &str) -> bool {
    reading.chars().all(is_kana_or_prolonged)
}

fn to_hiragana_char(ch: char) -> char {
    match ch {
        '\u{30A1}'..='\u{30F6}' => char::from_u32(ch as u32 - 0x60).unwrap_or(ch),
        'ヽ' => 'ゝ',
        'ヾ' => 'ゞ',
        _ => ch,
    }
}

fn to_katakana_char(ch: char) -> char {
    match ch {
        '\u{3041}'..='\u{3096}' => char::from_u32(ch as u32 + 0x60).unwrap_or(ch),
        'ゝ' => 'ヽ',
        'ゞ' => 'ヾ',
        _ => ch,
    }
}

pub(crate) fn katakana_to_hiragana(text: &str) -> String {
    text.chars().map(to_hiragana_char).collect()
}

pub(crate) fn hiragana_to_katakana(text: &str) -> String {
    text.chars().map(to_katakana_char).collect()
}

/// Converts hiragana or katakana reading text into Modified Hepburn romaji.
pub(crate) fn kana_to_hepburn_romaji(reading: &str) -> String {
    let hira = katakana_to_hiragana(reading);
    let chars: Vec<char> = hira.chars().collect();
    let mut out = String::with_capacity(chars.len() * 2);
    let mut i = 0usize;
    let mut pending_sokuon = false;

    while i < chars.len() {
        let ch = chars[i];
        if ch == 'っ' {
            pending_sokuon = true;
            i += 1;
            continue;
        }
        if ch == 'ん' {
            if pending_sokuon {
                pending_sokuon = false;
            }
            out.push('n');
            if let Some(&next) = chars.get(i + 1)
                && matches!(
                    next,
                    'あ' | 'い'
                        | 'う'
                        | 'え'
                        | 'お'
                        | 'や'
                        | 'ゆ'
                        | 'よ'
                        | 'ぁ'
                        | 'ぃ'
                        | 'ぅ'
                        | 'ぇ'
                        | 'ぉ'
                )
            {
                out.push('\'');
            }
            i += 1;
            continue;
        }
        if ch == 'ー' {
            pending_sokuon = false;
            apply_macron_to_last_vowel(&mut out);
            i += 1;
            continue;
        }

        let (syllable, consumed) = if i + 1 < chars.len()
            && let Some(digraph) = hepburn_digraph(ch, chars[i + 1])
        {
            (digraph, 2)
        } else if let Some(mono) = hepburn_monograph(ch) {
            (mono, 1)
        } else {
            pending_sokuon = false;
            i += 1;
            continue;
        };

        if pending_sokuon {
            pending_sokuon = false;
            if syllable.starts_with("ch") {
                out.push('t');
            } else if let Some(first) = syllable.chars().next()
                && first.is_ascii_alphabetic()
                && !matches!(first, 'a' | 'i' | 'u' | 'e' | 'o')
            {
                out.push(first);
            }
        }

        // Collapse long vowels (aa/ii/uu/ee/ou/oo -> macron in Modified Hepburn, except 'ii' stays 'ii' or macron?
        // Standard Modified Hepburn uses ā, ū, ē, ō for long vowels inside a morpheme while keeping 'ii' as 'ii').
        append_hepburn_syllable(&mut out, syllable);
        i += consumed;
    }

    out
}

fn append_hepburn_syllable(out: &mut String, syllable: &str) {
    if let Some(first) = syllable.chars().next()
        && syllable.len() == 1
        && let Some(last) = out.chars().last()
    {
        let replacement = match (last, first) {
            ('a', 'a') => Some('ā'),
            ('u', 'u') => Some('ū'),
            ('e', 'e') => Some('ē'),
            ('o', 'o') | ('o', 'u') => Some('ō'),
            _ => None,
        };
        if let Some(macron) = replacement {
            out.pop();
            out.push(macron);
            return;
        }
    }
    out.push_str(syllable);
}

fn apply_macron_to_last_vowel(out: &mut String) {
    let Some(last) = out.chars().last() else {
        return;
    };
    let macron = match last {
        'a' => 'ā',
        'i' => 'ī',
        'u' => 'ū',
        'e' => 'ē',
        'o' => 'ō',
        _ => return,
    };
    out.pop();
    out.push(macron);
}

fn hepburn_digraph(c1: char, c2: char) -> Option<&'static str> {
    Some(match (c1, c2) {
        ('き', 'ゃ') => "kya",
        ('き', 'ゅ') => "kyu",
        ('き', 'ょ') => "kyo",
        ('ぎ', 'ゃ') => "gya",
        ('ぎ', 'ゅ') => "gyu",
        ('ぎ', 'ょ') => "gyo",
        ('し', 'ゃ') => "sha",
        ('し', 'ゅ') => "shu",
        ('し', 'ぇ') => "she",
        ('し', 'ょ') => "sho",
        ('じ', 'ゃ') => "ja",
        ('じ', 'ゅ') => "ju",
        ('じ', 'ぇ') => "je",
        ('じ', 'ょ') => "jo",
        ('ぢ', 'ゃ') => "ja",
        ('ぢ', 'ゅ') => "ju",
        ('ぢ', 'ょ') => "jo",
        ('ち', 'ゃ') => "cha",
        ('ち', 'ゅ') => "chu",
        ('ち', 'ぇ') => "che",
        ('ち', 'ょ') => "cho",
        ('に', 'ゃ') => "nya",
        ('に', 'ゅ') => "nyu",
        ('に', 'ょ') => "nyo",
        ('ひ', 'ゃ') => "hya",
        ('ひ', 'ゅ') => "hyu",
        ('ひ', 'ょ') => "hyo",
        ('び', 'ゃ') => "bya",
        ('び', 'ゅ') => "byu",
        ('び', 'ょ') => "byo",
        ('ぴ', 'ゃ') => "pya",
        ('ぴ', 'ゅ') => "pyu",
        ('ぴ', 'ょ') => "pyo",
        ('み', 'ゃ') => "mya",
        ('み', 'ゅ') => "myu",
        ('み', 'ょ') => "myo",
        ('り', 'ゃ') => "rya",
        ('り', 'ゅ') => "ryu",
        ('り', 'ょ') => "ryo",
        ('ふ', 'ぁ') => "fa",
        ('ふ', 'ぃ') => "fi",
        ('ふ', 'ぇ') => "fe",
        ('ふ', 'ぉ') => "fo",
        ('て', 'ぃ') => "ti",
        ('で', 'ぃ') => "di",
        ('と', 'ぅ') => "tu",
        ('ど', 'ぅ') => "du",
        ('う', 'ぃ') => "wi",
        ('う', 'ぇ') => "we",
        ('う', 'ぉ') => "wo",
        ('つ', 'ぁ') => "tsa",
        ('つ', 'ぃ') => "tsi",
        ('つ', 'ぇ') => "tse",
        ('つ', 'ぉ') => "tso",
        ('ゔ', 'ぁ') => "va",
        ('ゔ', 'ぃ') => "vi",
        ('ゔ', 'ぇ') => "ve",
        ('ゔ', 'ぉ') => "vo",
        _ => return None,
    })
}

fn hepburn_monograph(ch: char) -> Option<&'static str> {
    Some(match ch {
        'あ' | 'ぁ' => "a",
        'い' | 'ぃ' => "i",
        'う' | 'ぅ' => "u",
        'え' | 'ぇ' => "e",
        'お' | 'ぉ' => "o",
        'か' | 'ゕ' => "ka",
        'き' => "ki",
        'く' => "ku",
        'け' | 'ゖ' => "ke",
        'こ' => "ko",
        'が' => "ga",
        'ぎ' => "gi",
        'ぐ' => "gu",
        'げ' => "ge",
        'ご' => "go",
        'さ' => "sa",
        'し' => "shi",
        'す' => "su",
        'せ' => "se",
        'そ' => "so",
        'ざ' => "za",
        'じ' | 'ぢ' => "ji",
        'ず' | 'づ' => "zu",
        'ぜ' => "ze",
        'ぞ' => "zo",
        'た' => "ta",
        'ち' => "chi",
        'つ' => "tsu",
        'て' => "te",
        'と' => "to",
        'だ' => "da",
        'で' => "de",
        'ど' => "do",
        'な' => "na",
        'に' => "ni",
        'ぬ' => "nu",
        'ね' => "ne",
        'の' => "no",
        'は' => "ha",
        'ひ' => "hi",
        'ふ' => "fu",
        'へ' => "he",
        'ほ' => "ho",
        'ば' => "ba",
        'び' => "bi",
        'ぶ' => "bu",
        'べ' => "be",
        'ぼ' => "bo",
        'ぱ' => "pa",
        'ぴ' => "pi",
        'ぷ' => "pu",
        'ぺ' => "pe",
        'ぽ' => "po",
        'ま' => "ma",
        'み' => "mi",
        'む' => "mu",
        'め' => "me",
        'も' => "mo",
        'や' | 'ゃ' => "ya",
        'ゆ' | 'ゅ' => "yu",
        'よ' | 'ょ' => "yo",
        'ら' => "ra",
        'り' => "ri",
        'る' => "ru",
        'れ' => "re",
        'ろ' => "ro",
        'わ' | 'ゎ' => "wa",
        'ゐ' => "i",
        'ゑ' => "e",
        'を' => "o",
        'ゔ' => "vu",
        _ => return None,
    })
}

fn split_urls(text: &str) -> Vec<(bool, &str)> {
    let mut out = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let http_pos = rest.find("http://");
        let https_pos = rest.find("https://");
        let next_url = match (http_pos, https_pos) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        };
        let Some(pos) = next_url else {
            out.push((false, rest));
            break;
        };
        if pos > 0 {
            out.push((false, &rest[..pos]));
        }
        let after = &rest[pos..];
        let url_end = after
            .char_indices()
            .find(|&(_, ch)| {
                ch.is_whitespace()
                    || !ch.is_ascii()
                    || matches!(ch, '"' | '\'' | '<' | '>' | ')' | ']')
            })
            .map(|(idx, _)| idx)
            .unwrap_or(after.len());
        if url_end <= "https://".len() {
            out.push((false, &after[..url_end]));
        } else {
            out.push((true, &after[..url_end]));
        }
        rest = &after[url_end..];
    }
    out
}

fn split_chunks(text: &str, max_chars: usize) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start_byte = 0usize;
    let mut char_count = 0usize;
    let mut last_punct_end: Option<usize> = None;

    for (idx, ch) in text.char_indices() {
        let next_byte = idx + ch.len_utf8();
        char_count += 1;
        if matches!(ch, '。' | '！' | '？' | '\n' | '!' | '?' | '、' | '，') {
            last_punct_end = Some(next_byte);
        }
        if char_count >= max_chars {
            let cut = last_punct_end.unwrap_or(next_byte);
            out.push(&text[start_byte..cut]);
            // Recount chars between `cut` and `next_byte` if we split at an earlier punctuation.
            char_count = text[cut..next_byte].chars().count();
            start_byte = cut;
            last_punct_end = None;
        }
    }
    if start_byte < text.len() {
        out.push(&text[start_byte..]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn render_bracket(runs: &[RubyRun]) -> String {
        let mut out = String::new();
        for run in runs {
            match run {
                RubyRun::Plain { t } => out.push_str(t),
                RubyRun::Ruby { b, r } => {
                    out.push_str(b);
                    out.push('[');
                    out.push_str(r);
                    out.push(']');
                }
            }
        }
        out
    }

    #[test]
    fn okurigana_alignment_handles_prefix_suffix_internal_and_jukujikun() {
        let cases = [
            ("申し込む", "モウシコム", "申[もう]し込[こ]む"),
            ("取り扱い", "トリアツカイ", "取[と]り扱[あつか]い"),
            ("お見舞い", "オミマイ", "お見舞[みま]い"),
            ("食べ", "タベ", "食[た]べ"),
            ("人々", "ヒトビト", "人々[ひとびと]"),
            ("大人", "オトナ", "大人[おとな]"),
            ("今日", "キョウ", "今日[きょう]"),
            ("学校", "ガッコウ", "学校[がっこう]"),
        ];
        for (surface, reading, expected) in cases {
            let mut runs = Vec::new();
            align_okurigana(surface, reading, JaRubyScript::Hiragana, &mut runs);
            assert_eq!(render_bracket(&runs), expected, "{surface}");
        }

        let mut kata_runs = Vec::new();
        align_okurigana(
            "申し込む",
            "モウシコム",
            JaRubyScript::Katakana,
            &mut kata_runs,
        );
        assert_eq!(render_bracket(&kata_runs), "申[モウ]し込[コ]む");
    }

    #[test]
    fn hepburn_romaji_handles_sokuon_syllabic_n_macrons_and_digraphs() {
        assert_eq!(kana_to_hepburn_romaji("トウキョウ"), "tōkyō");
        assert_eq!(kana_to_hepburn_romaji("ガッコウ"), "gakkō");
        assert_eq!(kana_to_hepburn_romaji("マッチャ"), "matcha");
        assert_eq!(kana_to_hepburn_romaji("シンブン"), "shinbun");
        assert_eq!(kana_to_hepburn_romaji("レンアイ"), "ren'ai");
        assert_eq!(kana_to_hepburn_romaji("コンヤ"), "kon'ya");
        assert_eq!(kana_to_hepburn_romaji("コーヒー"), "kōhī");
    }

    #[test]
    fn url_and_chunk_splitters_preserve_exact_input_bytes() {
        let long_ja = format!(
            "これはリンク https://example.com/path?x=1 です。{}",
            "日本語の文章を長く続けてテストします。".repeat(30)
        );
        let mut reconstructed = String::new();
        for (is_url, span) in split_urls(&long_ja) {
            if is_url {
                assert_eq!(span, "https://example.com/path?x=1");
                reconstructed.push_str(span);
            } else {
                for chunk in split_chunks(span, MAX_CHUNK_CHARS) {
                    assert!(chunk.chars().count() <= MAX_CHUNK_CHARS);
                    reconstructed.push_str(chunk);
                }
            }
        }
        assert_eq!(reconstructed, long_ja);
    }

    #[test]
    fn real_sudachidict_core_v1_compound_jukujikun_and_romaji_if_present() {
        let Some(dic_path) =
            std::env::var_os("VRCS_TEST_SUDACHI_DIC").map(std::path::PathBuf::from)
        else {
            return;
        };
        if !dic_path.is_file() {
            return;
        }
        let engine = JaSudachiEngine::load(&dic_path).expect("real V1 SudachiDict should load");

        assert_eq!(
            render_bracket(&engine.annotate("食べ物を申し込む", JaRubyScript::Hiragana)),
            "食[た]べ物[もの]を申[もう]し込[こ]む"
        );
        assert_eq!(
            render_bracket(&engine.annotate("今日は株式会社へ行く", JaRubyScript::Hiragana)),
            "今日[きょう]は株式[かぶしき]会社[がいしゃ]へ行[い]く"
        );
        assert_eq!(
            render_bracket(&engine.annotate("大人と大人買い", JaRubyScript::Hiragana)),
            "大人[おとな]と大人買[おとなが]い"
        );
        assert_eq!(
            render_bracket(&engine.annotate("学校の人々", JaRubyScript::Hiragana)),
            "学校[がっこう]の人々[ひとびと]"
        );
        let romaji =
            render_bracket(&engine.annotate("東京へ行きます", JaRubyScript::RomajiHepburn));
        assert!(romaji.contains("東京[tōkyō]"), "got {romaji}");
        assert!(romaji.contains("へ[e]"), "got {romaji}");
    }
}
