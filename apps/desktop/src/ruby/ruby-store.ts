import { useEffect, useRef, useState } from "react";

import { request } from "../core-client/transport.ts";
import { registerCoreResetCallback } from "../core-client/startup-api.ts";
import { createExternalStore, useStoreValue } from "../shared/external-store.ts";
import {
  computeSubtitleRubyHint,
  DEFAULT_RUBY_SETTINGS,
  isSingleJaLanguageList,
  mayContainJapaneseRuby,
  normalizeRubySettings,
  shouldReserveRubyLine,
  stitchPrefixRubyAnnotation,
  type JaRubyScript,
  type RubyAnnotateRequestItem,
  type RubyAnnotation,
  type RubySettings,
} from "../shared/protocol/ruby.ts";
import { annotateRubyBatch } from "./ruby-api.ts";

export { mayContainJapaneseRuby, shouldReserveRubyLine, stitchPrefixRubyAnnotation };

export const MAX_RUBY_CACHE_ENTRIES = 1_024;
export const HIDDEN_RUBY_CACHE_ENTRIES = 256;
const MAX_BATCH_SIZE = 64;
const BATCH_WINDOW_MS = 8;
const STREAMING_THROTTLE_MS = 80;

const configStore = createExternalStore<RubySettings>(DEFAULT_RUBY_SETTINGS);
const cacheEpochStore = createExternalStore<number>(0);
let speakerChannelSingleJa = false;
let microphoneChannelSingleJa = false;
let serverRevision: number | null = null;
let dictionaryReady = false;
let standaloneFetchStarted = false;

const annotationCache = new Map<string, RubyAnnotation>();

interface PendingEntry {
  item: RubyAnnotateRequestItem;
  ignoreEnabledGate: boolean;
  resolvers: Array<(value: RubyAnnotation | null) => void>;
}

const pendingBatch = new Map<string, PendingEntry>();
let batchTimer: ReturnType<typeof setTimeout> | null = null;

function applyRootScaleVariable(scale: number) {
  if (typeof document !== "undefined") {
    document.documentElement?.style?.setProperty("--vrcs-ruby-scale", String(scale));
  }
}

function notifyCacheListeners() {
  cacheEpochStore.update((epoch) => epoch + 1);
}

export function syncRubyConfig(
  ruby?: Partial<RubySettings> | null,
  asr?: { speaker_languages?: readonly string[]; microphone_languages?: readonly string[] } | null,
) {
  standaloneFetchStarted = true;
  const currentConfig = configStore.get();
  const next = normalizeRubySettings(ruby);
  const nextSpeakerJa = isSingleJaLanguageList(asr?.speaker_languages);
  const nextMicJa = isSingleJaLanguageList(asr?.microphone_languages);
  const scriptChanged = next.languages.ja.script !== currentConfig.languages.ja.script;
  const enabledChanged = next.enabled !== currentConfig.enabled
    || next.languages.ja.enabled !== currentConfig.languages.ja.enabled;
  const same = !scriptChanged
    && !enabledChanged
    && nextSpeakerJa === speakerChannelSingleJa
    && nextMicJa === microphoneChannelSingleJa
    && next.font_scale === currentConfig.font_scale
    && next.surfaces.desktop === currentConfig.surfaces.desktop
    && next.surfaces.compact === currentConfig.surfaces.compact
    && next.surfaces.vr_headset === currentConfig.surfaces.vr_headset
    && next.surfaces.vr_panel === currentConfig.surfaces.vr_panel
    && next.surfaces.anki_export === currentConfig.surfaces.anki_export;

  speakerChannelSingleJa = nextSpeakerJa;
  microphoneChannelSingleJa = nextMicJa;
  applyRootScaleVariable(next.font_scale);

  const rubyDisabled = !next.enabled || !next.languages.ja.enabled;
  if (scriptChanged || (rubyDisabled && annotationCache.size > 0)) {
    annotationCache.clear();
    if (scriptChanged) {
      notifyCacheListeners();
    }
  }
  if (!same) {
    configStore.publish(next);
  }
}

export function ensureStandaloneRubyConfigLoaded() {
  if (standaloneFetchStarted) return;
  standaloneFetchStarted = true;
  void request<{
    ruby?: Partial<RubySettings>;
    asr?: { speaker_languages?: string[]; microphone_languages?: string[] };
  }>("/api/settings")
    .then((settings) => {
      syncRubyConfig(settings.ruby, settings.asr);
    })
    .catch(() => {
      standaloneFetchStarted = false;
    });
}

export function pruneRubyAnnotationCache(maxEntries = HIDDEN_RUBY_CACHE_ENTRIES) {
  const limit = Math.max(0, maxEntries);
  while (annotationCache.size > limit) {
    const oldest = annotationCache.keys().next().value;
    if (oldest === undefined) break;
    annotationCache.delete(oldest);
  }
}

export function getRubyAnnotationCacheSize(): number {
  return annotationCache.size;
}

export function invalidateRubyAnnotationCache() {
  annotationCache.clear();
  notifyCacheListeners();
}

export function resetRubyStore() {
  annotationCache.clear();
  pendingBatch.clear();
  if (batchTimer !== null) {
    clearTimeout(batchTimer);
    batchTimer = null;
  }
  serverRevision = null;
  dictionaryReady = false;
  standaloneFetchStarted = false;
  notifyCacheListeners();
}

registerCoreResetCallback(resetRubyStore);

export function getRubyConfigSnapshot(): RubySettings {
  return configStore.get();
}

export function resolveSubtitleRubyHint(
  source?: string | null,
  translations?: ReadonlyArray<{ source_language?: string | null }> | null,
): string | null {
  return computeSubtitleRubyHint(
    source,
    translations,
    speakerChannelSingleJa,
    microphoneChannelSingleJa,
  );
}

export function useRubyConfig(): RubySettings {
  return useStoreValue(configStore);
}

function buildCacheKey(
  text: string,
  script: JaRubyScript,
  language?: string | null,
  languageHint?: string | null,
): string {
  return `${script}\u0000${language ?? ""}\u0000${languageHint ?? ""}\u0000${text}`;
}

function getCachedAnnotation(key: string): RubyAnnotation | undefined {
  const hit = annotationCache.get(key);
  if (hit !== undefined) {
    annotationCache.delete(key);
    annotationCache.set(key, hit);
  }
  return hit;
}

function setCachedAnnotation(key: string, value: RubyAnnotation) {
  if (annotationCache.has(key)) {
    annotationCache.delete(key);
  } else if (annotationCache.size >= MAX_RUBY_CACHE_ENTRIES) {
    const oldest = annotationCache.keys().next().value;
    if (oldest !== undefined) annotationCache.delete(oldest);
  }
  annotationCache.set(key, value);
}

function scheduleBatchFlush() {
  if (batchTimer !== null) return;
  batchTimer = setTimeout(() => {
    batchTimer = null;
    void flushPendingBatch();
  }, BATCH_WINDOW_MS);
}

async function flushPendingBatch() {
  if (pendingBatch.size === 0) return;
  const entries = [...pendingBatch.entries()];
  pendingBatch.clear();

  const normalEntries = entries.filter(([, e]) => !e.ignoreEnabledGate);
  const previewEntries = entries.filter(([, e]) => e.ignoreEnabledGate);

  await Promise.all([
    dispatchChunks(normalEntries, false),
    dispatchChunks(previewEntries, true),
  ]);
}

async function dispatchChunks(
  entries: Array<[string, PendingEntry]>,
  ignoreEnabledGate: boolean,
) {
  for (let offset = 0; offset < entries.length; offset += MAX_BATCH_SIZE) {
    const slice = entries.slice(offset, offset + MAX_BATCH_SIZE);
    try {
      const response = await annotateRubyBatch(
        slice.map(([, entry]) => entry.item),
        { ignoreEnabledGate },
      );
      const prevReady = dictionaryReady;
      const prevRevision = serverRevision;
      dictionaryReady = response.dictionary_ready;
      serverRevision = response.revision;

      if ((prevRevision !== null && prevRevision !== response.revision) || (!prevReady && response.dictionary_ready)) {
        annotationCache.clear();
      }

      for (let i = 0; i < slice.length; i += 1) {
        const [cacheKey, entry] = slice[i]!;
        const annotation = response.results[i] ?? null;
        if (annotation && response.dictionary_ready) {
          setCachedAnnotation(cacheKey, annotation);
        }
        for (const resolve of entry.resolvers) resolve(annotation);
      }

      if ((prevRevision !== null && prevRevision !== response.revision) || (!prevReady && response.dictionary_ready)) {
        notifyCacheListeners();
      }
    } catch {
      for (const [, entry] of slice) {
        for (const resolve of entry.resolvers) resolve(null);
      }
    }
  }
}

export function requestRubyAnnotation(
  cacheKey: string,
  item: RubyAnnotateRequestItem,
  ignoreEnabledGate: boolean,
): Promise<RubyAnnotation | null> {
  const cached = getCachedAnnotation(cacheKey);
  if (cached) return Promise.resolve(cached);

  return new Promise<RubyAnnotation | null>((resolve) => {
    const queueKey = `${ignoreEnabledGate ? "1" : "0"}:${cacheKey}`;
    const existing = pendingBatch.get(queueKey);
    if (existing) {
      existing.resolvers.push(resolve);
      return;
    }
    pendingBatch.set(queueKey, {
      item,
      ignoreEnabledGate,
      resolvers: [resolve],
    });
    scheduleBatchFlush();
  });
}

export function useRubyAnnotation({
  text,
  language,
  languageHint,
  enabled,
  script,
  streaming = false,
  ignoreEnabledGate = false,
}: {
  text: string;
  language?: string | null;
  languageHint?: string | null;
  enabled: boolean;
  script: JaRubyScript;
  streaming?: boolean;
  ignoreEnabledGate?: boolean;
}): RubyAnnotation | null {
  const epoch = useStoreValue(cacheEpochStore);
  const effectiveHint = languageHint ?? null;
  const eligible = enabled && mayContainJapaneseRuby(text, script, language);
  const cacheKey = eligible ? buildCacheKey(text, script, language, effectiveHint) : "";
  const cached = cacheKey ? getCachedAnnotation(cacheKey) ?? null : null;
  const [fetched, setFetched] = useState<{
    key: string;
    text: string;
    script: JaRubyScript;
    epoch: number;
    value: RubyAnnotation | null;
  } | null>(null);
  const lastGoodRef = useRef<{
    text: string;
    script: JaRubyScript;
    epoch: number;
    value: RubyAnnotation;
  } | null>(null);
  const seqRef = useRef(0);
  const throttleRef = useRef<{
    lastDispatchedAt: number;
    timer: ReturnType<typeof setTimeout> | null;
    latestTask: (() => void) | null;
  }>({ lastDispatchedAt: 0, timer: null, latestTask: null });

  useEffect(() => () => {
    const st = throttleRef.current;
    if (st.timer !== null) {
      clearTimeout(st.timer);
      st.timer = null;
    }
    st.latestTask = null;
    seqRef.current += 1;
  }, []);

  useEffect(() => {
    const st = throttleRef.current;
    if (!eligible || !cacheKey || cached) {
      if (st.timer !== null) {
        clearTimeout(st.timer);
        st.timer = null;
      }
      st.latestTask = null;
      return;
    }

    const dispatch = () => {
      const reqSeq = ++seqRef.current;
      void requestRubyAnnotation(
        cacheKey,
        {
          text,
          language: language ?? undefined,
          language_hint: effectiveHint ?? undefined,
          script_override: ignoreEnabledGate ? script : undefined,
        },
        ignoreEnabledGate,
      ).then((value) => {
        if (seqRef.current === reqSeq) {
          setFetched({ key: cacheKey, text, script, epoch, value });
        }
      });
    };

    if (!streaming) {
      if (st.timer !== null) {
        clearTimeout(st.timer);
        st.timer = null;
      }
      st.latestTask = null;
      st.lastDispatchedAt = Date.now();
      dispatch();
      return;
    }

    const now = Date.now();
    const elapsed = now - st.lastDispatchedAt;
    if (elapsed >= STREAMING_THROTTLE_MS && st.timer === null) {
      st.lastDispatchedAt = now;
      dispatch();
    } else {
      st.latestTask = () => {
        st.timer = null;
        st.lastDispatchedAt = Date.now();
        dispatch();
      };
      if (st.timer === null) {
        const waitMs = Math.max(0, STREAMING_THROTTLE_MS - elapsed);
        st.timer = setTimeout(() => {
          const task = st.latestTask;
          st.latestTask = null;
          task?.();
        }, waitMs);
      }
    }
  }, [cacheKey, cached, effectiveHint, eligible, epoch, ignoreEnabledGate, language, script, streaming, text]);

  if (!eligible) {
    lastGoodRef.current = null;
    return null;
  }

  const exact = cached
    ?? (fetched && fetched.key === cacheKey && fetched.epoch === epoch ? fetched.value : undefined);

  if (exact !== undefined) {
    if (exact?.has_ruby) {
      lastGoodRef.current = { text, script, epoch, value: exact };
    }
    return exact;
  }

  const prev = lastGoodRef.current;
  if (prev && prev.script === script && prev.epoch === epoch) {
    return stitchPrefixRubyAnnotation(prev.text, prev.value, text);
  }
  return null;
}
