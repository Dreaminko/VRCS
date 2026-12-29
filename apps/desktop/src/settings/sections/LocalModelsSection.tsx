import { Cpu, RefreshCw } from "lucide-react";
import { useTranslation } from "react-i18next";

import type {
  ApplySettings,
  RecognitionActions,
  RecognitionModels,
  SaveState,
} from "../settings-types";
import type { Settings } from "../types";
import { OcrModelManagerPanel } from "../ocr/OcrModelManagerPanel";
import { RubyDictionaryManagerPanel } from "../ruby/RubyDictionaryManagerPanel";
import { useRubyAssets } from "../../ruby/useRubyAssets";
import { CustomLocalModelsPanel } from "../local-llama/CustomLocalModelsPanel";
import { LlamaRuntimePanel } from "../local-llama/LlamaRuntimePanel";
import { ModelDirectorySetting } from "../recognition/ModelDirectorySetting";
import { ModelManagerPanel } from "../recognition/ModelManagerPanel";
import { LocalTranslationPanel } from "../translation/LocalTranslationPanel";
import { CapabilitySection, usePlatformCapabilities } from "../../core-client/capabilities";
import { Select } from "../SettingsControls";
import { buildGpuSelectOptions, useLocalGpuInventory } from "../local-gpu";

export function LocalModelsSection({
  settings,
  locale,
  disabled,
  saveState,
  models,
  actions,
  applySettings,
}: {
  settings: Settings;
  locale: string;
  disabled: boolean;
  saveState: SaveState;
  models: RecognitionModels;
  actions: RecognitionActions;
  applySettings?: ApplySettings;
}) {
  const { t } = useTranslation();
  const { core } = usePlatformCapabilities();
  const { inventory: gpuInventory, loading: gpuLoading, refresh: refreshGpus } = useLocalGpuInventory();
  const globalGpuPreference = settings.local_inference?.gpu_preference ?? "auto";
  const allKnownGpus = gpuInventory.vulkan.length > 0 ? gpuInventory.vulkan : gpuInventory.directml;
  const qwenDownloading = models.qwen.some((model) =>
    model.status === "downloading" || model.status === "verifying");
  const runtimeInstalling = models.qwenRuntime?.installation
    && ["downloading", "verifying"].includes(models.qwenRuntime.installation.status);
  const rubyAssets = useRubyAssets(true);
  const rubyDownloading = rubyAssets.asset?.state === "downloading";
  return <div className="model-assignments-section local-models-section settings-section-active">
    <div className="local-model-category local-environment-card">
      <div className="local-environment-item global-model-directory">
        <ModelDirectorySetting
          directoryText={models.directoryText}
          saveState={saveState}
          disabled={disabled}
          busy={Boolean(qwenDownloading || runtimeInstalling || rubyDownloading)}
          title={t("settings.modelAssignments.globalModelDirectory")}
          description={t("settings.modelAssignments.globalModelDirectoryDescription")}
          onSetDirectoryText={actions.setModelDirectoryText}
          onUpdateDirectory={actions.updateModelDirectory}
          onChooseDirectory={actions.chooseModelDirectory}
        />
      </div>
      {applySettings && (
        <div className="local-environment-item local-gpu-setting-row settings-row">
          <div className="local-gpu-setting-title">
            <Cpu size={16} aria-hidden="true" />
            <strong>{t("settings.localGpu.defaultDevice")}</strong>
          </div>
          <div className="local-gpu-controls local-gpu-select-row">
            <Select
              label={t("settings.localGpu.defaultDevice")}
              hideLabel
              value={globalGpuPreference}
              options={buildGpuSelectOptions(allKnownGpus, t, { currentValue: globalGpuPreference })}
              disabled={disabled}
              onChange={(gpu_preference) => applySettings((current) => ({
                ...current,
                local_inference: { ...current.local_inference, gpu_preference },
              }))}
            />
            <button
              className="secondary-button local-gpu-refresh-button"
              type="button"
              aria-label={t("common.refresh")}
              data-tooltip={t("common.refresh")}
              disabled={disabled || gpuLoading}
              onClick={() => void refreshGpus(true)}
            >
              <RefreshCw size={14} className={gpuLoading ? "spinning" : undefined} />
            </button>
          </div>
        </div>
      )}
      <div className="local-environment-item local-runtime-item">
        <CapabilitySection capability={core?.inference.local_llama ?? core?.inference.qwen_cpu}>
          <LlamaRuntimePanel
            compact
            runtime={models.qwenRuntime}
            loading={models.qwenLoading}
            error={models.qwenMessage}
            onRetry={actions.retryQwenModels}
            locale={locale}
            disabled={disabled}
            onDownload={actions.downloadQwenRuntime}
            onCancelDownload={actions.cancelQwenRuntimeDownload}
          />
        </CapabilitySection>
      </div>
    </div>

    <div className="local-model-category local-managed-models-card">
      <div className="local-managed-group">
        <CapabilitySection capability={core?.inference.qwen_cpu}>
          <ModelManagerPanel
            qwen={{
              models: models.qwen,
              ready: models.qwenReady,
              loading: models.qwenLoading,
              message: models.qwenMessage,
              selectedId: settings.asr.backend === "qwen_local_managed"
                ? settings.asr.managed_qwen.package_id
                : null,
              onRetry: actions.retryQwenModels,
              onDownload: actions.downloadQwenModel,
              onCancel: actions.cancelQwenDownload,
              onRemove: actions.removeQwenModel,
            }}
            title={t("settings.recognition.qwenModels")}
            locale={locale}
            disabled={disabled}
            directoryText={models.directoryText}
            saveState={saveState}
            onSetDirectoryText={actions.setModelDirectoryText}
            onUpdateDirectory={actions.updateModelDirectory}
            onChooseDirectory={actions.chooseModelDirectory}
            showDirectory={false}
          />
        </CapabilitySection>
      </div>
      <div className="local-managed-group">
        <CapabilitySection capability={core?.inference.local_translation}>
          <LocalTranslationPanel
            locale={locale}
            disabled={disabled}
            runtimeUpdateAvailable={Boolean(models.qwenRuntime?.installation.update_available)}
            hideRuntimeRow
            runtimeAvailable={Boolean(models.qwenRuntime?.available)}
            localTranslation={settings.local_translation}
            globalGpuPreference={globalGpuPreference}
            onUpdateLocalTranslation={applySettings
              ? (local_translation) => applySettings((current) => ({ ...current, local_translation }))
              : undefined}
          />
        </CapabilitySection>
      </div>
      {settings.features.ocr && (
        <div className="local-managed-group">
          <OcrModelManagerPanel locale={locale} disabled={disabled} />
        </div>
      )}
      <div className="local-managed-group">
        <RubyDictionaryManagerPanel locale={locale} disabled={disabled} rubyAssets={rubyAssets} />
      </div>
    </div>

    <div className="local-model-category local-custom-models-card">
      <CapabilitySection capability={core?.inference.local_llama}>
        <CustomLocalModelsPanel
          locale={locale}
          disabled={disabled}
          hideRuntimeRow
          runtimeAvailable={Boolean(models.qwenRuntime?.available)}
        />
      </CapabilitySection>
    </div>
  </div>;
}
