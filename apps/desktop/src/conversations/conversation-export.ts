import type {
  CoreConversation,
  SpeakerIdentity,
  Subtitle,
  SubtitleTranslation,
} from "../shared/protocol/runtime.ts";
import {
  currentTimeFormatPreference,
  resolveTimeFormat,
  timeFormatIntlOptions,
  type TimeFormatPreference,
} from "../shared/time-format.ts";

export type ConversationExportFormat = "txt" | "json";

export interface ConversationExportPayload {
  conversation: CoreConversation;
  subtitles: Subtitle[];
}

export interface ConversationExportLabels {
  untitled: string;
  newConversation: string;
  microphoneMe: string;
  speakerOther: string;
  chatboxTitle: string;
  speakerNumber: (number: number) => string;
  trackNumber: (number: number) => string;
  enteredWorld: (name: string) => string;
  metaStarted: string;
  metaEnded: string;
  metaMessages: string;
  metaSummary: string;
}

export interface ConversationExportFormatOptions {
  locale: string;
  timeFormat?: TimeFormatPreference;
  playerName?: string;
  exportedAt?: string;
  labels: ConversationExportLabels;
}

function isAudioTrack(speaker: SpeakerIdentity): boolean {
  return speaker.id.startsWith("vrc:") || /^[0-9a-f-]{36}:\d+:\d+:\d+:\d+$/i.test(speaker.id);
}

export function resolveExportConversationTitle(
  conversation: CoreConversation,
  labels: Pick<ConversationExportLabels, "untitled" | "newConversation">,
): string {
  const customTitle = conversation.custom_title?.trim();
  if (customTitle) return customTitle;
  const summaryTitle = conversation.summary_title?.trim();
  if (summaryTitle) return summaryTitle;
  const automaticTitle = conversation.automatic_title?.trim();
  if (automaticTitle) return automaticTitle;
  return conversation.active && conversation.subtitle_count === 0
    ? labels.newConversation
    : labels.untitled;
}

export function conversationExportFileName(
  title: string,
  format: ConversationExportFormat,
): string {
  const safeName = title
    .trim()
    .replace(/[<>:"/\\|?*\u0000-\u001f]/g, "-")
    .replace(/\s+/g, " ")
    .replace(/^[. ]+|[. ]+$/g, "")
    .slice(0, 100)
    .replace(/[. ]+$/g, "");
  return `${safeName || "conversation"}.${format}`;
}

function formatExportTimestamp(
  value: string,
  locale: string,
  timeFormat: TimeFormatPreference,
): string {
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return value;
  const resolved = resolveTimeFormat(timeFormat);
  return new Intl.DateTimeFormat(locale, {
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
    ...timeFormatIntlOptions(resolved),
  }).format(date);
}

function sortSubtitlesChronologically(subtitles: readonly Subtitle[]): Subtitle[] {
  return [...subtitles].sort((left, right) => {
    if (left.id !== null && right.id !== null && left.id !== right.id) {
      return left.id - right.id;
    }
    const leftMs = Date.parse(left.created_at) || 0;
    const rightMs = Date.parse(right.created_at) || 0;
    return leftMs - rightMs;
  });
}

export function resolveExportSpeakerLabel(
  subtitle: Subtitle,
  options: Pick<ConversationExportFormatOptions, "playerName" | "labels">,
): string | null {
  const source = subtitle.source ?? "speaker";
  if (source === "world") return null;
  const speaker = subtitle.speaker ?? null;
  const displayName = speaker?.display_name?.trim() || "";
  const playerName = options.playerName?.trim() || "";
  const { labels } = options;

  if (source === "vrchat_chatbox") {
    return displayName || labels.speakerNumber((speaker?.index ?? 0) + 1);
  }
  if (source === "chatbox") {
    return playerName || labels.chatboxTitle;
  }
  if (source === "microphone") {
    return playerName || labels.microphoneMe;
  }
  if (displayName) return displayName;
  if (speaker) {
    const number = speaker.index + 1;
    const tag = isAudioTrack(speaker)
      ? labels.trackNumber(number)
      : labels.speakerNumber(number);
    return `${labels.speakerOther} (${tag})`;
  }
  return labels.speakerOther;
}

function visibleTranslationsForSubtitle(subtitle: Subtitle): SubtitleTranslation[] {
  return subtitle.translations.filter(
    (translation) =>
      !translation.source_group || translation.source_group.subtitle_ids.at(-1) === subtitle.id,
  );
}

export function formatConversationAsTxt(
  payload: ConversationExportPayload,
  options: ConversationExportFormatOptions,
): string {
  const { conversation } = payload;
  const timeFormat = options.timeFormat ?? currentTimeFormatPreference();
  const title = resolveExportConversationTitle(conversation, options.labels);
  const subtitles = sortSubtitlesChronologically(payload.subtitles);
  const messageCount = subtitles.filter((item) => item.source !== "world").length;

  const headerLines = [
    `# ${title}`,
    `${options.labels.metaStarted}: ${formatExportTimestamp(conversation.started_at, options.locale, timeFormat)}`,
  ];
  if (conversation.ended_at) {
    headerLines.push(
      `${options.labels.metaEnded}: ${formatExportTimestamp(conversation.ended_at, options.locale, timeFormat)}`,
    );
  }
  headerLines.push(`${options.labels.metaMessages}: ${messageCount}`);

  const summaryText = conversation.summary_text?.trim();
  if (summaryText) {
    headerLines.push("", `${options.labels.metaSummary}:`, summaryText);
  }

  const entryBlocks = subtitles.map((subtitle) => {
    const formattedTime = formatExportTimestamp(subtitle.created_at, options.locale, timeFormat);
    if (subtitle.source === "world") {
      return `[${formattedTime}] --- ${options.labels.enteredWorld(subtitle.text)} ---`;
    }
    const speakerLabel = resolveExportSpeakerLabel(subtitle, options) ?? options.labels.speakerOther;
    const lines = [`[${formattedTime}] ${speakerLabel}:`, subtitle.text.trim()];
    for (const translation of visibleTranslationsForSubtitle(subtitle)) {
      const translatedText = translation.text.trim();
      if (!translatedText) continue;
      const indented = translatedText.replace(/\r?\n/g, "\n  ");
      lines.push(`  [${translation.target_language}] ${indented}`);
    }
    return lines.join("\n");
  });

  if (entryBlocks.length === 0) {
    return `${headerLines.join("\n")}\n`;
  }
  return `${headerLines.join("\n")}\n\n---\n\n${entryBlocks.join("\n\n")}\n`;
}

export function formatConversationAsJson(
  payload: ConversationExportPayload,
  options: ConversationExportFormatOptions,
): string {
  const { conversation } = payload;
  const title = resolveExportConversationTitle(conversation, options.labels);
  const subtitles = sortSubtitlesChronologically(payload.subtitles);

  const document = {
    schema_version: 1,
    exported_at: options.exportedAt ?? new Date().toISOString(),
    conversation: {
      id: conversation.id,
      title,
      custom_title: conversation.custom_title,
      summary_title: conversation.summary_title ?? null,
      automatic_title: conversation.automatic_title,
      summary: conversation.summary_text ?? null,
      icon: conversation.icon ?? conversation.summary_icon ?? "message",
      started_at: conversation.started_at,
      ended_at: conversation.ended_at,
      updated_at: conversation.updated_at,
      active: conversation.active,
      subtitle_count: conversation.subtitle_count,
    },
    messages: subtitles.map((subtitle) => ({
      id: subtitle.id,
      type: subtitle.source === "world" ? "world" : "subtitle",
      source: subtitle.source ?? "speaker",
      created_at: subtitle.created_at,
      started_at: subtitle.started_at,
      ended_at: subtitle.ended_at,
      speaker: subtitle.speaker ?? null,
      speaker_label: resolveExportSpeakerLabel(subtitle, options),
      language: subtitle.language,
      ...(subtitle.detected_language !== undefined
        ? { detected_language: subtitle.detected_language }
        : {}),
      text: subtitle.text,
      translations: subtitle.translations.map((translation) => ({
        text: translation.text,
        source_language: translation.source_language,
        target_language: translation.target_language,
        provider: translation.provider,
        model: translation.model,
        created_at: translation.created_at,
        ...(translation.source_group ? { source_group: translation.source_group } : {}),
      })),
    })),
  };

  return `${JSON.stringify(document, null, 2)}\n`;
}

export function formatConversationExport(
  payload: ConversationExportPayload,
  format: ConversationExportFormat,
  options: ConversationExportFormatOptions,
): string {
  return format === "json"
    ? formatConversationAsJson(payload, options)
    : formatConversationAsTxt(payload, options);
}
