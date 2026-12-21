import { AudioLines, HardDrive, Languages } from "lucide-react";
import { useTranslation } from "react-i18next";

import {
  MANAGED_QWEN_RECOGNITION_SOURCE,
  currentRecognitionProfile,
  currentRecognitionService,
  liveTranslationServiceName,
  recognitionServicesForProfile,
} from "../../providers/recognition-services";
import { ProviderIconBadge } from "../../providers/ProviderIconBadge";
import type {
  ApiProfileView,
  ProviderDefinition,
} from "../../providers/types";
import type { Settings } from "../types";
import { CloudProviderSettings } from "../recognition/CloudProviderSettings";
import { ManagedQwenSettings } from "../recognition/ManagedQwenSettings";
import { RecognitionLanguagesGroup } from "../recognition/RecognitionLanguageSelect";
import { VadSettings } from "../recognition/VadSettings";
import { createRecognitionSourceOptions, recognitionSourceValue } from "../settings-derived";
import type { RecognitionActions, RecognitionModels } from "../settings-types";
import { DropdownField } from "../../shared/ui/DropdownField";
import { CapabilityNotice, usePlatformCapabilities } from "../../core-client/capabilities";

const KNOWN_RUNTIME_STATUSES = new Set(["not_loaded", "loading", "ready", "error", "unknown"]);

export function RecognitionSettingsSection({
  draft,
  apiProfiles,
  providerDefinitions,
  modelStatus,
  models,
  actions,
  onManageLocalModels,
}: {
  draft: Settings;
  apiProfiles: ApiProfileView[];
  providerDefinitions: ProviderDefinition[];
  modelStatus: string;
  models: RecognitionModels;
  actions: RecognitionActions;
  onManageLocalModels?: () => void;
}) {
  const { t } = useTranslation();
  const { core } = usePlatformCapabilities();
  const usesManagedQwen = draft.asr.backend === "qwen_local_managed";
  const localizedModelStatus = KNOWN_RUNTIME_STATUSES.has(modelStatus)
    ? t(`settings.recognition.runtimeStatus.${modelStatus}`)
    : modelStatus;
  const recognitionSource = recognitionSourceValue(draft.asr);
  const sourceOptions = createRecognitionSourceOptions({
    asr: draft.asr,
    apiProfiles,
    qwenSupported: Boolean(core?.inference.qwen_cpu.supported),
    labels: {
      managedQwen: t("settings.recognition.managedQwenSource"),
      qwenUnavailable: t("platform.qwen_unavailable"),
      selectApiProfile: t("settings.recognition.selectApiProfile"),
      unavailable: t("settings.modelAssignments.unavailable"),
    },
  }).map((option) => {
    if (option.value === MANAGED_QWEN_RECOGNITION_SOURCE) {
      return {
        ...option,
        icon: <ProviderIconBadge provider="qwen_local" label={option.label} />,
      };
    }
    const matchedProfile = apiProfiles.find((profile) => profile.id === option.value);
    if (!matchedProfile) return option;
    return {
      ...option,
      icon: (
        <ProviderIconBadge
          provider={matchedProfile.provider}
          label={matchedProfile.provider_display_name || matchedProfile.name}
        />
      ),
    };
  });
  const selectedProfile = usesManagedQwen ? undefined : currentRecognitionProfile(draft.asr, apiProfiles);
  const services = usesManagedQwen ? [] : recognitionServicesForProfile(selectedProfile, providerDefinitions);
  const service = usesManagedQwen
    ? undefined
    : (currentRecognitionService(draft.asr, selectedProfile, providerDefinitions) ?? services[0]);
  const languageMode = usesManagedQwen
    ? "single"
    : (service?.recognition_language_mode ?? (liveTranslationServiceName(service?.id) ? "auto_only" : "single"));
  const languageModel = usesManagedQwen
    ? undefined
    : (service ? (draft.asr.service_settings[service.id]?.model ?? service.models[0] ?? "") : "");
  const supportedLanguages = usesManagedQwen ? undefined : service?.recognition_languages;

  return (
    <div className="settings-section settings-section-active recognition-section" id="settings-panel-recognition" role="tabpanel" aria-labelledby="settings-tab-recognition">
      <div className="section-heading">
        <div><AudioLines size={18} /><h2>{t("settings.recognition.title")}</h2>{usesManagedQwen && <span className="status-chip">{t("settings.recognition.status", { status: localizedModelStatus })}</span>}</div>
        {usesManagedQwen && onManageLocalModels && <button className="secondary-button" type="button"
          onClick={onManageLocalModels}>
          <HardDrive size={15} />{t("settings.modelAssignments.manageLocalModels")}
        </button>}
      </div>
      {usesManagedQwen && <CapabilityNotice capability={core?.inference.qwen_cpu} />}
      <div className="recognition-config">
        <div className="recognition-config-row recognition-source-row">
          <div className="recognition-config-title">
            <Languages size={17} />
            <span><strong>{t("settings.recognition.source")}</strong></span>
          </div>
          <div className="recognition-config-fields">
            <div className="field">
              <DropdownField
                label={t("settings.recognition.source")}
                value={recognitionSource}
                floating
                searchable
                searchPlaceholder={t("settings.recognition.sourceSearchPlaceholder")}
                emptyLabel={t("settings.recognition.sourceEmpty")}
                options={sourceOptions}
                disabled={false}
                onChange={(value) => { if (value) actions.updateRecognitionSource(value); }}
              />
            </div>
          </div>
        </div>
        {!usesManagedQwen && (
          <CloudProviderSettings
            draft={draft}
            apiProfiles={apiProfiles}
            providerDefinitions={providerDefinitions}
            disabled={false}
            onUpdateAsr={actions.updateAsr}
            onSelectService={actions.updateRecognitionService}
          />
        )}
        {usesManagedQwen && <ManagedQwenSettings
          draft={draft}
          models={models.qwen}
          ready={models.qwenReady}
          runtime={models.qwenRuntime}
          disabled={!core?.inference.qwen_cpu.supported}
          onUpdateQwen={actions.updateManagedQwen}
        />}
        <div className="recognition-config-row">
          <div className="recognition-config-title">
            <Languages size={17} />
            <span><strong>{t("settings.recognition.recognitionLanguage")}</strong></span>
          </div>
          <div className="recognition-config-fields">
            <RecognitionLanguagesGroup
              speakerLanguages={draft.asr.speaker_languages}
              microphoneLanguages={draft.asr.microphone_languages}
              mode={languageMode}
              model={languageModel}
              disabled={usesManagedQwen ? !core?.inference.qwen_cpu.supported : false}
              supportedLanguages={supportedLanguages}
              onChangeSpeaker={(value) => actions.updateAsr("speaker_languages", value)}
              onChangeMicrophone={(value) => actions.updateAsr("microphone_languages", value)}
            />
          </div>
        </div>
        <VadSettings vad={draft.vad} backend={draft.asr.backend} service={service} disabled={false} onUpdate={actions.updateVad} />
      </div>
    </div>
  );
}
