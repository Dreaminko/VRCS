import { useCallback, useEffect, useEffectEvent, useState } from "react";

import { coreWebSocketUrl, initializeCoreTransport } from "./transport";
import { ApiError } from "./api-error";
import {
  clearAudioLevels,
  clearLivePartial,
  completeLivePartial,
  clearLivePartials,
  clearTranslationPartial,
  clearTranslationPartials,
  getLivePartials,
  publishAudioLevel,
  publishLivePartial,
  publishTranslationPartial,
  resetLivePartial,
} from "./realtime-state";
import type { ConnectionState } from "./types";
import type { GlossarySourceStatus } from "../shared/protocol/models";
import type {
  AutomationExecutedEvent,
  ConversationCatalogEvent,
  LanPairingPinEvent,
  SpeakerIdentity,
  Subtitle,
  SubtitleStreamMessage,
  SubtitleTranslation,
  VrchatMuteStatus,
} from "../shared/protocol/runtime";

type EventHandlers = {
  onConnected: () => void;
  onDisconnected?: () => void;
  onSpeakerUpdated?: (speaker: SpeakerIdentity) => void;
  onResetSpeakers?: () => void;
  onSubtitle: (subtitle: Subtitle) => void;
  onTranslationStarted: (subtitleId: number) => void;
  onTranslationCompleted: (
    subtitleId: number,
    translation: SubtitleTranslation,
    preferred: boolean,
  ) => void;
  onTranslationsReplaced: (
    subtitleId: number,
    translations: SubtitleTranslation[],
  ) => void;
  onTranslationFailed: (subtitleId: number) => void;
};

const resyncListeners = new Set<() => void>();
const settingsUpdatedListeners = new Set<(revision: string) => void>();
const languageSessionUpdatedListeners = new Set<() => void>();
const automationExecutedListeners = new Set<(event: AutomationExecutedEvent) => void>();
const glossaryStatusesUpdatedListeners = new Set<(statuses: GlossarySourceStatus[]) => void>();
const lanPairingPinUpdatedListeners = new Set<(event: LanPairingPinEvent) => void>();
const lanActiveRequestsUpdatedListeners = new Set<(activeRequests: number) => void>();
const lanDisplayClientsUpdatedListeners = new Set<(connectedClients: number) => void>();
const catalogEventListeners = new Set<(event: ConversationCatalogEvent) => void>();
let latestCatalogEventSequence = 0;

export function getLatestCatalogEventSequence(): number {
  return latestCatalogEventSequence;
}

export function subscribeCoreCatalogEvents(
  listener: (event: ConversationCatalogEvent) => void,
): () => void {
  catalogEventListeners.add(listener);
  return () => {
    catalogEventListeners.delete(listener);
  };
}

export function subscribeCoreStreamResync(listener: () => void): () => void {
  resyncListeners.add(listener);
  return () => {
    resyncListeners.delete(listener);
  };
}

export function subscribeCoreSettingsUpdated(listener: (revision: string) => void): () => void {
  settingsUpdatedListeners.add(listener);
  return () => {
    settingsUpdatedListeners.delete(listener);
  };
}

export function subscribeCoreLanguageSessionUpdated(listener: () => void): () => void {
  languageSessionUpdatedListeners.add(listener);
  return () => {
    languageSessionUpdatedListeners.delete(listener);
  };
}

export function subscribeCoreAutomationExecuted(
  listener: (event: AutomationExecutedEvent) => void,
): () => void {
  automationExecutedListeners.add(listener);
  return () => {
    automationExecutedListeners.delete(listener);
  };
}

export function subscribeCoreGlossaryStatusesUpdated(
  listener: (statuses: GlossarySourceStatus[]) => void,
): () => void {
  glossaryStatusesUpdatedListeners.add(listener);
  return () => {
    glossaryStatusesUpdatedListeners.delete(listener);
  };
}

export function subscribeCoreLanPairingPinUpdated(
  listener: (event: LanPairingPinEvent) => void,
): () => void {
  lanPairingPinUpdatedListeners.add(listener);
  return () => {
    lanPairingPinUpdatedListeners.delete(listener);
  };
}

export function subscribeCoreLanActiveRequestsUpdated(
  listener: (activeRequests: number) => void,
): () => void {
  lanActiveRequestsUpdatedListeners.add(listener);
  return () => {
    lanActiveRequestsUpdatedListeners.delete(listener);
  };
}

export function subscribeCoreLanDisplayClientsUpdated(
  listener: (connectedClients: number) => void,
): () => void {
  lanDisplayClientsUpdatedListeners.add(listener);
  return () => {
    lanDisplayClientsUpdatedListeners.delete(listener);
  };
}

function notifyCoreStreamResync(): void {
  resyncListeners.forEach((listener) => listener());
}

function notifyCoreSettingsUpdated(revision: string): void {
  settingsUpdatedListeners.forEach((listener) => listener(revision));
}

function notifyLanguageSessionUpdated(): void {
  languageSessionUpdatedListeners.forEach((listener) => listener());
}

function notifyAutomationExecuted(event: AutomationExecutedEvent): void {
  automationExecutedListeners.forEach((listener) => listener(event));
}

function notifyGlossaryStatusesUpdated(statuses: GlossarySourceStatus[]): void {
  glossaryStatusesUpdatedListeners.forEach((listener) => listener(statuses));
}

function notifyLanPairingPinUpdated(event: LanPairingPinEvent): void {
  lanPairingPinUpdatedListeners.forEach((listener) => listener(event));
}

function notifyLanActiveRequestsUpdated(activeRequests: number): void {
  lanActiveRequestsUpdatedListeners.forEach((listener) => listener(activeRequests));
}

function notifyLanDisplayClientsUpdated(connectedClients: number): void {
  lanDisplayClientsUpdatedListeners.forEach((listener) => listener(connectedClients));
}

function notifyCoreCatalogEvent(event: ConversationCatalogEvent): void {
  catalogEventListeners.forEach((listener) => listener(event));
}

export function useCoreEventStream({
  coreConfigured,
  parseMessage,
  handlers,
  reportError,
  clearErrorFrom,
}: {
  coreConfigured: boolean;
  parseMessage: (raw: unknown) => SubtitleStreamMessage | null;
  handlers: EventHandlers;
  reportError: (reason: unknown, fallbackKey: string, source?: string) => void;
  clearErrorFrom: (source: string) => void;
}) {
  const [connection, setConnection] = useState<ConnectionState>("connecting");
  const [vrchatMuteStatus, setVrchatMuteStatus] = useState<VrchatMuteStatus | null>(null);
  const onParseMessage = useEffectEvent((raw: unknown) => parseMessage(raw));
  const onConnected = useEffectEvent(() => handlers.onConnected());
  const onDisconnected = useEffectEvent(() => handlers.onDisconnected?.());
  const onSpeakerUpdated = useEffectEvent((speaker: SpeakerIdentity) => handlers.onSpeakerUpdated?.(speaker));
  const onResetSpeakers = useEffectEvent(() => handlers.onResetSpeakers?.());
  const onSubtitle = useEffectEvent((subtitle: Subtitle) => handlers.onSubtitle(subtitle));
  const onTranslationStarted = useEffectEvent((subtitleId: number) => handlers.onTranslationStarted(subtitleId));
  const onTranslationCompleted = useEffectEvent(
    (subtitleId: number, translation: SubtitleTranslation, preferred: boolean) =>
      handlers.onTranslationCompleted(subtitleId, translation, preferred),
  );
  const onTranslationsReplaced = useEffectEvent(
    (subtitleId: number, translations: SubtitleTranslation[]) =>
      handlers.onTranslationsReplaced(subtitleId, translations),
  );
  const onTranslationFailed = useEffectEvent((subtitleId: number) => handlers.onTranslationFailed(subtitleId));
  const onReportError = useEffectEvent(reportError);
  const onClearErrorFrom = useEffectEvent(clearErrorFrom);

  const clearPartials = useCallback(() => {
    clearLivePartials();
    clearAudioLevels();
    clearTranslationPartials();
  }, []);

  useEffect(() => {
    if (!coreConfigured) {
      setConnection("connecting");
      clearPartials();
      setVrchatMuteStatus(null);
      return;
    }

    let socket: WebSocket | null = null;
    let retry: number | null = null;
    let closed = false;
    let hasConnected = false;
    let reconnectDelayMs = 1_000;

    const scheduleReconnect = (refreshTransport = false) => {
      if (closed || retry !== null) return;
      const jitter = Math.floor(Math.random() * 250);
      const delay = reconnectDelayMs + jitter;
      reconnectDelayMs = Math.min(reconnectDelayMs * 2, 8_000);
      retry = window.setTimeout(() => {
        retry = null;
        if (closed) return;
        if (refreshTransport) {
          void initializeCoreTransport()
            .catch(() => undefined)
            .finally(() => {
              if (!closed) connect();
            });
          return;
        }
        connect();
      }, delay);
    };

    const connect = () => {
      setConnection("connecting");
      try {
        socket = new WebSocket(coreWebSocketUrl());
      } catch (reason) {
        console.warn("Failed to open Core WebSocket", reason);
        setConnection("disconnected");
        clearPartials();
        onDisconnected();
        setVrchatMuteStatus(null);
        scheduleReconnect(true);
        return;
      }
      socket.onopen = () => {
        if (closed) return;
        reconnectDelayMs = 1_000;
        const reconnected = hasConnected;
        hasConnected = true;
        onResetSpeakers();
        setConnection("connected");
        onConnected();
        if (reconnected) notifyCoreStreamResync();
      };
      socket.onmessage = (event) => {
        const message = onParseMessage(event.data);
        if (message === null) {
          console.warn(
            "Dropped invalid core stream message",
            typeof event.data === "string" ? event.data.slice(0, 200) : event.data,
          );
          return;
        }
        switch (message.type) {
          case "resync_required":
            clearLivePartials();
            clearTranslationPartials();
            onResetSpeakers();
            onConnected();
            notifyCoreStreamResync();
            break;
          case "settings_updated":
            notifyCoreSettingsUpdated(message.revision);
            break;
          case "language_session_updated":
            notifyLanguageSessionUpdated();
            break;
          case "automation_executed":
            notifyAutomationExecuted(message.event);
            break;
          case "glossary_status_updated":
            notifyGlossaryStatusesUpdated(message.statuses);
            break;
          case "lan_pairing_pin_updated":
            notifyLanPairingPinUpdated({
              status: message.status,
              reason: message.reason,
            });
            break;
          case "lan_active_requests_updated":
            notifyLanActiveRequestsUpdated(message.active_requests);
            break;
          case "lan_display_clients_updated":
            notifyLanDisplayClientsUpdated(message.connected_clients);
            break;
          case "speaker_updated":
            onSpeakerUpdated(message.speaker);
            break;
          case "subtitle": {
            const source = message.subtitle.source ?? "speaker";
            if (source === "speaker" || source === "microphone") {
              if (message.utterance_id) {
                completeLivePartial(source, message.utterance_id);
              } else if (source === "microphone") {
                clearLivePartial(source);
              } else {
                const speakerId = message.subtitle.speaker?.id ?? null;
                for (const item of getLivePartials(source)) {
                  if ((item.speaker?.id ?? null) === speakerId) {
                    completeLivePartial(source, item.utterance_id);
                  }
                }
              }
            }
            onSubtitle({
              ...message.subtitle,
              ...(message.utterance_id ? { utterance_id: message.utterance_id } : {}),
            });
            onClearErrorFrom(`stream:${source}`);
            break;
          }
          case "conversation_catalog":
            latestCatalogEventSequence += 1;
            notifyCoreCatalogEvent({
              type: "conversation_catalog",
              sequence: latestCatalogEventSequence,
              catalog: message.catalog,
            });
            break;
          case "conversation_updated":
            latestCatalogEventSequence += 1;
            notifyCoreCatalogEvent({
              type: "conversation_updated",
              sequence: latestCatalogEventSequence,
              conversation: message.conversation,
            });
            break;
          case "conversation_deleted":
            latestCatalogEventSequence += 1;
            notifyCoreCatalogEvent({
              type: "conversation_deleted",
              sequence: latestCatalogEventSequence,
              id: message.id,
            });
            break;
          case "live_translation_updated":
            publishLivePartial({ ...message, type: "partial" });
            break;
          case "partial":
            publishLivePartial(message);
            onClearErrorFrom(`stream:${message.source}`);
            break;
          case "audio_level":
            publishAudioLevel(message);
            break;
          case "vrchat_mute_status":
            setVrchatMuteStatus(message.status);
            if (message.status.muted) clearLivePartial("microphone");
            break;
          case "recognition_cancelled":
            completeLivePartial(message.source, message.utterance_id);
            break;
          case "recognition_reset":
            if (message.source) {
              resetLivePartial(message.source);
            } else {
              clearLivePartials();
            }
            break;
          case "failed":
            if (message.source) {
              if (message.utterance_id) {
                completeLivePartial(message.source, message.utterance_id);
              } else {
                resetLivePartial(message.source);
              }
            }
            onReportError(
              new ApiError({
                code: message.code ?? "asr.cloud_connect_failed",
                detail: message.detail ?? "",
                status: 0,
              }),
              "errors.asr.cloud_error",
              `stream:${message.source ?? "unknown"}`,
            );
            break;
          case "translation_started":
            clearTranslationPartial(message.subtitle_id, message.target_language);
            onTranslationStarted(message.subtitle_id);
            break;
          case "translation_partial":
            publishTranslationPartial(message.subtitle_id, {
              text: message.text,
              target_language: message.target_language,
              preferred: message.preferred ?? false,
            });
            break;
          case "translation_completed":
            clearTranslationPartial(message.subtitle_id, message.translation.target_language);
            onTranslationCompleted(
              message.subtitle_id,
              message.translation,
              message.preferred ?? false,
            );
            onClearErrorFrom(`translation:${message.subtitle_id}`);
            break;
          case "translations_replaced":
            clearTranslationPartial(message.subtitle_id);
            onTranslationsReplaced(message.subtitle_id, message.translations);
            onClearErrorFrom(`translation:${message.subtitle_id}`);
            break;
          case "translation_failed":
            clearTranslationPartial(message.subtitle_id, message.target_language);
            onTranslationFailed(message.subtitle_id);
            onReportError(
              new ApiError({
                code: message.code ?? "translation.request_failed",
                detail: message.detail ?? "",
                status: 0,
              }),
              "errors.translation.failed",
              `translation:${message.subtitle_id}`,
            );
            break;
        }
      };
      socket.onclose = (event) => {
        if (closed) return;
        setConnection("disconnected");
        clearPartials();
        onDisconnected();
        setVrchatMuteStatus(null);
        scheduleReconnect(event.code === 1008 || event.code === 4001 || event.code === 4401);
      };
    };

    connect();
    return () => {
      closed = true;
      if (retry !== null) window.clearTimeout(retry);
      socket?.close();
    };
  }, [clearPartials, coreConfigured]);

  return {
    connection,
    vrchatMuteStatus,
    clearPartials,
  };
}
