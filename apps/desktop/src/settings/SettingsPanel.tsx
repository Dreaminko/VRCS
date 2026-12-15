import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";

import { prefersReducedMotion } from "../app/app-motion";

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
import { ApiSettingsSection } from "./sections/ApiSettingsSection";
import type { ApiSettingsTab } from "./sections/ApiSettingsSection";
import { CaptureSettingsSection } from "./sections/CaptureSettingsSection";
import { GlossarySettingsSection } from "./sections/GlossarySettingsSection";
import { LearningSettingsSection } from "./sections/LearningSettingsSection";
import { RecognitionSettingsSection } from "./sections/RecognitionSettingsSection";
import { ConnectionSettingsSection } from "./sections/ConnectionSettingsSection";
import { AboutSettingsSection } from "./sections/AboutSettingsSection";
import { SystemSettingsSection } from "./sections/SystemSettingsSection";
import { TranslationSettingsSection } from "./sections/TranslationSettingsSection";
import { OcrSettingsSection } from "./sections/OcrSettingsSection";
import { VrOverlaySettingsSection } from "./sections/VrOverlaySettingsSection";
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
    const targetText = navigationTarget?.highlightText?.trim().toLocaleLowerCase();
    if (!targetText) return;
    let clearTimer: number | undefined;
    let retryTimer: number | undefined;
    let highlighted: HTMLElement | null = null;

    const locateAndHighlight = (allowRetry: boolean) => {
      const panel = document.getElementById(`settings-panel-${activeCategory}`);
      if (!panel) {
        if (allowRetry) retryTimer = window.setTimeout(() => locateAndHighlight(false), 80);
        return;
      }
      const findMatch = (selector: string): HTMLElement | null => {
        let partial: HTMLElement | null = null;
        for (const el of panel.querySelectorAll<HTMLElement>(selector)) {
          const text = el.textContent?.trim().toLocaleLowerCase();
          if (text === targetText) return el;
          if (!partial && text && text.includes(targetText)) partial = el;
        }
        return partial;
      };
      const matched = findMatch("strong, label, h2, h3, h4, .preference-toggle-title")
        ?? findMatch("span");
      if (!matched) {
        if (allowRetry) retryTimer = window.setTimeout(() => locateAndHighlight(false), 80);
        return;
      }
      const container = matched.closest<HTMLElement>(
        ".preference-toggle, .field, .settings-row, .settings-card, .section-heading",
      ) ?? matched;
      container.scrollIntoView({
        behavior: prefersReducedMotion() ? "auto" : "smooth",
        block: "center",
      });
      container.classList.remove("settings-search-highlight");
      void container.offsetWidth;
      container.classList.add("settings-search-highlight");
      highlighted = container;
      clearTimer = window.setTimeout(() => {
        container.classList.remove("settings-search-highlight");
      }, 1600);
    };

    const frame = window.requestAnimationFrame(() => locateAndHighlight(true));
    return () => {
      window.cancelAnimationFrame(frame);
      if (retryTimer !== undefined) window.clearTimeout(retryTimer);
      if (clearTimer !== undefined) window.clearTimeout(clearTimer);
      highlighted?.classList.remove("settings-search-highlight");
    };
  }, [activeCategory, navigationTarget]);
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
    <section className="settings-surface">
      <SettingsTabBar activeCategory={activeCategory} visibleCategories={visibleSettingsCategories(settings.features)} onChange={setActiveCategory} />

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
        <OcrSettingsSection vrAvailable={settings.features.vr_overlay && Boolean(capabilities.desktop?.vr.scene_capture.supported)} draft={draft}
          profiles={apiProfileCatalog.profiles} applySettings={applySettings}
          onManageLocalModels={openLocalModels} />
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
