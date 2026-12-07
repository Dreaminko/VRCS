use serde_json::{Value, json};
use whatlang::{Lang, Script};

const MAX_SAMPLE_CHARS: usize = 512;

pub fn has_explicit_language(value: Option<&str>) -> bool {
    let Some(trimmed) = value.map(str::trim).filter(|s| !s.is_empty()) else {
        return false;
    };
    !matches!(
        trimmed.to_ascii_lowercase().as_str(),
        "auto" | "und" | "unknown" | "mul" | "zxx"
    )
}

fn is_kana(ch: char) -> bool {
    matches!(ch, '\u{3040}'..='\u{309F}' | '\u{30A0}'..='\u{30FF}' | '\u{FF66}'..='\u{FF9F}')
}

fn is_hangul(ch: char) -> bool {
    matches!(ch, '\u{AC00}'..='\u{D7AF}' | '\u{1100}'..='\u{11FF}' | '\u{3130}'..='\u{318F}')
}

fn is_han(ch: char) -> bool {
    matches!(ch, '\u{4E00}'..='\u{9FFF}' | '\u{3400}'..='\u{4DBF}')
}

fn has_chinese_marker(s: &str) -> bool {
    s.chars().any(|ch| {
        matches!(
            ch,
            '你' | '们'
                | '們'
                | '这'
                | '這'
                | '谢'
                | '謝'
                | '没'
                | '沒'
                | '吗'
                | '嗎'
                | '呢'
                | '么'
                | '麼'
                | '为'
                | '為'
                | '请'
                | '請'
                | '对'
                | '對'
                | '谁'
                | '誰'
                | '哪'
                | '啥'
                | '咱'
                | '您'
                | '吧'
                | '个'
                | '個'
                | '测'
                | '測'
                | '试'
                | '試'
                | '检'
                | '檢'
                | '繁'
                | '简'
                | '簡'
                | '滤'
                | '濾'
        )
    })
}

fn lang_code(lang: Lang) -> &'static str {
    match lang {
        Lang::Eng => "en",
        Lang::Fra => "fr",
        Lang::Deu => "de",
        Lang::Spa => "es",
        Lang::Ita => "it",
        Lang::Por => "pt",
        Lang::Rus => "ru",
        Lang::Nld => "nl",
        Lang::Pol => "pl",
        Lang::Tur => "tr",
        Lang::Vie => "vi",
        Lang::Tha => "th",
        Lang::Ara => "ar",
        Lang::Ind => "id",
        Lang::Swe => "sv",
        Lang::Ukr => "uk",
        Lang::Ces => "cs",
        Lang::Ron => "ro",
        Lang::Hun => "hu",
        Lang::Fin => "fi",
        Lang::Dan => "da",
        Lang::Nob => "nb",
        Lang::Ell => "el",
        Lang::Heb => "he",
        Lang::Hin => "hi",
        Lang::Cmn => "zh",
        Lang::Jpn => "ja",
        Lang::Kor => "ko",
        other => other.code(),
    }
}

pub fn detect_language(text: &str) -> Option<&'static str> {
    let sampled: String = text.trim().chars().take(MAX_SAMPLE_CHARS).collect();
    if !sampled.chars().any(char::is_alphabetic) {
        return None;
    }

    let mut has_kana = false;
    let mut has_hangul = false;
    let mut han_count = 0usize;
    let mut alpha_count = 0usize;

    for ch in sampled.chars() {
        if is_kana(ch) {
            has_kana = true;
        } else if is_hangul(ch) {
            has_hangul = true;
        } else if is_han(ch) {
            han_count += 1;
        }
        if ch.is_alphabetic() {
            alpha_count += 1;
        }
    }

    let zh_marker = has_chinese_marker(&sampled);
    if has_kana {
        return if has_hangul || zh_marker {
            None
        } else {
            Some("ja")
        };
    }
    if has_hangul {
        return if zh_marker { None } else { Some("ko") };
    }
    if han_count > 0 {
        if zh_marker {
            return Some("zh");
        }
        if han_count >= 5
            && let Some(info) = whatlang::detect(&sampled)
            && info.lang() == Lang::Cmn
        {
            return Some("zh");
        }
        return None;
    }

    let info = whatlang::detect(&sampled)?;
    if info.confidence() < 0.08 {
        return None;
    }
    if info.script() == Script::Latin && sampled.split_whitespace().count() < 2 && alpha_count < 10
    {
        return None;
    }
    Some(lang_code(info.lang()))
}

pub fn attach_detected_language_json(obj: &mut Value, text: &str) {
    let Some(map) = obj.as_object_mut() else {
        return;
    };
    let explicit = map.get("language").and_then(Value::as_str);
    if !has_explicit_language(explicit)
        && let Some(lang) = detect_language(text)
    {
        map.insert("detected_language".into(), json!(lang));
    }
}

pub fn is_traditional_chinese_locale(locale: &str) -> bool {
    let normalized = locale.trim().replace('_', "-").to_ascii_lowercase();
    let mut parts = normalized.split('-').filter(|part| !part.is_empty());
    let Some(base) = parts.next() else {
        return false;
    };
    matches!(base, "zh" | "cmn") && parts.any(|tag| matches!(tag, "hant" | "tw" | "hk" | "mo"))
}

pub fn should_convert_asr_to_traditional(language: Option<&str>, text: &str) -> bool {
    if let Some(lang) = language.filter(|lang| has_explicit_language(Some(lang))) {
        if is_traditional_chinese_locale(lang) {
            return false;
        }
        let normalized = lang.trim().replace('_', "-").to_ascii_lowercase();
        let base = normalized.split('-').next().unwrap_or("");
        return matches!(base, "zh" | "cmn" | "yue");
    }
    detect_language(text) == Some("zh")
}

pub fn to_traditional_chinese_s2t(text: &str) -> String {
    static S2T: std::sync::OnceLock<ferrous_opencc::OpenCC> = std::sync::OnceLock::new();
    let converter = S2T.get_or_init(|| {
        ferrous_opencc::OpenCC::from_config(ferrous_opencc::config::BuiltinConfig::S2t)
            .expect("embedded OpenCC s2t config must load")
    });
    converter.convert(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_cjk_latin_and_skips_ambiguous_inputs() {
        for text in [
            "这是一段用于测试的中文",
            "今天我们准备检查中文过滤功能",
            "這是繁體中文的測試",
            "你好",
            "谢谢",
        ] {
            assert_eq!(detect_language(text), Some("zh"), "{text}");
        }
        for text in [
            "同時通訳ってすごいですね",
            "今日は友達と話しています",
            "大丈夫です",
        ] {
            assert_eq!(detect_language(text), Some("ja"), "{text}");
        }
        assert_eq!(
            detect_language("오늘 친구들과 이야기하고 있어요"),
            Some("ko")
        );
        assert_eq!(detect_language("Thank you very much"), Some("en"));
        assert_eq!(
            detect_language("Ceci est une phrase française pour tester la traduction."),
            Some("fr")
        );
        for text in [
            "東京",
            "漢字",
            "大丈夫",
            "okay",
            "… 123 🙂",
            "",
            "你好こんにちは",
        ] {
            assert_eq!(detect_language(text), None, "{text}");
        }
    }

    #[test]
    fn traditional_chinese_helpers_convert_chinese_and_skip_non_chinese() {
        assert!(is_traditional_chinese_locale("zh-Hant"));
        assert!(is_traditional_chinese_locale("zh_TW"));
        assert!(is_traditional_chinese_locale("cmn-Hant-HK"));
        assert!(!is_traditional_chinese_locale("zh-CN"));
        assert!(!is_traditional_chinese_locale("zh-Hans"));

        assert!(should_convert_asr_to_traditional(Some("zh"), "你好"));
        assert!(should_convert_asr_to_traditional(Some("yue"), "唔该"));
        assert!(!should_convert_asr_to_traditional(Some("zh-Hant"), "你好"));
        assert!(!should_convert_asr_to_traditional(Some("ja"), "漢字"));
        assert!(should_convert_asr_to_traditional(
            None,
            "今天我们测试中文过滤"
        ));
        assert!(!should_convert_asr_to_traditional(None, "東京"));
        assert!(!should_convert_asr_to_traditional(None, "今日はテスト"));

        assert_eq!(to_traditional_chinese_s2t("头发发现"), "頭髮發現");
        assert_eq!(to_traditional_chinese_s2t("汉字转换测试"), "漢字轉換測試");
    }
}
