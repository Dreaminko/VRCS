import { useEffect, useEffectEvent, useMemo } from "react";
import { useSubtitleStream } from "../subtitles/hooks/useSubtitleStream";
import { resetSubtitleStore } from "../subtitles/subtitle-store";
import { resetConversationStore } from "../conversations/conversation-store";
import { resetChatboxStore } from "../chatbox/chatbox-store";
import { resetLearningStore } from "../learning/learning-store";
import { resetApiProfileCatalog } from "../providers/useApiProfileCatalog";
import { syncRubyConfig } from "../ruby/ruby-store";
import { useCaptureRuntime } from "../capture/useCaptureRuntime";
import { useDictionaryRuntime } from "../dictionary/useDictionaryRuntime";
import { useSettingsRuntime } from "../settings/hooks/useSettingsRuntime";
import { resetLocalGpuInventory } from "../settings/local-gpu";
import { resetLocalLlamaModelsStore } from "../settings/local-llama-api";
import {
  subscribeCoreLanguageSessionUpdated,
  subscribeCoreSettingsUpdated,
  subscribeCoreStreamResync,
} from "../core-client/useCoreEventStream";
import { isCurrentSettingsRevision, resetSettingsRevision } from "../settings/api";
import { registerCoreResetCallback } from "../core-client/startup-api";
import { useCoreRuntime } from "../core-client/useCoreRuntime";
import { useHealthSelector } from "../core-client/health-store";
import { useRuntimeErrors } from "../core-client/useRuntimeErrors";
import { usePlayerAudioStart } from "../capture/usePlayerAudioStart";
import { shallowEqual } from "../shared/external-store";

registerCoreResetCallback(resetSettingsRevision);
registerCoreResetCallback(resetSubtitleStore);
registerCoreResetCallback(resetConversationStore);
registerCoreResetCallback(resetChatboxStore);
registerCoreResetCallback(resetLearningStore);
registerCoreResetCallback(resetApiProfileCatalog);
registerCoreResetCallback(resetLocalGpuInventory);
registerCoreResetCallback(resetLocalLlamaModelsStore);

export function useCoreSession(resourcesActive: boolean) {
  const errors = useRuntimeErrors();
  const runtime = useCoreRuntime(errors);
  const subtitles = useSubtitleStream({
    coreConfigured: runtime.coreConfigured,
    reportError: errors.reportError,
    clearErrorFrom: errors.clearErrorFrom,
  });
  const capture = useCaptureRuntime({
    health: runtime.health,
    clearPartials: subtitles.clearPartials,
    clearErrorFrom: errors.clearErrorFrom,
    reportError: errors.reportError,
  });
  const playerAudioStart = usePlayerAudioStart({
    os: runtime.capabilities.desktop?.os ?? runtime.capabilities.core?.os,
    beforeMemoryChange: async () => {
      const current = runtime.health.getCurrent();
      if (current?.capture_requested && !await capture.setRunning(false)) return false;
      if (current?.network_capture_requested && !await capture.setNetworkRunning(false)) return false;
      return true;
    },
  });
  const settings = useSettingsRuntime({
    active: resourcesActive,
    coreConfigured: runtime.coreConfigured,
    audioSupported: runtime.capabilities.core
      ? runtime.capabilities.core.audio.microphone.supported || runtime.capabilities.core.audio.system_output.supported
      : undefined,
    refreshCapabilities: runtime.refreshCapabilities,
    health: runtime.health,
    stopMicrophoneTest: capture.stopMicrophoneTest,
    setCaptureRunning: capture.setRunning,
    playerAudioStart,
    clearErrorFrom: errors.clearErrorFrom,
    reportError: errors.reportError,
  });
  const dictionary = useDictionaryRuntime({
    active: resourcesActive && Boolean(settings.value?.features.learning),
    coreConfigured: runtime.coreConfigured && Boolean(settings.value?.features.learning),
    clearErrorFrom: errors.clearErrorFrom,
    reportError: errors.reportError,
  });

  const onStreamResync = useEffectEvent(() => {
    void runtime.health.refreshQuietly();
    void runtime.refreshCapabilities();
    void settings.refresh().catch(() => undefined);
  });
  const onSettingsUpdated = useEffectEvent((revision: string) => {
    if (isCurrentSettingsRevision(revision)) return;
    void runtime.health.refreshQuietly();
    void settings.refresh().catch(() => undefined);
  });
  useEffect(() => subscribeCoreStreamResync(() => onStreamResync()), []);
  useEffect(() => subscribeCoreSettingsUpdated((revision) => onSettingsUpdated(revision)), []);
  useEffect(() => subscribeCoreLanguageSessionUpdated(() => {
    void runtime.health.refreshQuietly();
  }), []);

  useEffect(() => {
    syncRubyConfig(settings.value?.ruby, settings.value?.asr);
  }, [settings.value?.asr, settings.value?.ruby]);

  const connection = runtime.startupFailed ? "disconnected" as const : subtitles.connection;
  const healthVrchatMuteStatus = useHealthSelector(
    (health) => health?.vrchat_mute_sync ?? null,
    shallowEqual,
  );
  const vrchatMuteStatus = subtitles.vrchatMuteStatus
    ?? healthVrchatMuteStatus
    ?? null;

  const runtimeValue = useMemo(() => ({
    connection,
    ready: runtime.ready,
    startupFailed: runtime.startupFailed,
    capabilities: runtime.capabilities,
    vrchatMuteStatus,
    error: errors.error,
    errorCode: errors.errorCode,
    errorDetail: errors.errorDetail,
    retry: runtime.retry,
    reportError: errors.reportError,
    dismissError: errors.dismissError,
    suppressErrorForSession: errors.suppressErrorForSession,
    clearError: errors.clearError,
    clearErrorFrom: errors.clearErrorFrom,
  }), [
    connection,
    errors.clearError,
    errors.clearErrorFrom,
    errors.dismissError,
    errors.error,
    errors.errorCode,
    errors.errorDetail,
    errors.reportError,
    errors.suppressErrorForSession,
    runtime.capabilities,
    runtime.ready,
    runtime.retry,
    runtime.startupFailed,
    vrchatMuteStatus,
  ]);

  const captureValue = useMemo(() => ({
    ...capture,
    playerAudioStart,
  }), [capture, playerAudioStart]);

  const subtitlesValue = useMemo(() => ({
    openedConversationId: subtitles.openedConversationId,
    targetViewKey: subtitles.targetViewKey,
    committedViewKey: subtitles.committedViewKey,
    hasOlder: subtitles.hasOlderSubtitles,
    loadingConversation: subtitles.loadingConversationSubtitles,
    loadingOlder: subtitles.loadingOlderSubtitles,
    focusedSubtitleId: subtitles.focusedSubtitleId,
    openConversation: subtitles.openConversation,
    openConversationAt: subtitles.openConversationAt,
    loadOlder: subtitles.loadOlderSubtitles,
    translate: subtitles.translateSubtitle,
  }), [
    subtitles.committedViewKey,
    subtitles.focusedSubtitleId,
    subtitles.hasOlderSubtitles,
    subtitles.loadOlderSubtitles,
    subtitles.loadingConversationSubtitles,
    subtitles.loadingOlderSubtitles,
    subtitles.openConversation,
    subtitles.openConversationAt,
    subtitles.openedConversationId,
    subtitles.targetViewKey,
    subtitles.translateSubtitle,
  ]);

  return useMemo(() => ({
    runtime: runtimeValue,
    capture: captureValue,
    settings,
    dictionary,
    subtitles: subtitlesValue,
  }), [captureValue, dictionary, runtimeValue, settings, subtitlesValue]);
}
