import type { TFunction } from "i18next";

import type {
  CaptureStateSnapshot,
  ChatboxStateSnapshot,
  ChatDraftState,
  ConnectionStatus,
  HostConfig,
  LanDisplayPrefs,
  LanSubtitle,
  PartialSubtitleEntry,
  SpeakerInfo,
  TranslationDraftState,
  TranslationStateSnapshot,
  TranslationTargetConfig,
  VisibleTranslation,
} from "./types.ts";
import {
  languageSearchText,
  localizedLanguageName,
  translationLanguage,
} from "../shared/lib/language-catalog.ts";
import { computeLanSubtitleRubyHint } from "./ruby.ts";

export function langLabel(code: string, locale = "en-US"): string {
  return localizedLanguageName(code, locale);
}

export function langSearchText(code: string, locale = "en-US"): string {
  const trimmed = code.trim();
  if (!trimmed) return "";
  const language = translationLanguage(trimmed);
  if (language) return languageSearchText(language, locale);
  const localized = localizedLanguageName(trimmed, locale);
  const english = localizedLanguageName(trimmed, "en-US");
  return english !== localized ? `${localized} ${english} ${trimmed}` : `${localized} ${trimmed}`;
}

export function contentLanguageTag(code?: string | null): string {
  if (!code) return "";
  const trimmed = String(code).trim();
  if (!trimmed || ["auto", "und", "unknown"].includes(trimmed.toLowerCase())) return "";
  return trimmed.replaceAll("_", "-");
}

export function isSourceLocallyVisible(
  source: string | null | undefined,
  hostConfig: HostConfig,
  prefs: LanDisplayPrefs,
): boolean {
  if (source === "world") return true;
  if (source === "microphone") return hostConfig.include_microphone && prefs.showMic;
  if (source === "chatbox" || source === "vrchat_chatbox") {
    return hostConfig.include_chatbox && prefs.showChatbox;
  }
  return hostConfig.include_speaker && prefs.showSpeaker;
}

export function collectActiveTargetLanguages(
  translationState: TranslationStateSnapshot | null,
  subtitles: readonly LanSubtitle[],
): string[] {
  const langs = new Set<string>();
  if (translationState) {
    (translationState.speaker_targets || []).forEach((x) => {
      if (x.target_language) langs.add(x.target_language);
    });
    (translationState.microphone_targets || []).forEach((x) => {
      if (x.target_language) langs.add(x.target_language);
    });
  }
  subtitles.forEach((s) => {
    (s.translations || []).forEach((tr) => {
      if (tr.target_language) langs.add(tr.target_language);
    });
  });
  return Array.from(langs);
}

export function hasActiveFilterCustomization(
  langs: readonly string[],
  hostConfig: HostConfig,
  prefs: LanDisplayPrefs,
): boolean {
  const hiddenSpk = hostConfig.include_speaker && !prefs.showSpeaker;
  const hiddenMic = hostConfig.include_microphone && !prefs.showMic;
  const hiddenChat = hostConfig.include_chatbox && !prefs.showChatbox;
  const langFiltered = langs.length > 1 && prefs.targetFilter !== "all";
  return hiddenSpk || hiddenMic || hiddenChat || langFiltered;
}

export function currentPresetLabel(
  translationState: TranslationStateSnapshot | null,
  t: TFunction,
): string {
  if (!translationState) return t("lanDisplay.globalPreset");
  const ls = translationState.language_session;
  const base = ls && ls.kind === "preset" && ls.preset_name
    ? ls.preset_name
    : t("lanDisplay.globalPreset");
  if (translationState.translation_mode === "manual") {
    return `${base} · ${t("lanDisplay.tModeManual")}`;
  }
  if (translationState.translation_mode === "disabled") {
    return `${base} · ${t("lanDisplay.tModeOff")}`;
  }
  return base;
}

export function resolveTopStatusPill(
  connection: ConnectionStatus,
  captureState: CaptureStateSnapshot,
  t: TFunction,
): { cls: string; text: string } {
  if (connection === "disconnected") {
    return { cls: "disconnected", text: t("lanDisplay.disconnected") };
  }
  if (connection === "connecting") {
    return { cls: "connecting", text: t("lanDisplay.connecting") };
  }
  if (captureState.microphone_capture_state === "paused_vrchat_muted") {
    return { cls: "muted", text: t("lanDisplay.statusMicMuted") };
  }
  if (captureState.capture_running) {
    return { cls: "capturing", text: t("lanDisplay.statusCapturing") };
  }
  return { cls: "standby", text: t("lanDisplay.statusStandby") };
}

export function subtitleKey(sub: LanSubtitle, fallbackIdx: number): string {
  return sub.id != null ? `sub-${sub.id}` : `local-${sub.created_at || fallbackIdx}`;
}

export function formatTime(iso?: string | null): string {
  if (!iso) return "";
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return "";
  return `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
}

function isAudioTrackSpeaker(spk?: SpeakerInfo | null): boolean {
  return Boolean(spk && typeof spk.id === "string" && spk.id.startsWith("track:"));
}

export function speakerDisplayInfo(
  item: { source?: string | null; speaker?: SpeakerInfo | null },
  chatboxState: ChatboxStateSnapshot | null,
  t: TFunction,
): { name: string; extra: string } {
  const src = item.source || "speaker";
  const spk = item.speaker;
  if (src === "microphone" || src === "chatbox") {
    const myName = (chatboxState && chatboxState.player_name) || t("lanDisplay.me");
    return { name: myName, extra: "" };
  }
  if (src === "vrchat_chatbox") {
    const name = (spk && spk.display_name)
      || (spk && typeof spk.index === "number"
        ? `${t("lanDisplay.speakerFallback")} ${spk.index + 1}`
        : "VRChat Chatbox");
    return { name, extra: "" };
  }
  if (spk && spk.display_name) {
    return { name: spk.display_name, extra: "" };
  }
  if (spk && typeof spk.index === "number") {
    const prefix = isAudioTrackSpeaker(spk)
      ? t("lanDisplay.trackFallback")
      : t("lanDisplay.speakerFallback");
    return { name: t("lanDisplay.srcSpeaker"), extra: `${prefix} ${spk.index + 1}` };
  }
  return { name: t("lanDisplay.srcSpeaker"), extra: "" };
}

export function collectSubtitleTranslations(
  sub: LanSubtitle,
  includeStreaming: boolean,
  hostConfig: HostConfig,
  prefs: LanDisplayPrefs,
  translationPartials: ReadonlyMap<number, ReadonlyMap<string, string>>,
): VisibleTranslation[] {
  const rawList = Array.isArray(sub.translations) ? sub.translations : [];
  const completed = rawList.filter((tr) => {
    if (!tr.source_group || !Array.isArray(tr.source_group.subtitle_ids) || !tr.source_group.subtitle_ids.length) {
      return true;
    }
    return tr.source_group.subtitle_ids[tr.source_group.subtitle_ids.length - 1] === sub.id;
  });

  const streamMap = includeStreaming
    && prefs.showPartials
    && hostConfig.show_translation_partials
    && sub.id != null
    ? translationPartials.get(sub.id)
    : null;

  const merged: VisibleTranslation[] = [];
  const streamingLangs = new Set<string>();
  if (streamMap) {
    for (const [lang, partialText] of streamMap.entries()) {
      streamingLangs.add(lang);
      merged.push({
        target_language: lang,
        text: partialText,
        streaming: true,
        groupCount: 0,
      });
    }
  }
  for (const tr of completed) {
    if (!streamingLangs.has(tr.target_language)) {
      merged.push({
        target_language: tr.target_language,
        text: tr.text,
        streaming: false,
        groupCount: tr.source_group && Array.isArray(tr.source_group.subtitle_ids)
          ? tr.source_group.subtitle_ids.length
          : 0,
      });
    }
  }

  return prefs.targetFilter === "all"
    ? merged
    : merged.filter((tr) => tr.target_language === prefs.targetFilter);
}

export function buildCopyPayloadForSubtitle(
  sub: LanSubtitle,
  hostConfig: HostConfig,
  prefs: LanDisplayPrefs,
  translationPartials: ReadonlyMap<number, ReadonlyMap<string, string>>,
): string {
  const visibleTrans = collectSubtitleTranslations(sub, false, hostConfig, prefs, translationPartials);
  const transText = visibleTrans.map((tr) => tr.text).filter(Boolean).join("\n");
  if (prefs.displayMode === "translation_only") {
    return transText || sub.text || "";
  }
  if (prefs.displayMode === "original_first") {
    return transText ? `${sub.text}\n${transText}` : (sub.text || "");
  }
  return transText ? `${transText}\n${sub.text}` : (sub.text || "");
}

export function finalizedUtteranceKeys(subtitles: readonly LanSubtitle[]): Set<string> {
  const keys = new Set<string>();
  for (const s of subtitles) {
    if (s.utterance_id) {
      keys.add(`${s.source || "speaker"}:${s.utterance_id}`);
    }
  }
  return keys;
}

export function getVisiblePartials(
  partials: ReadonlyMap<string, PartialSubtitleEntry>,
  subtitles: readonly LanSubtitle[],
  hostConfig: HostConfig,
  prefs: LanDisplayPrefs,
): PartialSubtitleEntry[] {
  if (!prefs.showPartials || !hostConfig.show_partials) return [];
  const doneKeys = finalizedUtteranceKeys(subtitles);
  return Array.from(partials.values()).filter((p) => {
    const src = p.source || "speaker";
    if (!isSourceLocallyVisible(src, hostConfig, prefs)) return false;
    const uid = p.source_utterance_id || p.utterance_id;
    if (uid && doneKeys.has(`${src}:${uid}`)) return false;
    return Boolean((p.text && p.text.trim()) || (p.translation && p.translation.trim()));
  });
}

export function preferredMicTarget(
  translationState: TranslationStateSnapshot | null,
  chatDraft: ChatDraftState,
): string {
  const micFirst = translationState
    && Array.isArray(translationState.microphone_targets)
    && translationState.microphone_targets[0]
    ? translationState.microphone_targets[0].target_language
    : null;
  return micFirst || chatDraft.customTargetLanguage || "en";
}

export function effectiveChatTarget(
  translationState: TranslationStateSnapshot | null,
  chatDraft: ChatDraftState,
): string {
  return chatDraft.followTranslationSettings
    ? preferredMicTarget(translationState, chatDraft)
    : (chatDraft.customTargetLanguage || preferredMicTarget(translationState, chatDraft));
}

export function isChatTranslationFresh(
  translationState: TranslationStateSnapshot | null,
  chatDraft: ChatDraftState,
): boolean {
  if (!chatDraft.translation.trim() || !chatDraft.translationBasis) return false;
  return chatDraft.translationBasis.original === chatDraft.original
    && chatDraft.translationBasis.targetLanguage === effectiveChatTarget(translationState, chatDraft);
}

export function isChatTranslationStale(
  translationState: TranslationStateSnapshot | null,
  chatDraft: ChatDraftState,
): boolean {
  return chatDraft.sendMode !== "original"
    && Boolean(chatDraft.translation.trim())
    && !isChatTranslationFresh(translationState, chatDraft);
}

export interface ComposerSendState {
  oscEnabled: boolean;
  unitextEnabled: boolean;
  outputEnabled: boolean;
  bothOutputs: boolean;
  muted: boolean;
  usesTranslation: boolean;
  fresh: boolean;
  translationPending: boolean;
  preview: ChatDraftState["preview"];
  previewLimit: number | null | undefined;
  previewBlocked: boolean;
  canSend: boolean;
}

export function computeComposerSendState(
  chatboxState: ChatboxStateSnapshot | null,
  translationState: TranslationStateSnapshot | null,
  chatDraft: ChatDraftState,
): ComposerSendState {
  const cs = chatboxState || {};
  const oscEnabled = Boolean(cs.osc_enabled);
  const unitextEnabled = Boolean(cs.unitext_feature_enabled && cs.unitext_enabled);
  const outputEnabled = oscEnabled || unitextEnabled;
  const bothOutputs = oscEnabled && unitextEnabled;
  const muted = Boolean(cs.vrchat_mute_status && cs.vrchat_mute_status.muted);
  const usesTranslation = chatDraft.sendMode !== "original";
  const fresh = isChatTranslationFresh(translationState, chatDraft);
  const translationPending = usesTranslation && !fresh;
  const preview = chatDraft.preview;
  const previewLimit = preview ? preview.limit : 144;
  const previewBlocked = Boolean(!translationPending && preview && preview.over_limit && !preview.sendable);
  const canSend = outputEnabled
    && chatDraft.busyStage === null
    && Boolean(chatDraft.original.trim())
    && (translationPending || !preview || Boolean(preview.sendable));

  return {
    oscEnabled,
    unitextEnabled,
    outputEnabled,
    bothOutputs,
    muted,
    usesTranslation,
    fresh,
    translationPending,
    preview,
    previewLimit,
    previewBlocked,
    canSend,
  };
}

export interface CompactGroupItem {
  key: string;
  source: string;
  speakerLabel: string;
  origText: string;
  origLang: string | null;
  origHint: string | null;
  origStreaming: boolean;
  translations: VisibleTranslation[];
  isTranslating: boolean;
  hasFailed: boolean;
}

export function buildCompactGroups(params: {
  subtitles: readonly LanSubtitle[];
  partials: ReadonlyMap<string, PartialSubtitleEntry>;
  hostConfig: HostConfig;
  prefs: LanDisplayPrefs;
  translationState: TranslationStateSnapshot | null;
  chatboxState: ChatboxStateSnapshot | null;
  translationPartials: ReadonlyMap<number, ReadonlyMap<string, string>>;
  translatingIds: ReadonlySet<number>;
  failedTranslations: ReadonlyMap<number, ReadonlySet<string>>;
  t: TFunction;
}): CompactGroupItem[] {
  const {
    subtitles,
    partials,
    hostConfig,
    prefs,
    translationState,
    chatboxState,
    translationPartials,
    translatingIds,
    failedTranslations,
    t,
  } = params;
  const isScroll = prefs.compactScrollMode === "scroll";
  const limit = isScroll ? 35 : 10;
  const candidates = subtitles
    .filter((s) => s.source !== "world" && isSourceLocallyVisible(s.source || "speaker", hostConfig, prefs))
    .slice(-limit);
  const groups: CompactGroupItem[] = [];

  for (const sub of candidates) {
    const src = sub.source || "speaker";
    const info = speakerDisplayInfo(sub, chatboxState, t);
    const speakerLabel = info.extra ? `${info.name} · ${info.extra}` : info.name;
    const origLang = sub.language || sub.detected_language || null;
    const origHint = computeLanSubtitleRubyHint(src, sub.translations, translationState);
    const translations = collectSubtitleTranslations(sub, true, hostConfig, prefs, translationPartials);
    const isTranslating = sub.id != null && translatingIds.has(sub.id);
    const failedSet = sub.id != null ? failedTranslations.get(sub.id) : undefined;
    const hasFailed = Boolean(failedSet && failedSet.size > 0);
    const origText = String(sub.text || "").trimEnd();
    if (!origText && !translations.length) continue;
    groups.push({
      key: sub.id != null ? `sub:${sub.id}` : `local:${sub.created_at}`,
      source: src,
      speakerLabel,
      origText,
      origLang,
      origHint,
      origStreaming: false,
      translations,
      isTranslating,
      hasFailed,
    });
  }

  const visiblePartials = getVisiblePartials(partials, subtitles, hostConfig, prefs);
  const filterLang = prefs.targetFilter;
  for (const p of visiblePartials) {
    const src = p.source || "speaker";
    const info = speakerDisplayInfo(p, chatboxState, t);
    const speakerLabel = info.extra ? `${info.name} · ${info.extra}` : info.name;
    const origText = String(p.text || "").trimEnd();
    const transText = String(p.translation || "").trimEnd();
    const translations: VisibleTranslation[] = transText
      && (filterLang === "all" || !p.target_language || p.target_language === filterLang)
      ? [{ target_language: p.target_language || "", text: transText, streaming: true, groupCount: 0 }]
      : [];
    if (!origText && !translations.length) continue;
    groups.push({
      key: `partial:${src}:${p.utterance_id}`,
      source: src,
      speakerLabel,
      origText,
      origLang: p.language,
      origHint: computeLanSubtitleRubyHint(src, null, translationState),
      origStreaming: true,
      translations,
      isTranslating: false,
      hasFailed: false,
    });
  }

  return groups;
}

export function buildInitialTransDraft(ts: TranslationStateSnapshot): TranslationDraftState {
  return {
    translation_mode: ts.translation_mode || "automatic",
    speaker_targets: JSON.parse(JSON.stringify(ts.speaker_targets || [])),
    microphone_targets: JSON.parse(JSON.stringify(ts.microphone_targets || [])),
    osc_enabled: Boolean(ts.osc?.enabled),
    osc_preserve_original: Boolean(ts.osc?.preserve_original_text),
    unitext_enabled: Boolean(ts.unitext?.enabled),
    new_preset_name: "",
  };
}

function normalizeTargetForCompare(target: TranslationTargetConfig): Record<string, unknown> {
  const modelByProfile = target.model_by_profile
    ? Object.fromEntries(
        Object.entries(target.model_by_profile).sort(([a], [b]) => a.localeCompare(b)),
      )
    : undefined;
  return {
    target_language: target.target_language || "",
    use_default_model: Boolean(target.use_default_model),
    backend: target.backend || "",
    profile_id: target.profile_id ?? null,
    model: target.model ?? "",
    model_by_profile: modelByProfile ?? null,
    thinking_enabled: Boolean(target.thinking_enabled),
    reasoning_control: target.reasoning_control ?? null,
  };
}

export function isTransDraftDirty(
  draft: TranslationDraftState | null,
  baseline: TranslationDraftState | null,
): boolean {
  if (!draft || !baseline) return false;
  if (
    draft.translation_mode !== baseline.translation_mode ||
    draft.osc_enabled !== baseline.osc_enabled ||
    draft.osc_preserve_original !== baseline.osc_preserve_original ||
    draft.unitext_enabled !== baseline.unitext_enabled ||
    draft.new_preset_name !== baseline.new_preset_name
  ) {
    return true;
  }
  const sameTargets = (a: TranslationTargetConfig[], b: TranslationTargetConfig[]): boolean => {
    if (a.length !== b.length) return false;
    for (let i = 0; i < a.length; i += 1) {
      if (
        JSON.stringify(normalizeTargetForCompare(a[i]!)) !==
        JSON.stringify(normalizeTargetForCompare(b[i]!))
      ) {
        return false;
      }
    }
    return true;
  };
  return (
    !sameTargets(draft.speaker_targets, baseline.speaker_targets) ||
    !sameTargets(draft.microphone_targets, baseline.microphone_targets)
  );
}
