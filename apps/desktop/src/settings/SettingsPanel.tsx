import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { prefersReducedMotion } from "../shared/app-motion";

import { audioSelectionErrors } from "./settings-validation";
import type { AudioDevice } from "../capture/types";
import type { Health } from "../core-client/types";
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

export function SettingsPanel({
  initialCategory = "system",
  navigationTarget = null,
  settings,
  health,
  playerAudioStart,
  interfaceScale,
  devices,
  devicesReady,
  devicesError = false,
  onStartMicrophoneTest,
  onStopMicrophoneTest,
  dictionaries,
  disabled,
  modelStatus,
  onRefresh,
  onRefreshSettings,
  onImportDictionary,
  onDeleteDictionary,
  onModelsChanged,
  onInterfaceScaleChange,
  onSave,
  onClearSettingsError,
  onTestOsc,
  onStartOnboarding,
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
  health: Health | null;
  playerAudioStart?: PlayerAudioStart;
  interfaceScale: number;
  devices: AudioDevice[];
  devicesReady: boolean;
  devicesError?: boolean;
  onStartMicrophoneTest: () => Promise<void>;
  onStopMicrophoneTest: () => Promise<void>;
  dictionaries: DictionarySource[];
  disabled: boolean;
  modelStatus: string;
  onRefresh: () => Promise<void>;
  onRefreshSettings: () => Promise<void>;
  onImportDictionary: (
    file: File,
    onProgress?: (progress: number) => void,
  ) => Promise<DictionarySource>;
  onDeleteDictionary: (id: number) => Promise<void>;
  onModelsChanged: () => Promise<void>;
  onInterfaceScaleChange: (value: number) => void;
  onSave: SettingsSaveHandler;
  onClearSettingsError?: () => void;
  onTestOsc: () => Promise<void>;
  onStartOnboarding: () => void;
  updater: AppUpdaterState;
}) {
  const { t, i18n } = useTranslation();
  const capabilities = usePlatformCapabilities();
  const locale = i18n.resolvedLanguage ?? "en-US";
  const surfaceRef = useRef<HTMLElement>(null);
  const [requestedCategory, setActiveCategory] = useState<SettingsCategory>(initialCategory);
  const [apiTab, setApiTab] = useState<ApiSettingsTab>("models");
  const activeCategory = resolveSettingsCategory(requestedCategory, settings.features);
  useEffect(() => {
    if (activeCategory !== requestedCategory) setActiveCategory(activeCategory);
  }, [activeCategory, requestedCategory]);
  useEffect(() => {
    if (!navigationTarget) return;
    setActiveCategory(navigationTarget.category);
    if (navigationTarget.apiTab) setApiTab(navigationTarget.apiTab);
  }, [navigationTarget]);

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
  const draftController = useSettingsDraft(settings, onSave);
  const desktop = useDesktopPreferences();
  const asr = useAsrModels({
    active: activeCategory === "recognition" || (activeCategory === "api" && apiTab === "local"),
    settings,
    onModelsChanged,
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
    onImport: onImportDictionary,
    onDelete: onDeleteDictionary,
  });

  const { draft, saveState } = draftController;
  const applySettings: ApplySettings = (update, afterSave, afterError) => draftController.applySettings(
    (current) => applyModelDefaults(update(current)), afterSave, afterError,
  );
  const sessionTranslation = health?.language_session && health.language_session.kind !== "global"
    ? health.language_session.translation : draft.translation;

  const outputDevices = devices.filter((device) => device.is_loopback);
  const microphoneDevices = devices.filter((device) => !device.is_loopback);
  const deviceErrors = devicesReady
    ? audioSelectionErrors(draft, devices, (key) => t(key))
    : [];

  const debugRows = createDebugRows({
    draft,
    modelStatus,
    disabled,
    outputDeviceCount: outputDevices.length,
    microphoneDeviceCount: microphoneDevices.length,
    dictionaryCount: dictionaries.length,
    locale,
    t,
  });

  return (
    <section className="settings-surface" ref={surfaceRef}>
      <SettingsTabBar
        activeCategory={activeCategory}
        visibleCategories={visibleSettingsCategories(settings.features)}
        onChange={setActiveCategory}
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
          onInterfaceScaleChange={onInterfaceScaleChange}
          onUpdateUiLanguage={desktop.updateUiLanguage}
          onboardingDisabled={health?.capture_requested ?? false}
          onStartOnboarding={onStartOnboarding}
          locale={locale}
          draft={draft}
          applySettings={applySettings}
          updater={updater}
          transcriptionRunning={health?.capture_requested ?? false}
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
        <CaptureSettingsSection
          draft={draft}
          playerAudioStatus={health?.network_capture ?? health?.player_audio}
          playerAudioStart={playerAudioStart}
          chatboxStatus={health?.vrchat_chatbox}
          translation={sessionTranslation}
          profiles={apiProfileCatalog.profiles}
          onOpenTranslation={() => setActiveCategory("translation")}
          devices={devices}
          devicesReady={devicesReady}
          devicesError={devicesError}
          microphoneRunning={Boolean(health?.capture_running && health.microphone_device)}
          transcriptionRunning={health?.capture_requested ?? false}
          microphoneTestRunning={health?.microphone_test_running ?? false}
          deviceErrors={deviceErrors}
          outputDevices={outputDevices}
          microphoneDevices={microphoneDevices}
          saveState={saveState}
          onRefresh={onRefresh}
          applySettings={applySettings}
          onStartMicrophoneTest={onStartMicrophoneTest}
          onStopMicrophoneTest={onStopMicrophoneTest}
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
          onClearSettingsError={onClearSettingsError}
        />
      )}

      {activeCategory === "api" && (
        <ApiSettingsSection
          settings={draft}
          profiles={apiProfileCatalog.profiles}
          applySettings={applySettings}
          onRefreshSettings={onRefreshSettings}
          onOpenRecognition={() => setActiveCategory("recognition")}
          activeTab={apiTab}
          onTabChange={setApiTab}
          asrModels={recognitionModels}
          asrActions={recognitionActions}
          saveState={saveState}
          disabled={disabled}
        />
      )}

      {activeCategory === "learning" && (
        <LearningSettingsSection
          settings={draft}
          locale={locale}
          selectionLookupEnabled={draft.dictionary.selection_lookup_enabled}
          dictionaries={dictionaries}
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
          health={health}
          saveState={saveState}
          applySettings={applySettings}
          onTest={onTestOsc}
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
    </section>
  );
}
