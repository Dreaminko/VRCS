export type JaRubyScript = "hiragana" | "katakana" | "romaji_hepburn";

export type RubyAnkiExportMode = "off" | "back_only" | "front_and_back";

export interface RubySurfacesSettings {
  desktop: boolean;
  compact: boolean;
  vr_headset: boolean;
  vr_panel: boolean;
  lan_display: boolean;
  anki_export: RubyAnkiExportMode;
}

export interface JaRubyLanguageSettings {
  enabled: boolean;
  script: JaRubyScript;
}

export interface RubyLanguagesSettings {
  ja: JaRubyLanguageSettings;
}

export interface RubySettings {
  enabled: boolean;
  font_scale: number;
  surfaces: RubySurfacesSettings;
  languages: RubyLanguagesSettings;
}

export const DEFAULT_RUBY_SETTINGS: RubySettings = {
  enabled: false,
  font_scale: 0.55,
  surfaces: {
    desktop: true,
    compact: true,
    vr_headset: true,
    vr_panel: true,
    lan_display: true,
    anki_export: "back_only",
  },
  languages: {
    ja: {
      enabled: true,
      script: "hiragana",
    },
  },
};

export function normalizeRubySettings(ruby?: Partial<RubySettings> | null): RubySettings {
  return {
    enabled: ruby?.enabled ?? DEFAULT_RUBY_SETTINGS.enabled,
    font_scale: typeof ruby?.font_scale === "number" && Number.isFinite(ruby.font_scale)
      ? Math.min(0.8, Math.max(0.4, ruby.font_scale))
      : DEFAULT_RUBY_SETTINGS.font_scale,
    surfaces: {
      desktop: ruby?.surfaces?.desktop ?? DEFAULT_RUBY_SETTINGS.surfaces.desktop,
      compact: ruby?.surfaces?.compact ?? DEFAULT_RUBY_SETTINGS.surfaces.compact,
      vr_headset: ruby?.surfaces?.vr_headset ?? DEFAULT_RUBY_SETTINGS.surfaces.vr_headset,
      vr_panel: ruby?.surfaces?.vr_panel ?? DEFAULT_RUBY_SETTINGS.surfaces.vr_panel,
      lan_display: ruby?.surfaces?.lan_display ?? DEFAULT_RUBY_SETTINGS.surfaces.lan_display,
      anki_export: ruby?.surfaces?.anki_export ?? DEFAULT_RUBY_SETTINGS.surfaces.anki_export,
    },
    languages: {
      ja: {
        enabled: ruby?.languages?.ja?.enabled ?? DEFAULT_RUBY_SETTINGS.languages.ja.enabled,
        script: ruby?.languages?.ja?.script ?? DEFAULT_RUBY_SETTINGS.languages.ja.script,
      },
    },
  };
}

export type RubyRun =
  | { k: "plain"; t: string }
  | { k: "ruby"; b: string; r: string };

export interface RubyAnnotation {
  language: string | null;
  script: string | null;
  has_ruby: boolean;
  runs: RubyRun[];
}

export type RubyAssetState = "missing" | "downloading" | "ready" | "error";

export interface RubyAssetStatus {
  id: string;
  language: string;
  state: RubyAssetState;
  downloaded_bytes: number;
  total_bytes: number;
  disk_bytes: number;
  error: string | null;
}

export interface RubyAnnotateRequestItem {
  text: string;
  language?: string | null;
  language_hint?: string | null;
  script_override?: JaRubyScript;
}

export interface RubyAnnotateResponse {
  revision: number;
  dictionary_ready: boolean;
  results: RubyAnnotation[];
}

export interface RubyAssetsListResponse {
  assets: RubyAssetStatus[];
}

const KANJI_OR_ITERATION_RE = /[\u3400-\u4DBF\u4E00-\u9FFF\uF900-\uFAFF々ヶヵ〆]/u;
const JAPANESE_SCRIPT_RE = /[\u3041-\u3096\u309D-\u309E\u30A1-\u30FA\u30FD-\u30FE\u3400-\u4DBF\u4E00-\u9FFF\uF900-\uFAFF々ヶヵ〆]/u;

export function classifyExplicitRubyLanguage(tag?: string | null): "ja" | "other" | null {
  const trimmed = tag?.trim().toLowerCase();
  if (!trimmed || ["auto", "und", "unknown", "mul", "zxx"].includes(trimmed)) {
    return null;
  }
  const base = trimmed.replaceAll("_", "-").split("-")[0] ?? "";
  if (!base) return null;
  return base === "ja" ? "ja" : "other";
}

export function mayContainJapaneseRuby(
  text: string,
  script: JaRubyScript,
  language?: string | null,
): boolean {
  if (!text || !text.trim() || text.length > 4_000) return false;
  if (classifyExplicitRubyLanguage(language) === "other") return false;
  return script === "romaji_hepburn"
    ? JAPANESE_SCRIPT_RE.test(text)
    : KANJI_OR_ITERATION_RE.test(text);
}

/**
 * Determines synchronously on Frame 0 whether a compact caption line should
 * pre-reserve Ruby line-height so async furigana arrival never triggers reflow.
 */
export function shouldReserveRubyLine(
  text: string,
  script: JaRubyScript,
  language?: string | null,
  languageHint?: string | null,
): boolean {
  if (!text || !text.trim() || text.length > 4_000) return false;
  const explicit = classifyExplicitRubyLanguage(language);
  if (explicit === "other") return false;
  if (explicit === "ja") return true;
  if (mayContainJapaneseRuby(text, script, language)) return true;
  if (languageHint === "ja" && JAPANESE_SCRIPT_RE.test(text)) return true;
  return false;
}

/**
 * Preserves already-resolved prefix Ruby runs while streaming text grows or
 * undergoes minor trailing ASR revision, appending the new unannotated tail as plain text.
 */
export function stitchPrefixRubyAnnotation(
  _prevText: string,
  prevAnnotation: RubyAnnotation,
  nextText: string,
): RubyAnnotation | null {
  if (!prevAnnotation.has_ruby || !nextText) return null;

  const stitched: RubyRun[] = [];
  let pos = 0;
  let keptRuby = false;

  for (const run of prevAnnotation.runs) {
    if (pos >= nextText.length) break;
    if (run.k === "ruby") {
      if (nextText.startsWith(run.b, pos)) {
        stitched.push(run);
        pos += run.b.length;
        keptRuby = true;
      } else {
        break;
      }
    } else if (nextText.startsWith(run.t, pos)) {
      stitched.push(run);
      pos += run.t.length;
    } else {
      let common = 0;
      const maxCommon = Math.min(run.t.length, nextText.length - pos);
      while (common < maxCommon && run.t.charCodeAt(common) === nextText.charCodeAt(pos + common)) {
        common += 1;
      }
      // Avoid splitting a UTF-16 surrogate pair in the middle.
      if (common > 0) {
        const prevCode = run.t.charCodeAt(common - 1);
        if (prevCode >= 0xd800 && prevCode <= 0xdbff) {
          common -= 1;
        }
      }
      if (common > 0) {
        stitched.push({ k: "plain", t: run.t.slice(0, common) });
        pos += common;
      }
      break;
    }
  }

  if (!keptRuby) return null;

  if (pos < nextText.length) {
    const tail = nextText.slice(pos);
    const last = stitched[stitched.length - 1];
    if (last && last.k === "plain") {
      stitched[stitched.length - 1] = { k: "plain", t: last.t + tail };
    } else {
      stitched.push({ k: "plain", t: tail });
    }
  }

  return {
    language: prevAnnotation.language,
    script: prevAnnotation.script,
    has_ruby: true,
    runs: stitched,
  };
}

export function isSingleJaLanguageList(languages?: readonly string[] | null): boolean {
  if (!languages || languages.length !== 1) return false;
  const tag = languages[0]?.trim().toLowerCase().replaceAll("_", "-") ?? "";
  return tag === "ja" || tag.startsWith("ja-");
}

export function computeSubtitleRubyHint(
  source: string | null | undefined,
  translations: ReadonlyArray<{ source_language?: string | null }> | null | undefined,
  speakerChannelSingleJa: boolean,
  microphoneChannelSingleJa: boolean,
): string | null {
  if (translations && translations.length > 0) {
    const explicitSources = translations
      .map((item) => classifyExplicitRubyLanguage(item.source_language))
      .filter((item): item is "ja" | "other" => item !== null);
    if (explicitSources.length > 0) {
      return explicitSources.every((item) => item === "ja") ? "ja" : null;
    }
  }
  if (source === "microphone") {
    return microphoneChannelSingleJa ? "ja" : null;
  }
  if (!source || source === "speaker") {
    return speakerChannelSingleJa ? "ja" : null;
  }
  return null;
}

