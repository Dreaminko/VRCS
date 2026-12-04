import { lazy, Suspense, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";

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
import type { ApiSettingsTab } from "./sections/ApiSettingsSection";
import { SystemSettingsSection } from "./sections/SystemSettingsSection";

const ApiSettingsSection = lazy(() => import("./sections/ApiSettingsSection").then((m) => ({ default: m.ApiSettingsSection })));
const CaptureSettingsSection = lazy(() => import("./sections/CaptureSettingsSection").then((m) => ({ default: m.CaptureSettingsSection })));
const GlossarySettingsSection = lazy(() => import("./sections/GlossarySettingsSection").then((m) => ({ default: m.GlossarySettingsSection })));
const LearningSettingsSection = lazy(() => import("./sections/LearningSettingsSection").then((m) => ({ default: m.LearningSettingsSection })));
const RecognitionSettingsSection = lazy(() => import("./sections/RecognitionSettingsSection").then((m) => ({ default: m.RecognitionSettingsSection })));
const ConnectionSettingsSection = lazy(() => import("./sections/ConnectionSettingsSection").then((m) => ({ default: m.ConnectionSettingsSection })));
const AboutSettingsSection = lazy(() => import("./sections/AboutSettingsSection").then((m) => ({ default: m.AboutSettingsSection })));
const TranslationSettingsSection = lazy(() => import("./sections/TranslationSettingsSection").then((m) => ({ default: m.TranslationSettingsSection })));
const OcrSettingsSection = lazy(() => import("./sections/OcrSettingsSection").then((m) => ({ default: m.OcrSettingsSection })));
const VrOverlaySettingsSection = lazy(() => import("./sections/VrOverlaySettingsSection").then((m) => ({ default: m.VrOverlaySettingsSection })));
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
        <Suspense fallback={<div className="empty-state" role="status"><p>{t("common.loading")}</p></div>}>
          <RecognitionSettingsSection
          draft={draft}
          apiProfiles={apiProfileCatalog.profiles}
          providerDefinitions={apiProfileCatalog.providerDefinitions}
          modelStatus={modelStatus}
          models={recognitionModels}
          actions={recognitionActions}
          onManageLocalModels={openLocalModels}
        />
        </Suspense>
      )}

      {activeCategory === "audio" && (
        <Suspense fallback={<div className="empty-state" role="status"><p>{t("common.loading")}</p></div>}>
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
        </Suspense>
      )}

      {activeCategory === "translation" && (
        <Suspense fallback={<div className="empty-state" role="status"><p>{t("common.loading")}</p></div>}>
        <TranslationSettingsSection
          draft={draft}
          apiProfiles={apiProfileCatalog.profiles}
          applySettings={applySettings}
          onOpenModelAssignments={openModelAssignments}
        />
        </Suspense>
      )}

      {activeCategory === "glossary" && (
        <Suspense fallback={<div className="empty-state" role="status"><p>{t("common.loading")}</p></div>}>
        <GlossarySettingsSection
          draft={draft}
          applySettings={applySettings}
          onClearSettingsError={onClearSettingsError}
        />
        </Suspense>
      )}

      {activeCategory === "api" && (
        <Suspense fallback={<div className="empty-state" role="status"><p>{t("common.loading")}</p></div>}>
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
        </Suspense>
      )}

      {activeCategory === "learning" && (
        <Suspense fallback={<div className="empty-state" role="status"><p>{t("common.loading")}</p></div>}>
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
        </Suspense>
      )}

      {activeCategory === "connections" && (
        <Suspense fallback={<div className="empty-state" role="status"><p>{t("common.loading")}</p></div>}>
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
        </Suspense>
      )}

      {activeCategory === "vision" && (
        <Suspense fallback={<div className="empty-state" role="status"><p>{t("common.loading")}</p></div>}>
        <OcrSettingsSection vrAvailable={settings.features.vr_overlay && Boolean(capabilities.desktop?.vr.scene_capture.supported)} draft={draft}
          profiles={apiProfileCatalog.profiles} applySettings={applySettings}
          onManageLocalModels={openLocalModels} />
        </Suspense>
      )}

      {activeCategory === "about" && (
        <Suspense fallback={<div className="empty-state" role="status"><p>{t("common.loading")}</p></div>}>
          <AboutSettingsSection version={updater.buildInfo?.version} />
        </Suspense>
      )}

      {activeCategory === "vr_overlay" && (
        <Suspense fallback={<div className="empty-state" role="status"><p>{t("common.loading")}</p></div>}>
        <VrOverlaySettingsSection
          draft={draft}
          os={capabilities.desktop?.os}
          saveState={saveState}
          applySettings={applySettings}
        />
        </Suspense>
      )}
    </section>
  );
}
