import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { prefersReducedMotion } from "../shared/app-motion";
import { ConfirmDialog } from "../shared/ui/ConfirmDialog";

import { audioSelectionErrors } from "./settings-validation";
import type { AudioDevice } from "../capture/types";
import {
  sameLanguageSession,
  samePlayerAudioSummary,
  useHealthSelector,
} from "../core-client/health-store";
import { shallowEqual } from "../shared/external-store";
import type { DictionarySource } from "../dictionary/types";
import type { Settings } from "./types";
import { SettingsTabBar } from "./components/SettingsTabBar";
import { resolveSettingsCategory, visibleSettingsCategories } from "./feature-availability";
import { useAnkiSettings } from "./hooks/useAnkiSettings";
import { useAsrModels } from "./hooks/useAsrModels";
import { useDesktopPreferences } from "./hooks/useDesktopPreferences";
import { useDictionaryActions } from "./hooks/useDictionaryActions";
import { useSettingsDraft, type SettingsSaveHandler } from "./hooks/useSettingsDraft";
import { createDebugRows } from "./settings-derived";
import { AboutSettingsSection } from "./sections/AboutSettingsSection";
import { ApiSettingsSection, type ApiSettingsTab } from "./sections/ApiSettingsSection";
import { CaptureSettingsSection } from "./sections/CaptureSettingsSection";
import { ConnectionSettingsSection } from "./sections/ConnectionSettingsSection";
import { GlossarySettingsSection } from "./sections/GlossarySettingsSection";
import { LearningSettingsSection } from "./sections/LearningSettingsSection";
import { OcrSettingsSection } from "./sections/OcrSettingsSection";
import { RecognitionSettingsSection } from "./sections/RecognitionSettingsSection";
import { SystemSettingsSection } from "./sections/SystemSettingsSection";
import { TranslationSettingsSection } from "./sections/TranslationSettingsSection";
import { VrOverlaySettingsSection } from "./sections/VrOverlaySettingsSection";
import { observeAndHighlightSetting } from "./settings-highlight";
import type { SettingsCategory } from "./settings-types";
import type { AppUpdaterState } from "../updates/useAppUpdater";
import type { PlayerAudioStart } from "../capture/usePlayerAudioStart";
import { applyModelDefaults } from "./model-selection";
import type { ApplySettings } from "./settings-types";
import { useApiProfileCatalog } from "../providers/useApiProfileCatalog";
import { usePlatformCapabilities } from "../core-client/capabilities";

export interface SettingsPanelDevices {
  items: AudioDevice[];
  ready: boolean;
  error?: boolean;
  refresh: () => Promise<void>;
}

export interface SettingsPanelDictionaries {
  sources: DictionarySource[];
  importFile: (
    file: File,
    onProgress?: (progress: number) => void,
  ) => Promise<DictionarySource>;
  deleteById: (id: number) => Promise<void>;
}

export interface SettingsPanelActions {
  startMicrophoneTest: () => Promise<void>;
  stopMicrophoneTest: () => Promise<void>;
  refreshSettings: () => Promise<void>;
  refreshModels: () => Promise<void>;
  setInterfaceScale: (value: number) => void;
  save: SettingsSaveHandler;
  clearSettingsError?: () => void;
  testOsc: () => Promise<void>;
  startOnboarding: () => void;
}

function LiveCaptureSettingsSection(
  props: Omit<
    Parameters<typeof CaptureSettingsSection>[0],
    | "playerAudioStatus"
    | "chatboxStatus"
    | "translation"
    | "microphoneRunning"
    | "transcriptionRunning"
    | "microphoneTestRunning"
  >,
) {
  const audioHealth = useHealthSelector(
    (health) => ({
      playerAudioStatus: health?.network_capture ?? health?.player_audio,
      chatboxStatus: health?.vrchat_chatbox,
      languageSession: health?.language_session,
      microphoneRunning: Boolean(health?.capture_running && health.microphone_device),
      transcriptionRunning: health?.capture_requested ?? false,
      microphoneTestRunning: health?.microphone_test_running ?? false,
    }),
    (previous, next) =>
      previous.microphoneRunning === next.microphoneRunning
      && previous.transcriptionRunning === next.transcriptionRunning
      && previous.microphoneTestRunning === next.microphoneTestRunning
      && samePlayerAudioSummary(previous.playerAudioStatus, next.playerAudioStatus)
      && shallowEqual(previous.chatboxStatus, next.chatboxStatus)
      && sameLanguageSession(previous.languageSession, next.languageSession),
  );
  const sessionTranslation = audioHealth.languageSession && audioHealth.languageSession.kind !== "global"
    ? audioHealth.languageSession.translation
    : props.draft.translation;

  return (
    <CaptureSettingsSection
      {...props}
      playerAudioStatus={audioHealth.playerAudioStatus}
      chatboxStatus={audioHealth.chatboxStatus}
      translation={sessionTranslation}
      microphoneRunning={audioHealth.microphoneRunning}
      transcriptionRunning={audioHealth.transcriptionRunning}
      microphoneTestRunning={audioHealth.microphoneTestRunning}
    />
  );
}

export function SettingsPanel({
  initialCategory = "system",
  navigationTarget = null,
  settings,
  playerAudioStart,
  interfaceScale,
  devices,
  dictionaries,
  actions,
  updater,
}: {
  initialCategory?: SettingsCategory;
  navigationTarget?: {
    category: SettingsCategory;
    apiTab?: ApiSettingsTab;
    highlightText?: string;
    token: number;
  } | null;
  settings: Settings;
  playerAudioStart?: PlayerAudioStart;
  interfaceScale: number;
  devices: SettingsPanelDevices;
  dictionaries: SettingsPanelDictionaries;
  actions: SettingsPanelActions;
  updater: AppUpdaterState;
}) {
  const { t, i18n } = useTranslation();
  const capabilities = usePlatformCapabilities();
  const locale = i18n.resolvedLanguage ?? "en-US";
  const { captureRequested, modelStatus } = useHealthSelector(
    (health) => ({
      captureRequested: health?.capture_requested ?? false,
      modelStatus: health?.asr_status ?? "unknown",
    }),
    shallowEqual,
  );
  const surfaceRef = useRef<HTMLElement>(null);
  const [requestedCategory, setActiveCategory] = useState<SettingsCategory>(initialCategory);
  const [apiTab, setApiTab] = useState<ApiSettingsTab>("models");
  const [hasPendingModelDefaults, setHasPendingModelDefaults] = useState(false);
  const [pendingCategorySwitch, setPendingCategorySwitch] = useState<SettingsCategory | null>(null);
  const activeCategory = resolveSettingsCategory(requestedCategory, settings.features);
  useEffect(() => {
    if (activeCategory !== requestedCategory) setActiveCategory(activeCategory);
  }, [activeCategory, requestedCategory]);
  useEffect(() => {
    if (!navigationTarget) return;
    setPendingCategorySwitch(null);
    setActiveCategory(navigationTarget.category);
    if (navigationTarget.apiTab) setApiTab(navigationTarget.apiTab);
  }, [navigationTarget]);

  const requestCategoryChange = (nextCategory: SettingsCategory) => {
    if (nextCategory === activeCategory) return;
    if (activeCategory === "api" && apiTab === "models" && hasPendingModelDefaults) {
      setPendingCategorySwitch(nextCategory);
      return;
    }
    setActiveCategory(nextCategory);
  };

  useEffect(() => {
    const targetText = navigationTarget?.highlightText?.trim();
    if (!targetText || !navigationTarget) return;
    const expectedCategory = resolveSettingsCategory(navigationTarget.category, settings.features);
    if (activeCategory !== expectedCategory) return;

    return observeAndHighlightSetting({
      panelId: `settings-panel-${activeCategory}`,
      targetText,
      observeRoot: surfaceRef.current ?? document.body,
      reducedMotion: prefersReducedMotion(),
    });
  }, [activeCategory, navigationTarget, settings.features]);
  const apiProfileCatalog = useApiProfileCatalog();
  const draftController = useSettingsDraft(settings, actions.save);
  const desktop = useDesktopPreferences();
  const asr = useAsrModels({
    active: activeCategory === "recognition" || (activeCategory === "api" && apiTab === "local"),
    settings,
    onModelsChanged: actions.refreshModels,
    draftController,
    apiProfiles: apiProfileCatalog.profiles,
    providerDefinitions: apiProfileCatalog.providerDefinitions,
  });
  const recognitionModels = {
    directoryText: asr.modelDirectoryText,
    qwen: asr.qwenModels,
    qwenReady: asr.qwenModelsReady,
    qwenLoading: asr.qwenModelsLoading,
    qwenRuntime: asr.qwenRuntime,
    qwenMessage: asr.qwenMessage,
  };
  const recognitionActions = {
    updateAsr: asr.updateAsr,
    updateRecognitionSource: asr.updateRecognitionSource,
    updateRecognitionService: asr.updateRecognitionService,
    updateManagedQwen: asr.updateManagedQwen,
    updateVad: asr.updateVad,
    setModelDirectoryText: asr.setModelDirectoryText,
    updateModelDirectory: asr.updateModelDirectory,
    chooseModelDirectory: asr.chooseModelDirectory,
    retryQwenModels: asr.retryQwenModels,
    downloadQwenModel: asr.downloadQwenModel,
    downloadQwenRuntime: asr.downloadQwenRuntime,
    cancelQwenRuntimeDownload: asr.cancelQwenRuntimeDownload,
    cancelQwenDownload: asr.cancelQwenDownload,
    verifyQwenModel: asr.verifyQwenModel,
    removeQwenModel: asr.removeQwenModel,
  };
  const openLocalModels = () => {
    setApiTab("local");
    setActiveCategory("api");
  };
  const openModelAssignments = () => {
    setApiTab("models");
    setActiveCategory("api");
  };
  const anki = useAnkiSettings({
    active: activeCategory === "connections" && settings.features.anki,
    settings,
    draftController,
  });
  const dictionary = useDictionaryActions({
    locale,
    onImport: dictionaries.importFile,
    onDelete: dictionaries.deleteById,
  });

  const { draft, saveState } = draftController;
  const applySettings: ApplySettings = (update, afterSave, afterError) => draftController.applySettings(
    (current) => applyModelDefaults(update(current)), afterSave, afterError,
  );

  const outputDevices = devices.items.filter((device) => device.is_loopback);
  const microphoneDevices = devices.items.filter((device) => !device.is_loopback);
  const deviceErrors = devices.ready
    ? audioSelectionErrors(draft, devices.items, (key) => t(key))
    : [];

  const debugRows = createDebugRows({
    draft,
    modelStatus,
    disabled: captureRequested,
    outputDeviceCount: outputDevices.length,
    microphoneDeviceCount: microphoneDevices.length,
    dictionaryCount: dictionaries.sources.length,
    locale,
    t,
  });

  return (
    <section className="settings-surface" ref={surfaceRef}>
      <SettingsTabBar
        activeCategory={activeCategory}
        visibleCategories={visibleSettingsCategories(settings.features)}
        onChange={requestCategoryChange}
      />

      {activeCategory === "system" && (
        <SystemSettingsSection
          desktopPreferences={desktop.desktopPreferences}
          desktopPreferencesReady={desktop.ready}
          uiLanguageSaving={desktop.uiLanguageSaving}
          desktopMessage={desktop.message}
          uiLanguagePreference={desktop.uiLanguagePreference}
          interfaceScale={interfaceScale}
          onUpdateDesktop={desktop.updateDesktop}
          onInterfaceScaleChange={actions.setInterfaceScale}
          onUpdateUiLanguage={desktop.updateUiLanguage}
          onboardingDisabled={captureRequested}
          onStartOnboarding={actions.startOnboarding}
          locale={locale}
          draft={draft}
          applySettings={applySettings}
          updater={updater}
          transcriptionRunning={captureRequested}
          profiles={apiProfileCatalog.profiles}
          debugRows={debugRows}
        />
      )}

      {activeCategory === "recognition" && (
        <RecognitionSettingsSection
          draft={draft}
          apiProfiles={apiProfileCatalog.profiles}
          providerDefinitions={apiProfileCatalog.providerDefinitions}
          modelStatus={modelStatus}
          models={recognitionModels}
          actions={recognitionActions}
          onManageLocalModels={openLocalModels}
        />
      )}

      {activeCategory === "audio" && (
        <LiveCaptureSettingsSection
          draft={draft}
          playerAudioStart={playerAudioStart}
          profiles={apiProfileCatalog.profiles}
          onOpenTranslation={() => setActiveCategory("translation")}
          devices={devices.items}
          devicesReady={devices.ready}
          devicesError={devices.error ?? false}
          deviceErrors={deviceErrors}
          outputDevices={outputDevices}
          microphoneDevices={microphoneDevices}
          saveState={saveState}
          onRefresh={devices.refresh}
          applySettings={applySettings}
          onStartMicrophoneTest={actions.startMicrophoneTest}
          onStopMicrophoneTest={actions.stopMicrophoneTest}
        />
      )}

      {activeCategory === "translation" && (
        <TranslationSettingsSection
          draft={draft}
          locale={locale}
          apiProfiles={apiProfileCatalog.profiles}
          applySettings={applySettings}
          onOpenModelAssignments={openModelAssignments}
        />
      )}

      {activeCategory === "glossary" && (
        <GlossarySettingsSection
          draft={draft}
          apiProfiles={apiProfileCatalog.profiles}
          applySettings={applySettings}
          onClearSettingsError={actions.clearSettingsError}
        />
      )}

      {activeCategory === "api" && (
        <ApiSettingsSection
          settings={draft}
          profiles={apiProfileCatalog.profiles}
          applySettings={applySettings}
          onRefreshSettings={actions.refreshSettings}
          onOpenRecognition={() => requestCategoryChange("recognition")}
          activeTab={apiTab}
          onTabChange={setApiTab}
          onPendingDefaultsChange={setHasPendingModelDefaults}
          asrModels={recognitionModels}
          asrActions={recognitionActions}
          saveState={saveState}
          disabled={captureRequested}
        />
      )}

      {activeCategory === "learning" && (
        <LearningSettingsSection
          settings={draft}
          locale={locale}
          selectionLookupEnabled={draft.dictionary.selection_lookup_enabled}
          dictionaries={dictionaries.sources}
          dictionaryBusy={dictionary.busy}
          dictionaryMessage={dictionary.message}
          dictionaryMessageError={dictionary.messageError}
          dictionaryProgress={dictionary.progress}
          dictionaryFileRef={dictionary.fileInputRef}
          onSelectionLookupChange={(enabled) => applySettings((current) => ({
            ...current,
            dictionary: {
              ...current.dictionary,
              selection_lookup_enabled: enabled,
            },
          }))}
          onChooseDictionary={dictionary.choose}
          onRemoveDictionary={dictionary.remove}
        />
      )}

      {activeCategory === "connections" && (
        <ConnectionSettingsSection
          features={settings.features}
          draft={draft}
          saveState={saveState}
          applySettings={applySettings}
          onTest={actions.testOsc}
          highlightRequest={navigationTarget?.category === "connections" && navigationTarget.highlightText
            ? { text: navigationTarget.highlightText, token: navigationTarget.token }
            : null}
          anki={{
            status: anki.status,
            busy: anki.busy,
            message: anki.message,
            portText: anki.portText,
            portError: anki.portError,
            deckNames: anki.decks,
            modelOptions: anki.models,
            frontFieldOptions: anki.frontFields,
            backFieldOptions: anki.backFields,
            onLoadStatus: anki.loadStatus,
            onSetPortText: anki.setPortText,
            onCommitPort: anki.commitPort,
            onUpdate: anki.update,
          }}
        />
      )}

      {activeCategory === "vision" && (
        <OcrSettingsSection
          vrAvailable={settings.features.vr_overlay && Boolean(capabilities.desktop?.vr.scene_capture.supported)}
          draft={draft}
          profiles={apiProfileCatalog.profiles}
          applySettings={applySettings}
          onManageLocalModels={openLocalModels}
          onOpenModelAssignments={openModelAssignments}
        />
      )}

      {activeCategory === "about" && <AboutSettingsSection version={updater.buildInfo?.version} />}

      {activeCategory === "vr_overlay" && (
        <VrOverlaySettingsSection
          draft={draft}
          os={capabilities.desktop?.os}
          saveState={saveState}
          applySettings={applySettings}
        />
      )}

      <ConfirmDialog
        open={pendingCategorySwitch !== null}
        title={t("settings.modelAssignments.discardPendingTitle")}
        message={t("settings.modelAssignments.discardPendingMessage")}
        confirmLabel={t("common.discardChanges")}
        busy={false}
        onClose={() => setPendingCategorySwitch(null)}
        onConfirm={() => {
          const next = pendingCategorySwitch;
          setPendingCategorySwitch(null);
          if (next) {
            setHasPendingModelDefaults(false);
            setActiveCategory(next);
          }
        }}
      />
    </section>
  );
}
