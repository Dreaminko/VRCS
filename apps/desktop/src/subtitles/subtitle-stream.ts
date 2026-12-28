import type {
  AutomationExecutedEvent,
  ConversationCatalog,
  CoreConversation,
  LanPairingPinEventReason,
  LanPairingPinStatus,
  LiveTranscription,
  SpeakerIdentity,
  Subtitle,
  SubtitleStreamMessage,
  SubtitleTranslation,
  VrchatMuteStatus,
} from "../shared/protocol/runtime";
import type { GlossarySourceStatus } from "../shared/protocol/models";

export type {
  ConversationCatalogEvent,
  SubtitleStreamMessage,
} from "../shared/protocol/runtime";

export const SUBTITLE_HISTORY_PAGE_SIZE = 100;
export const MAX_SUBTITLE_HISTORY_ITEMS = 400;
export const MAX_SUBTITLE_HISTORY_TEXT_CHARS = 1_000_000;
const MAX_STREAM_TEXT_LENGTH = 100_000;

export interface ConversationSubtitlePage {
  items: Subtitle[];
  has_more: boolean;
  next_before_id: number | null;
}

export interface ParsedConversationSubtitlePage {
  items: Subtitle[];
  hasOlder: boolean;
  nextBeforeId: number | null;
}

export interface ConversationRequestToken {
  conversationId: string;
  version: number;
}

function isObject(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null;
}

function isText(value: unknown): value is string {
  return typeof value === "string" && value.length <= MAX_STREAM_TEXT_LENGTH;
}

function isSubtitleId(value: unknown): value is number {
  return Number.isSafeInteger(value) && Number(value) > 0;
}

function isSource(value: unknown): value is LiveTranscription["source"] {
  return value === "speaker" || value === "microphone";
}

function isSubtitleSource(value: unknown): value is NonNullable<Subtitle["source"]> {
  return isSource(value) || value === "chatbox" || value === "vrchat_chatbox" || value === "world";
}

function isDbfs(value: unknown): value is number {
  return typeof value === "number"
    && Number.isFinite(value)
    && value >= -80
    && value <= 0;
}

function isNullableText(value: unknown): value is string | null {
  return value === null || isText(value);
}

function isNullableFiniteNumber(value: unknown): value is number | null {
  return value === null || (typeof value === "number" && Number.isFinite(value));
}

function isVrchatMuteStatus(value: unknown): value is VrchatMuteStatus {
  return isObject(value)
    && typeof value.enabled === "boolean"
    && ["disabled", "discovering", "connected", "unavailable"].includes(String(value.connection))
    && (value.muted === null || typeof value.muted === "boolean")
    && isNullableText(value.last_error);
}

function isGlossarySourceStatus(value: unknown): value is GlossarySourceStatus {
  return isObject(value)
    && isText(value.id)
    && (value.type === "local" || value.type === "subscription")
    && isText(value.name)
    && typeof value.enabled === "boolean"
    && (value.url === undefined || isNullableText(value.url))
    && isText(value.state)
    && Number.isSafeInteger(value.entry_count)
    && Number.isSafeInteger(value.effective_entry_count)
    && Number.isSafeInteger(value.omitted_entry_count);
}

function isLanPairingPinEventReason(value: unknown): value is LanPairingPinEventReason {
  return value === "requested"
    || value === "created"
    || value === "claimed"
    || value === "cancelled"
    || value === "exhausted"
    || value === "stopped";
}

function isLanPairingPinStatus(value: unknown): value is LanPairingPinStatus {
  return isObject(value)
    && typeof value.active === "boolean"
    && isNullableText(value.pin)
    && typeof value.expires_in_seconds === "number"
    && Number.isFinite(value.expires_in_seconds)
    && value.expires_in_seconds >= 0
    && (value.source === undefined || value.source === null || value.source === "local" || value.source === "remote")
    && (value.requester_name === undefined || isNullableText(value.requester_name))
    && (value.requester_addr === undefined || isNullableText(value.requester_addr));
}

function isCoreConversation(value: unknown): value is CoreConversation {
  return isObject(value)
    && isText(value.id)
    && isText(value.started_at)
    && isNullableText(value.ended_at)
    && isNullableText(value.automatic_title)
    && (value.summary_title === undefined || isNullableText(value.summary_title))
    && (value.summary_icon === undefined || isNullableText(value.summary_icon))
    && (value.title_generation_status === undefined
      || (typeof value.title_generation_status === "string"
        && ["idle", "pending", "running", "ready", "failed"].includes(value.title_generation_status)))
    && (value.title_generation_error_code === undefined || isNullableText(value.title_generation_error_code))
    && (value.summary_text === undefined || isNullableText(value.summary_text))
    && (value.summary_generation_status === undefined
      || (typeof value.summary_generation_status === "string"
        && ["idle", "pending", "running", "ready", "failed"].includes(value.summary_generation_status)))
    && (value.summary_generation_error_code === undefined || isNullableText(value.summary_generation_error_code))
    && isNullableText(value.custom_title)
    && isNullableText(value.icon)
    && Number.isSafeInteger(value.subtitle_count)
    && Number(value.subtitle_count) >= 0
    && isText(value.updated_at)
    && typeof value.active === "boolean";
}

function isConversationCatalog(value: unknown): value is ConversationCatalog {
  return isObject(value)
    && Array.isArray(value.conversations)
    && value.conversations.every(isCoreConversation);
}

function isTranslation(value: unknown): value is SubtitleTranslation {
  return isObject(value)
    && isText(value.text)
    && (value.source_group === undefined
      || (isObject(value.source_group) && isText(value.source_group.text)
        && Array.isArray(value.source_group.subtitle_ids) && value.source_group.subtitle_ids.length > 1
        && value.source_group.subtitle_ids.every(isSubtitleId)))
    && isNullableText(value.source_language)
    && isText(value.target_language)
    && isText(value.provider)
    && isNullableText(value.model)
    && isText(value.created_at);
}

function isSpeaker(value: unknown): boolean {
  return value === undefined || value === null || (isObject(value)
    && isText(value.id) && typeof value.index === "number"
    && Number.isSafeInteger(value.index) && value.index >= 0
    && (value.user_id === undefined || value.user_id === null || (typeof value.user_id === "string"
      && /^usr_[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/.test(value.user_id)))
    && (value.display_name === undefined || value.display_name === null
      || (typeof value.display_name === "string" && [...value.display_name].length <= 128
        && !/[\u0000-\u001f\u007f-\u009f]/u.test(value.display_name))));
}

function isSubtitle(value: unknown): value is Subtitle {
  return isObject(value)
    && (value.id === null || isSubtitleId(value.id))
    && isText(value.text)
    && isSpeaker(value.speaker)
    && isNullableText(value.language)
    && (value.detected_language === undefined || isNullableText(value.detected_language))
    && isNullableFiniteNumber(value.started_at)
    && isNullableFiniteNumber(value.ended_at)
    && isText(value.created_at)
    && (
      value.conversation_id === undefined
      || value.conversation_id === null
      || isText(value.conversation_id)
    )
    && (value.source === undefined || isSubtitleSource(value.source))
    && Array.isArray(value.translations)
    && value.translations.every(isTranslation)
    && (
      value.translation_partial === undefined
      || (
        isObject(value.translation_partial)
        && isText(value.translation_partial.text)
        && isText(value.translation_partial.target_language)
      )
    );
}

export function parseSubtitleStreamMessage(
  raw: unknown,
): SubtitleStreamMessage | null {
  let value: unknown;
  try {
    value = JSON.parse(String(raw));
  } catch {
    return null;
  }
  if (!isObject(value) || typeof value.type !== "string") return null;
  switch (value.type) {
    case "resync_required":
      return { type: "resync_required" };
    case "settings_updated":
      return isText(value.revision) ? { type: "settings_updated", revision: value.revision } : null;
    case "language_session_updated":
      return isObject(value.language_session)
        ? { type: "language_session_updated", language_session: value.language_session }
        : null;
    case "automation_executed":
      return isObject(value.event) && isText(value.event.automation_id) && isText(value.event.automation_name)
        ? { type: "automation_executed", event: value.event as unknown as AutomationExecutedEvent }
        : null;
    case "glossary_status_updated":
      return Array.isArray(value.statuses) && value.statuses.every(isGlossarySourceStatus)
        ? { type: "glossary_status_updated", statuses: value.statuses }
        : null;
    case "lan_pairing_pin_updated":
      return isLanPairingPinStatus(value.status) && isLanPairingPinEventReason(value.reason)
        ? {
            type: "lan_pairing_pin_updated",
            status: value.status,
            reason: value.reason,
          }
        : null;
    case "lan_active_requests_updated":
      return Number.isSafeInteger(value.active_requests) && Number(value.active_requests) >= 0
        ? {
            type: "lan_active_requests_updated",
            active_requests: Number(value.active_requests),
          }
        : null;
    case "lan_display_clients_updated":
      return Number.isSafeInteger(value.connected_clients) && Number(value.connected_clients) >= 0
        ? {
            type: "lan_display_clients_updated",
            connected_clients: Number(value.connected_clients),
          }
        : null;
    case "speaker_updated":
      return isObject(value.speaker) && isSpeaker(value.speaker)
        ? { type: "speaker_updated", speaker: value.speaker as unknown as SpeakerIdentity } : null;
    case "subtitle":
      return isSubtitle(value.subtitle)
        && (value.utterance_id === undefined || isText(value.utterance_id))
        ? {
            type: "subtitle",
            subtitle: value.subtitle,
            ...(typeof value.utterance_id === "string"
              ? { utterance_id: value.utterance_id }
              : {}),
          }
        : null;
    case "conversation_catalog":
      return isConversationCatalog(value.catalog)
        ? { type: "conversation_catalog", catalog: value.catalog }
        : null;
    case "conversation_updated":
      return isCoreConversation(value.conversation)
        ? { type: "conversation_updated", conversation: value.conversation }
        : null;
    case "conversation_deleted":
      return isText(value.id) && value.id.length > 0
        ? { type: "conversation_deleted", id: value.id }
        : null;
    case "live_translation_updated":
      return isSource(value.source) && isText(value.utterance_id) && isText(value.text)
        && (value.source_utterance_id === undefined || isNullableText(value.source_utterance_id))
        && (value.completed_original === undefined || isNullableText(value.completed_original))
        && (value.conversation_preview === undefined || value.conversation_preview === null
          || (isObject(value.conversation_preview) && isText(value.conversation_preview.text)
            && isText(value.conversation_preview.translation)))
        && isText(value.translation) && isText(value.target_language) && isNullableText(value.language)
        && (value.detected_language === undefined || isNullableText(value.detected_language))
        && isSpeaker(value.speaker)
        ? value as SubtitleStreamMessage : null;
    case "partial":
      return isSource(value.source)
        && isSpeaker(value.speaker)
        && isText(value.text)
        && isText(value.utterance_id)
        && (
          value.language === undefined
          || isNullableText(value.language)
        )
        && (
          value.detected_language === undefined
          || isNullableText(value.detected_language)
        )
        ? value as SubtitleStreamMessage
        : null;
    case "audio_level":
      return isSource(value.source)
        && isDbfs(value.rms_dbfs)
        && isDbfs(value.peak_dbfs)
        && typeof value.speech === "boolean"
        ? value as SubtitleStreamMessage
        : null;
    case "vrchat_mute_status":
      return isVrchatMuteStatus(value.status)
        ? value as SubtitleStreamMessage
        : null;
    case "recognition_cancelled":
      return isText(value.utterance_id)
        && isSource(value.source)
        && isText(value.reason)
        ? value as SubtitleStreamMessage
        : null;
    case "recognition_reset":
      return value.utterance_id === undefined
        && (value.source === undefined || isSource(value.source))
        ? {
            type: "recognition_reset",
            ...(typeof value.source === "string" ? { source: value.source } : {}),
          } as SubtitleStreamMessage
        : null;
    case "failed":
      return (value.utterance_id === undefined || isNullableText(value.utterance_id))
        && (value.source === undefined || isSource(value.source))
        && (value.code === undefined || typeof value.code === "string")
        && (value.detail === undefined || isText(value.detail))
        ? value as SubtitleStreamMessage
        : null;
    case "translation_started":
      return isSubtitleId(value.subtitle_id)
        && isText(value.target_language)
        ? value as SubtitleStreamMessage
        : null;
    case "translation_partial":
      return isSubtitleId(value.subtitle_id)
        && isText(value.text)
        && isText(value.target_language)
        && (value.preferred === undefined || typeof value.preferred === "boolean")
        ? value as SubtitleStreamMessage
        : null;
    case "translation_completed":
      return isSubtitleId(value.subtitle_id)
        && isTranslation(value.translation)
        && (value.preferred === undefined || typeof value.preferred === "boolean")
        ? value as SubtitleStreamMessage
        : null;
    case "translations_replaced":
      return isSubtitleId(value.subtitle_id)
        && Array.isArray(value.translations)
        && value.translations.every(isTranslation)
        ? {
            type: "translations_replaced",
            subtitle_id: value.subtitle_id,
            translations: value.translations,
          }
        : null;
    case "translation_failed":
      return isSubtitleId(value.subtitle_id)
        && isText(value.target_language)
        && (value.preferred === undefined || typeof value.preferred === "boolean")
        && (value.code === undefined || typeof value.code === "string")
        && (value.detail === undefined || isText(value.detail))
        ? value as SubtitleStreamMessage
        : null;
    default:
      return null;
  }
}

export function conversationSubtitlePage(
  page: ConversationSubtitlePage,
): ParsedConversationSubtitlePage {
  return {
    items: page.items.slice(0, SUBTITLE_HISTORY_PAGE_SIZE),
    hasOlder: page.has_more,
    nextBeforeId: page.has_more ? page.next_before_id : null,
  };
}

export function isAbortError(reason: unknown): boolean {
  return isObject(reason) && reason.name === "AbortError";
}

export function isConversationRequestCurrent(
  request: ConversationRequestToken,
  currentConversationId: string | null,
  currentVersion: number,
): boolean {
  return request.conversationId === currentConversationId
    && request.version === currentVersion;
}

function subtitleKey(subtitle: Subtitle): string {
  if (subtitle.id !== null) return `id:${subtitle.id}`;
  return JSON.stringify([
    "ephemeral",
    subtitle.created_at,
    subtitle.source ?? "speaker",
    subtitle.text,
  ]);
}

function newestFirst(left: Subtitle, right: Subtitle): number {
  if (left.id !== null && right.id !== null && left.id !== right.id) {
    return right.id - left.id;
  }
  return (Date.parse(right.created_at) || 0) - (Date.parse(left.created_at) || 0);
}

function translationKey(translation: SubtitleTranslation): string {
  return translation.target_language;
}

function mergeTranslations(
  preferred: SubtitleTranslation[],
  fallback: SubtitleTranslation[],
): SubtitleTranslation[] {
  const merged = new Map<string, SubtitleTranslation>();
  for (const translation of [...preferred, ...fallback]) {
    const key = translationKey(translation);
    if (!merged.has(key)) merged.set(key, translation);
  }
  return [...merged.values()];
}

function subtitleTextLength(subtitle: Subtitle): number {
  return subtitle.text.length
    + (subtitle.translation_partial?.text.length ?? 0)
    + subtitle.translations.reduce((total, translation) => total + translation.text.length, 0);
}

function limitSubtitleHistory(subtitles: Subtitle[]): Subtitle[] {
  let totalTextLength = 0;
  let count = 0;
  for (const subtitle of subtitles) {
    const nextTextLength = totalTextLength + subtitleTextLength(subtitle);
    if (count > 0 && nextTextLength > MAX_SUBTITLE_HISTORY_TEXT_CHARS) break;
    totalTextLength = nextTextLength;
    count += 1;
    if (count >= MAX_SUBTITLE_HISTORY_ITEMS) break;
  }
  return count === subtitles.length ? subtitles : subtitles.slice(0, count);
}

function mergeSubtitle(preferred: Subtitle, fallback: Subtitle): Subtitle {
  const translations = mergeTranslations(
    preferred.translations,
    fallback.translations,
  );
  const translationPartial =
    preferred.translation_partial ?? fallback.translation_partial;
  return {
    ...fallback,
    ...preferred,
    translations,
    translation_partial:
      translationPartial
      && !translations.some(
        (translation) =>
          translation.target_language === translationPartial.target_language,
      )
        ? translationPartial
        : undefined,
  };
}

export function mergeSubtitleHistory(
  preferred: Subtitle[],
  fallback: Subtitle[],
): Subtitle[] {
  const merged = new Map<string, Subtitle>();
  for (const subtitles of [preferred, fallback]) {
    for (const subtitle of subtitles) {
      const key = subtitleKey(subtitle);
      const current = merged.get(key);
      merged.set(key, current ? mergeSubtitle(current, subtitle) : subtitle);
    }
  }
  return limitSubtitleHistory([...merged.values()].sort(newestFirst));
}

export function reconcileSubtitleHistory(
  serverItems: Subtitle[],
  localItems: Subtitle[],
): Subtitle[] {
  const merged = new Map<string, Subtitle>();
  for (const subtitle of localItems) {
    merged.set(subtitleKey(subtitle), subtitle);
  }
  for (const serverItem of serverItems) {
    const key = subtitleKey(serverItem);
    const localItem = merged.get(key);
    if (!localItem) {
      merged.set(key, serverItem);
      continue;
    }
    const translations = serverItem.translations;
    const partial = serverItem.translation_partial ?? localItem.translation_partial;
    merged.set(key, {
      ...localItem,
      ...serverItem,
      translations,
      translation_partial:
        partial
        && !translations.some(
          (translation) => translation.target_language === partial.target_language,
        )
          ? partial
          : undefined,
    });
  }
  return limitSubtitleHistory([...merged.values()].sort(newestFirst));
}

export function upsertSubtitleHistory(
  current: Subtitle[],
  subtitle: Subtitle,
): Subtitle[] {
  const key = subtitleKey(subtitle);
  const existingIndex = current.findIndex((item) => subtitleKey(item) === key);
  if (existingIndex >= 0) {
    const next = [...current];
    next[existingIndex] = mergeSubtitle(subtitle, current[existingIndex]);
    return limitSubtitleHistory(next);
  }

  const insertAt = current.findIndex((item) => newestFirst(subtitle, item) < 0);
  const next = [...current];
  next.splice(insertAt < 0 ? next.length : insertAt, 0, subtitle);
  return limitSubtitleHistory(next);
}

export function replaceSubtitleTranslations(
  subtitles: Subtitle[],
  subtitleId: number,
  translations: SubtitleTranslation[],
): Subtitle[] {
  const index = subtitles.findIndex((subtitle) => subtitle.id === subtitleId);
  if (index < 0) return subtitles;
  const next = [...subtitles];
  next[index] = {
    ...subtitles[index],
    translations,
    translation_partial: undefined,
  };
  return next;
}
