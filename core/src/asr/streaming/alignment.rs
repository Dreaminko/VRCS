//! Bounded, deterministic alignment of native text. No credentials or model calls.

pub(super) fn terminal(c: char) -> bool {
    matches!(
        c,
        '.' | '。'
            | '．'
            | '｡'
            | '!'
            | '！'
            | '?'
            | '？'
            | '؟'
            | '‼'
            | '⁇'
            | '⁈'
            | '⁉'
            | '\n'
            | '\r'
    )
}

fn closing(c: char) -> bool {
    matches!(
        c,
        '"' | '\'' | '”' | '’' | '」' | '』' | ')' | '）' | ']' | '】' | '》' | '»'
    )
}

/// UTF-8 byte boundaries, including quotes and whitespace. Decimals and common
/// abbreviations are not sentence ends. Never split a code point.
pub(super) fn sentences(text: &str) -> Vec<usize> {
    let chars: Vec<_> = text.char_indices().collect();
    let mut ends = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let (index, c) = chars[i];
        if !terminal(c) {
            i += 1;
            continue;
        }
        if c == '.' {
            let before = i.checked_sub(1).map(|j| chars[j].1);
            let after = chars.get(i + 1).map(|(_, c)| *c);
            if before.is_some_and(|c| c.is_ascii_digit())
                && after.is_some_and(|c| c.is_ascii_digit())
            {
                i += 1;
                continue;
            }
            let word = text[..index]
                .split_whitespace()
                .last()
                .unwrap_or("")
                .to_ascii_lowercase();
            if ["mr", "mrs", "ms", "dr", "prof", "e.g", "i.e", "vs"].contains(&word.as_str())
                || after.is_some_and(|c| c.is_ascii_alphabetic())
            {
                i += 1;
                continue;
            }
        }
        let mut end = index + c.len_utf8();
        let mut j = i + 1;
        for &(offset, next) in &chars[j..] {
            if closing(next) || next.is_whitespace() || terminal(next) {
                end = offset + next.len_utf8();
                j += 1;
            } else {
                break;
            }
        }
        if ends.last().is_none_or(|last| *last < end) {
            ends.push(end);
        }
        if ends.len() == 24 {
            break;
        }
        i = j;
    }
    ends
}

const MAX_MERGE: usize = 3;

fn raw_weight(text: &str) -> f64 {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .map(|c| {
            if matches!(c as u32, 0x3040..=0x30ff | 0x3400..=0x9fff | 0xac00..=0xd7af) {
                1.0
            } else {
                0.35
            }
        })
        .sum()
}

fn weight(text: &str) -> f64 {
    raw_weight(text).max(1.0)
}

fn number_slices(text: &str) -> Vec<&str> {
    let mut numbers = Vec::new();
    let mut start = None;
    for (i, &b) in text.as_bytes().iter().enumerate() {
        if b.is_ascii_digit() {
            if start.is_none() {
                start = Some(i);
            }
        } else if let Some(s) = start.take() {
            numbers.push(&text[s..i]);
        }
    }
    if let Some(s) = start {
        numbers.push(&text[s..]);
    }
    numbers
}

#[derive(Default)]
struct SpanFeatures<'a> {
    weight: f64,
    numbers: Vec<&'a str>,
}

struct SpanTable<'a> {
    spans: Vec<SpanFeatures<'a>>,
}

impl<'a> SpanTable<'a> {
    fn new(text: &'a str, bounds: &[usize]) -> Self {
        let n = bounds.len() - 1;
        let sentence_weights: Vec<f64> = (0..n)
            .map(|i| raw_weight(&text[bounds[i]..bounds[i + 1]]))
            .collect();
        let sentence_numbers: Vec<Vec<&'a str>> = (0..n)
            .map(|i| number_slices(&text[bounds[i]..bounds[i + 1]]))
            .collect();
        let mut spans = Vec::with_capacity(n * MAX_MERGE);
        for start in 0..n {
            let max_len = MAX_MERGE.min(n - start);
            let mut raw_sum = 0.0;
            for len in 1..=MAX_MERGE {
                if len <= max_len {
                    raw_sum += sentence_weights[start + len - 1];
                    let total_numbers: usize = sentence_numbers[start..start + len]
                        .iter()
                        .map(Vec::len)
                        .sum();
                    let numbers = if total_numbers == 0 {
                        Vec::new()
                    } else {
                        let mut merged = Vec::with_capacity(total_numbers);
                        for slice_nums in &sentence_numbers[start..start + len] {
                            merged.extend_from_slice(slice_nums);
                        }
                        if merged.len() > 1 {
                            merged.sort_unstable();
                        }
                        merged
                    };
                    spans.push(SpanFeatures {
                        weight: raw_sum.max(1.0),
                        numbers,
                    });
                } else {
                    spans.push(SpanFeatures::default());
                }
            }
        }
        Self { spans }
    }

    fn get(&self, start: usize, len: usize) -> &SpanFeatures<'a> {
        &self.spans[start * MAX_MERGE + (len - 1)]
    }
}

fn cost(source: &SpanFeatures<'_>, target: &SpanFeatures<'_>, ratio: f64) -> f64 {
    let length = (target.weight / source.weight / ratio).ln().abs();
    // Numbers are anchors, never a reason to drop or rewrite either stream.
    length
        + if source.numbers == target.numbers {
            0.0
        } else {
            2.0
        }
}

pub(super) type Cut = (usize, usize);

/// Monotonic dynamic programming allowing up to three sentences on either side.
/// Unmatched suffixes stay pending instead of being shifted into the next pair.
pub(super) fn align(
    source: &str,
    target: &str,
    context: &[(String, String)],
    include_tail: bool,
) -> Vec<Cut> {
    let mut a = sentences(source);
    let mut b = sentences(target);
    if include_tail {
        if !source.trim().is_empty() && a.last().copied() != Some(source.len()) {
            a.push(source.len());
        }
        if !target.trim().is_empty() && b.last().copied() != Some(target.len()) {
            b.push(target.len());
        }
    }
    if a.is_empty() || b.is_empty() {
        return Vec::new();
    }
    a.insert(0, 0);
    b.insert(0, 0);
    let (n, m) = (a.len() - 1, b.len() - 1);
    let ratio = context
        .last()
        .filter(|(s, t)| !s.trim().is_empty() && !t.trim().is_empty())
        .map_or(1.0, |(s, t)| weight(t) / weight(s))
        .clamp(0.4, 2.5);
    let source_spans = SpanTable::new(source, &a);
    let target_spans = SpanTable::new(target, &b);
    let mut scores = vec![vec![f64::INFINITY; m + 1]; n + 1];
    let mut previous = vec![vec![None; m + 1]; n + 1];
    scores[0][0] = 0.0;
    for i in 0..=n {
        for j in 0..=m {
            if !scores[i][j].is_finite() {
                continue;
            }
            for p in 1..=MAX_MERGE.min(n - i) {
                for q in 1..=MAX_MERGE.min(m - j) {
                    if p > q {
                        let prefix = source_spans.get(i, q);
                        let translated = target_spans.get(j, q);
                        // A short prefix can expand substantially in another
                        // language. Length alone cannot establish that the
                        // extra source sentences have already been translated.
                        // Wait for more output (or the timed coarse fallback)
                        // unless additional numeric anchors justify the merge.
                        if prefix.weight < 4.0
                            && prefix.numbers == translated.numbers
                            && cost(source_spans.get(i, 1), target_spans.get(j, 1), ratio) > 1.4
                        {
                            continue;
                        }
                    }
                    let pair = cost(source_spans.get(i, p), target_spans.get(j, q), ratio);
                    if pair > 1.4 {
                        continue;
                    }
                    let score = scores[i][j] + pair + 0.3 * (p + q - 2) as f64;
                    if score < scores[i + p][j + q] {
                        scores[i + p][j + q] = score;
                        previous[i + p][j + q] = Some((i, j));
                    }
                }
            }
        }
    }
    let mut best = None;
    let mut best_score = f64::INFINITY;
    for (i, row) in scores.iter().enumerate().skip(1) {
        for (j, pair_score) in row.iter().enumerate().skip(1) {
            if i != n && j != m {
                continue;
            }
            // Source lookahead may be untranslated. Leaving it pending must
            // cost less than merging it solely to improve coverage. Preserve
            // the stronger target coverage cost for one-to-many translations.
            let score = pair_score + 0.1 * (n - i) as f64 + 0.75 * (m - j) as f64;
            if score < best_score {
                best_score = score;
                best = Some((i, j));
            }
        }
    }
    let Some((mut i, mut j)) = best else {
        return Vec::new();
    };
    let mut cuts = Vec::new();
    while let Some((p, q)) = previous[i][j] {
        cuts.push((a[i], b[j]));
        i = p;
        j = q;
    }
    cuts.reverse();
    cuts
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn expanded_short_translation_waits_instead_of_consuming_source_lookahead() {
        assert!(align("Yes. Stop.", "はい、そうです。", &[], false).is_empty());
    }
    #[test]
    fn delayed_short_translation_does_not_consume_the_next_source() {
        let source = "Yes. Stop. Good morning.";
        let target = "はい、そうです。止めて。";
        assert_eq!(align(source, target, &[], false), [(11, target.len())]);
    }
    #[test]
    fn numeric_anchors_still_allow_many_sources_to_one_translation() {
        let source = "Go 1. Go 2.";
        let target = "先去1，然后去2。";
        assert_eq!(
            align(source, target, &[], false),
            [(source.len(), target.len())]
        );
    }
    #[test]
    fn unicode_decimals_quotes_and_abbreviations() {
        let text = "Dr. Lee paid 3.14. Next🙂。”";
        let ends = sentences(text);
        assert_eq!(&text[..ends[0]], "Dr. Lee paid 3.14. ");
        assert_eq!(&text[ends[0]..ends[1]], "Next🙂。”");
    }
    #[test]
    fn numbers_keep_one_source_with_three_translated_sentences() {
        let source = "Platform 2.0 started in 2020, with 288 communities and 3487 tasks.";
        let target = "平台2.0于2020年启动。共有288家社区。发布3487项任务。";
        assert!(align(source, "平台2.0于2020年启动。", &[], false).is_empty());
        assert_eq!(
            align(source, target, &[], false),
            [(source.len(), target.len())]
        );
    }
    #[test]
    fn repeated_sentences_have_unambiguous_byte_offsets() {
        let source = "Thank you. Thank you.";
        let target = "谢谢。谢谢。";
        assert_eq!(
            align(source, target, &[], false),
            [(11, 9), (source.len(), target.len())]
        );
    }
    #[test]
    fn delayed_suffix_is_not_consumed() {
        assert_eq!(
            align("Hello. The train leaves at 7.", "你好。", &[], false),
            [(7, 9)]
        );
    }
    #[test]
    fn untranslated_source_lookahead_is_not_swallowed_by_a_long_pair() {
        let prefix =
            "I bought a red umbrella and a blue notebook yesterday but forgot to bring them home. ";
        let source = format!("{prefix}Thank you.");
        let target = "我昨天买了一把红伞和一本蓝色笔记本,但忘了带回家。";
        assert_eq!(
            align(&source, target, &[], false),
            [(prefix.len(), target.len())]
        );
    }

    fn legacy_numbers(text: &str) -> Vec<String> {
        let mut numbers = Vec::new();
        let mut current = String::new();
        for c in text.chars().chain(std::iter::once(' ')) {
            if c.is_ascii_digit() {
                current.push(c);
            } else if !current.is_empty() {
                numbers.push(std::mem::take(&mut current));
            }
        }
        numbers.sort();
        numbers
    }

    fn legacy_cost(source: &str, target: &str, ratio: f64) -> f64 {
        let length = (weight(target) / weight(source) / ratio).ln().abs();
        length
            + if legacy_numbers(source) == legacy_numbers(target) {
                0.0
            } else {
                2.0
            }
    }

    fn legacy_align(
        source: &str,
        target: &str,
        context: &[(String, String)],
        include_tail: bool,
    ) -> Vec<Cut> {
        let mut a = sentences(source);
        let mut b = sentences(target);
        if include_tail {
            if !source.trim().is_empty() && a.last().copied() != Some(source.len()) {
                a.push(source.len());
            }
            if !target.trim().is_empty() && b.last().copied() != Some(target.len()) {
                b.push(target.len());
            }
        }
        if a.is_empty() || b.is_empty() {
            return Vec::new();
        }
        a.insert(0, 0);
        b.insert(0, 0);
        let (n, m) = (a.len() - 1, b.len() - 1);
        let ratio = context
            .last()
            .filter(|(s, t)| !s.trim().is_empty() && !t.trim().is_empty())
            .map_or(1.0, |(s, t)| weight(t) / weight(s))
            .clamp(0.4, 2.5);
        let mut scores = vec![vec![f64::INFINITY; m + 1]; n + 1];
        let mut previous = vec![vec![None; m + 1]; n + 1];
        scores[0][0] = 0.0;
        for i in 0..=n {
            for j in 0..=m {
                if !scores[i][j].is_finite() {
                    continue;
                }
                for p in 1..=3.min(n - i) {
                    for q in 1..=3.min(m - j) {
                        if p > q {
                            let prefix = &source[a[i]..a[i + q]];
                            let translated = &target[b[j]..b[j + q]];
                            if weight(prefix) < 4.0
                                && legacy_numbers(prefix) == legacy_numbers(translated)
                                && legacy_cost(
                                    &source[a[i]..a[i + 1]],
                                    &target[b[j]..b[j + 1]],
                                    ratio,
                                ) > 1.4
                            {
                                continue;
                            }
                        }
                        let pair =
                            legacy_cost(&source[a[i]..a[i + p]], &target[b[j]..b[j + q]], ratio);
                        if pair > 1.4 {
                            continue;
                        }
                        let score = scores[i][j] + pair + 0.3 * (p + q - 2) as f64;
                        if score < scores[i + p][j + q] {
                            scores[i + p][j + q] = score;
                            previous[i + p][j + q] = Some((i, j));
                        }
                    }
                }
            }
        }
        let mut best = None;
        let mut best_score = f64::INFINITY;
        for (i, row) in scores.iter().enumerate().skip(1) {
            for (j, pair_score) in row.iter().enumerate().skip(1) {
                if i != n && j != m {
                    continue;
                }
                let score = pair_score + 0.1 * (n - i) as f64 + 0.75 * (m - j) as f64;
                if score < best_score {
                    best_score = score;
                    best = Some((i, j));
                }
            }
        }
        let Some((mut i, mut j)) = best else {
            return Vec::new();
        };
        let mut cuts = Vec::new();
        while let Some((p, q)) = previous[i][j] {
            cuts.push((a[i], b[j]));
            i = p;
            j = q;
        }
        cuts.reverse();
        cuts
    }

    fn sample_24_sentence_pair(with_tail: bool) -> (String, String) {
        let mut source = String::new();
        let mut target = String::new();
        for idx in 1..=24 {
            let year = 2000 + idx;
            let count = idx * 17;
            source.push_str(&format!(
                "Report {idx} logged {count} events in {year} for station {idx}. "
            ));
            target.push_str(&format!(
                "第{idx}号报告在{year}年为{idx}号站记录了{count}起事件。"
            ));
        }
        if with_tail {
            source.push_str("Final pending note 999 without punctuation");
            target.push_str("最后一条待定记录999没有标点");
        }
        (source, target)
    }

    #[test]
    fn span_table_floors_cjk_and_latin_weights_after_summing() {
        let latin = "a. b. c. ";
        let mut bounds = sentences(latin);
        bounds.insert(0, 0);
        let spans = SpanTable::new(latin, &bounds);
        // Each sentence has raw_weight 0.35 (< 1.0). Summing before flooring
        // produces 1.0, 1.0, and 1.05 rather than 1.0, 2.0, and 3.0.
        assert!((spans.get(0, 1).weight - 1.0).abs() < 1e-12);
        assert!((spans.get(0, 2).weight - 1.0).abs() < 1e-12);
        assert!((spans.get(0, 3).weight - weight(latin)).abs() < 1e-12);

        let mixed = "a. 好. b. ";
        let mut mixed_bounds = sentences(mixed);
        mixed_bounds.insert(0, 0);
        let mixed_spans = SpanTable::new(mixed, &mixed_bounds);
        for start in 0..3 {
            for len in 1..=3 - start {
                let slice = &mixed[mixed_bounds[start]..mixed_bounds[start + len]];
                assert!(
                    (mixed_spans.get(start, len).weight - weight(slice)).abs() < 1e-12,
                    "weight mismatch for span ({start}, {len}): {slice:?}"
                );
            }
        }
    }

    #[test]
    fn parity_for_24_sentence_inputs_and_25th_tail_segment() {
        let context = vec![(
            "Previous report 10 finished cleanly.".to_string(),
            "上一份第10号报告顺利完成。".to_string(),
        )];
        for (with_tail, include_tail) in [(false, false), (true, false), (true, true)] {
            let (source, target) = sample_24_sentence_pair(with_tail);
            let actual = align(&source, &target, &context, include_tail);
            let expected = legacy_align(&source, &target, &context, include_tail);
            assert_eq!(actual, expected);
            assert!(!actual.is_empty());
            if include_tail {
                assert_eq!(actual.last().copied(), Some((source.len(), target.len())));
            }
        }
    }

    #[test]
    fn parity_for_multi_sentence_numeric_merges_and_prefix_guards() {
        let cases = [
            // Multi-sentence numeric merges (2-to-3, 3-to-2, out-of-order, decimals)
            (
                "Item 10 costs 3.14. Bonus 20 arrives soon. Total is 30.",
                "项目10价格为3.14，奖励20很快到达。总计30。",
            ),
            (
                "Step 200 precedes step 100. Check 50 twice: 50 and 50.",
                "第100步在200之后。检查50。再次确认50和50。",
            ),
            // p > q prefix guards (p = 2, q = 1 and p = 3, q = 2)
            ("Ok. Wait. Stop.", "好的，请等一下。"),
            ("Hi. Ok. Wait. Next.", "你好，明白了。请稍等一下。"),
            ("Go 1. Go 2. Go 3.", "先去1，再去2，最后去3。"),
            // Short Latin vs CJK weight flooring during alignment
            ("a. b. c.", "甲。乙。丙。"),
        ];
        for (source, target) in cases {
            for include_tail in [false, true] {
                assert_eq!(
                    align(source, target, &[], include_tail),
                    legacy_align(source, target, &[], include_tail),
                    "parity mismatch for include_tail={include_tail}, source={source:?}"
                );
            }
        }
    }

    #[test]
    fn benchmark_24_sentence_alignment_parity_and_speedup() {
        use std::hint::black_box;
        use std::time::Instant;

        let (source, target) = sample_24_sentence_pair(true);
        let context = vec![(
            "Report 0 logged 10 events in 1999 for station 0.".to_string(),
            "第0号报告在1999年为0号站记录了10起事件。".to_string(),
        )];
        let expected = legacy_align(&source, &target, &context, true);
        let actual = align(&source, &target, &context, true);
        assert_eq!(actual, expected);

        let iterations = if cfg!(debug_assertions) { 10 } else { 200 };
        let t0 = Instant::now();
        for _ in 0..iterations {
            black_box(legacy_align(
                black_box(&source),
                black_box(&target),
                black_box(&context),
                true,
            ));
        }
        let legacy_elapsed = t0.elapsed();

        let t1 = Instant::now();
        for _ in 0..iterations {
            black_box(align(
                black_box(&source),
                black_box(&target),
                black_box(&context),
                true,
            ));
        }
        let optimized_elapsed = t1.elapsed();

        eprintln!(
            "alignment 24+tail benchmark ({iterations} iters): legacy={legacy_elapsed:?} ({:.1} us/iter), optimized={optimized_elapsed:?} ({:.1} us/iter), speedup={:.2}x",
            legacy_elapsed.as_secs_f64() * 1e6 / iterations as f64,
            optimized_elapsed.as_secs_f64() * 1e6 / iterations as f64,
            legacy_elapsed.as_secs_f64() / optimized_elapsed.as_secs_f64().max(1e-9),
        );
    }
}
