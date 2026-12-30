import {
  classifyExplicitRubyLanguage,
  computeSubtitleRubyHint as sharedComputeSubtitleRubyHint,
  isSingleJaLanguageList,
  mayContainJapaneseRuby as sharedMayContainJapaneseRuby,
  shouldReserveRubyLine as sharedShouldReserveRubyLine,
  stitchPrefixRubyAnnotation,
} from "../shared/protocol/ruby.ts";
import type {
  JaRubyScript,
  RubyAnnotateRequestItem,
  RubyAnnotateResponse,
  RubyAnnotation,
  RubyRun,
} from "../shared/protocol/ruby.ts";
import { apiFetch } from "./api.ts";
import type { LanDisplayPrefs, LanRubySnapshot, TranslationStateSnapshot } from "./types.ts";

export { classifyExplicitRubyLanguage, isSingleJaLanguageList, stitchPrefixRubyAnnotation };

const LAN_RUBY_MAX_TEXT_LEN = 1900;
const RUBY_CACHE_LIMIT = 800;
const RUBY_BATCH_SIZE = 28;
const RUBY_FLUSH_DELAY_MS = 65;

export function effectiveRubyEnabled(ruby: LanRubySnapshot, prefs: LanDisplayPrefs): boolean {
  if (!ruby.dictionary_ready) return false;
  if (prefs.rubyEnabled !== null) return prefs.rubyEnabled;
  return Boolean(ruby.enabled && ruby.surface_enabled);
}

export function effectiveRubyScript(ruby: LanRubySnapshot, prefs: LanDisplayPrefs): JaRubyScript {
  return prefs.rubyScript || ruby.script || "hiragana";
}

export function computeLanSubtitleRubyHint(
  source: string | null | undefined,
  translations: ReadonlyArray<{ source_language?: string | null }> | null | undefined,
  translationState: TranslationStateSnapshot | null,
): string | null {
  const speakerSingleJa = isSingleJaLanguageList(translationState?.speaker_recognition_languages);
  const micSingleJa = isSingleJaLanguageList(translationState?.microphone_recognition_languages);
  return sharedComputeSubtitleRubyHint(source, translations, speakerSingleJa, micSingleJa);
}

export function mayContainLanJapaneseRuby(
  text: string,
  script: JaRubyScript,
  language?: string | null,
): boolean {
  if (!text || text.length > LAN_RUBY_MAX_TEXT_LEN) return false;
  return sharedMayContainJapaneseRuby(text, script, language);
}

export function shouldReserveLanRubyLine(
  text: string,
  script: JaRubyScript,
  language?: string | null,
  languageHint?: string | null,
): boolean {
  if (!text || text.length > LAN_RUBY_MAX_TEXT_LEN) return false;
  return sharedShouldReserveRubyLine(text, script, language, languageHint);
}

export function buildRubyCacheKey(
  text: string,
  script: JaRubyScript,
  language?: string | null,
  languageHint?: string | null,
): string {
  return `${script}\u0000${language || ""}\u0000${languageHint || ""}\u0000${text}`;
}

export interface ResolvedRuby {
  runs: RubyRun[] | null;
  reserved: boolean;
}

interface StreamPrevEntry {
  text: string;
  script: JaRubyScript;
  revision: number | null;
  annotation: RubyAnnotation;
}

export class LanRubyEngine {
  private cache = new Map<string, RubyAnnotation>();
  private pending = new Map<string, RubyAnnotateRequestItem>();
  private streamPrev = new Map<string, StreamPrevEntry>();
  private serverRevision: number | null = null;
  private flushTimer: number | null = null;
  private version = 0;
  private listeners = new Set<() => void>();
  private enabledCheck: () => boolean = () => true;

  setEnabledCheck(fn: () => boolean): void {
    this.enabledCheck = fn;
  }

  getVersion(): number {
    return this.version;
  }

  subscribe(listener: () => void): () => void {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  }

  private notify(): void {
    this.version += 1;
    for (const listener of this.listeners) {
      listener();
    }
  }

  clearStreamState(): void {
    this.streamPrev.clear();
  }

  deleteStreamKey(key: string): void {
    this.streamPrev.delete(key);
  }

  deleteStreamPrefix(prefix: string): void {
    for (const key of Array.from(this.streamPrev.keys())) {
      if (key.startsWith(prefix)) {
        this.streamPrev.delete(key);
      }
    }
  }

  resolve(
    text: string,
    enabled: boolean,
    script: JaRubyScript,
    language?: string | null,
    languageHint?: string | null,
    streamKey?: string | null,
  ): ResolvedRuby {
    if (!enabled) return { runs: null, reserved: false };
    const reserved = shouldReserveLanRubyLine(text, script, language, languageHint);
    if (!mayContainLanJapaneseRuby(text, script, language)) {
      return { runs: null, reserved };
    }
    const cacheKey = buildRubyCacheKey(text, script, language, languageHint);
    if (this.cache.has(cacheKey)) {
      const hit = this.cache.get(cacheKey)!;
      this.cache.delete(cacheKey);
      this.cache.set(cacheKey, hit);
      if (streamKey && hit.has_ruby) {
        this.streamPrev.set(streamKey, {
          text,
          script,
          revision: this.serverRevision,
          annotation: hit,
        });
      }
      const runs = hit.has_ruby ? hit.runs : null;
      return {
        runs,
        reserved: Boolean(!runs && reserved),
      };
    }

    if (!this.pending.has(cacheKey)) {
      this.pending.set(cacheKey, {
        text,
        language: language || undefined,
        language_hint: languageHint || undefined,
        script_override: script,
      });
      this.scheduleFlush();
    }

    if (streamKey && this.streamPrev.has(streamKey)) {
      const prev = this.streamPrev.get(streamKey)!;
      if (prev.script === script && prev.revision === this.serverRevision) {
        const stitched = stitchPrefixRubyAnnotation(prev.text, prev.annotation, text);
        if (stitched && stitched.has_ruby) {
          return {
            runs: stitched.runs,
            reserved: false,
          };
        }
      }
    }

    return { runs: null, reserved };
  }

  private scheduleFlush(): void {
    if (this.flushTimer !== null || typeof window === "undefined") return;
    this.flushTimer = window.setTimeout(() => {
      void this.flush();
    }, RUBY_FLUSH_DELAY_MS);
  }

  private async flush(): Promise<void> {
    this.flushTimer = null;
    if (!this.pending.size || !this.enabledCheck()) {
      this.pending.clear();
      return;
    }
    const batchEntries = Array.from(this.pending.entries()).slice(0, RUBY_BATCH_SIZE);
    for (const [k] of batchEntries) {
      this.pending.delete(k);
    }
    try {
      const res = await apiFetch("/api/v1/ruby", {
        method: "POST",
        body: JSON.stringify({ items: batchEntries.map(([, item]) => item) }),
      });
      if (res.ok) {
        const data = (await res.json()) as RubyAnnotateResponse;
        if (data.revision != null && this.serverRevision !== null && this.serverRevision !== data.revision) {
          this.cache.clear();
          this.streamPrev.clear();
        }
        if (data.revision != null) {
          this.serverRevision = data.revision;
        }
        if (data.dictionary_ready && Array.isArray(data.results)) {
          batchEntries.forEach(([cacheKey], idx) => {
            const ann: RubyAnnotation = data.results[idx] || {
              language: null,
              script: null,
              has_ruby: false,
              runs: [],
            };
            if (this.cache.size >= RUBY_CACHE_LIMIT) {
              const oldest = this.cache.keys().next().value;
              if (oldest !== undefined) this.cache.delete(oldest);
            }
            this.cache.set(cacheKey, ann);
          });
          this.notify();
        }
      }
    } catch {
      // Ignore transient network errors
    }
    if (this.pending.size > 0) {
      this.scheduleFlush();
    }
  }
}
