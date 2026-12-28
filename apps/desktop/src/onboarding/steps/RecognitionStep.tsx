import { Check, ChevronRight, Cloud, HardDrive, KeyRound, RefreshCw, ShieldCheck } from "lucide-react";
import { useTranslation } from "react-i18next";

import type { ApiProfileEditorDraft } from "../../providers/api-profile-draft";
import { ApiProfileEditor } from "../../settings/api/ApiProfileEditor";
import type { useAsrModels } from "../../settings/hooks/useAsrModels";
import type { SettingsDraftController } from "../../settings/hooks/useSettingsDraft";
import { ManagedQwenSettings } from "../../settings/recognition/ManagedQwenSettings";
import { ModelManagerPanel } from "../../settings/recognition/ModelManagerPanel";
import { Select } from "../../settings/SettingsControls";
import { ALIBABA_FREE_TIER_ERROR, AlibabaQuotaHelp } from "../../providers/AlibabaQuotaHelp";
import { ProviderIconBadge } from "../../providers/ProviderIconBadge";
import type { useApiProfiles } from "../../settings/useApiProfiles";
import type {
  ApiProfileView,
  ProviderServiceDefinition,
} from "../../providers/types";
import type { RecognitionMode } from "../onboarding-types";
import { hasRecognitionProfileCredential } from "../onboarding-helpers";
import { CapabilityNotice, CapabilitySection, usePlatformCapabilities } from "../../core-client/capabilities";
import { InlineAlert } from "../../shared/ui/InlineAlert";

type AsrModelsController = ReturnType<typeof useAsrModels>;
type ApiProfilesController = ReturnType<typeof useApiProfiles>;

export function RecognitionStep({
  recognitionMode,
  operationBusy,
  recognitionProfiles,
  recognitionServices,
  selectedProfileId,
  selectedServiceId,
  testedSelectionId,
  selectedProfile,
  selectedService,
  apiEditor,
  apiProfiles,
  draftController,
  asr,
  localReady,
  locale,
  busy,
  onSetRecognitionMode,
  onSelectProfile,
  onSelectService,
  onAddApiProfile,
  onChangeApiEditor,
  onSaveApiEditor,
  onCancelApiEditor,
  onTestAndApplyCloud,
}: {
  recognitionMode: RecognitionMode;
  operationBusy: boolean;
  recognitionProfiles: ApiProfileView[];
  recognitionServices: ProviderServiceDefinition[];
  selectedProfileId: string;
  selectedServiceId: string;
  testedSelectionId: string;
  selectedProfile: ApiProfileView | undefined;
  selectedService: ProviderServiceDefinition | undefined;
  apiEditor: ApiProfileEditorDraft | null;
  apiProfiles: ApiProfilesController;
  draftController: SettingsDraftController;
  asr: AsrModelsController;
  localReady: boolean;
  locale: string;
  busy: boolean;
  onSetRecognitionMode: (mode: RecognitionMode) => void;
  onSelectProfile: (profileId: string) => void;
  onSelectService: (serviceId: string) => void;
  onAddApiProfile: () => void;
  onChangeApiEditor: (draft: ApiProfileEditorDraft) => void;
  onSaveApiEditor: () => void;
  onCancelApiEditor: () => void;
  onTestAndApplyCloud: () => void;
}) {
  const { t } = useTranslation();
  const { core } = usePlatformCapabilities();
  const selectionId = selectedProfile && selectedService
    ? `${selectedProfile.id}:${selectedService.id}`
    : "";
  const connectionReady = Boolean(selectionId && testedSelectionId === selectionId);
  const selectedFeedback = selectedProfile ? apiProfiles.rowFeedback[selectedProfile.id] : undefined;
  const showSelectedFeedback = Boolean(
    !apiEditor
    && selectedFeedback?.message
    && selectedFeedback.message !== apiProfiles.message,
  );
  const showCatalogRetry = !apiProfiles.loading && Boolean(apiProfiles.catalogError);

  return (
    <div className="onboarding-step-content">
      <div className="onboarding-intro"><p>{t("onboarding.recognition.description")}</p></div>
      <div className="onboarding-choice-grid">
        <button className={`onboarding-choice ${recognitionMode === "cloud" ? "selected" : ""}`} type="button" aria-pressed={recognitionMode === "cloud"} disabled={operationBusy} onClick={() => onSetRecognitionMode("cloud")}>
          <Cloud size={23} /><span><strong>{t("onboarding.recognition.cloud")}</strong><small>{t("onboarding.recognition.cloudDescription")}</small></span><i>{recognitionMode === "cloud" && <Check size={14} />}</i>
        </button>
        <button className={`onboarding-choice ${recognitionMode === "local" ? "selected" : ""}`} type="button" aria-pressed={recognitionMode === "local"} disabled={operationBusy || !core?.inference.qwen_cpu.supported} title={!core?.inference.qwen_cpu.supported ? t("platform.qwen_unavailable") : undefined} onClick={() => onSetRecognitionMode("local")}>
          <HardDrive size={23} /><span><strong>{t("onboarding.recognition.local")}</strong><small>{t("onboarding.recognition.localDescription")}</small></span><i>{recognitionMode === "local" && <Check size={14} />}</i>
        </button>
      </div>
      {recognitionMode !== "local" && !core?.inference.qwen_cpu.supported && <CapabilityNotice capability={core?.inference.qwen_cpu} />}

      {recognitionMode === "cloud" ? (
        <div className="onboarding-config-panel">
          <div className="onboarding-panel-heading"><KeyRound size={18} /><div><strong>{t("onboarding.recognition.cloudSetup")}</strong><small>{t(core?.credentials.supported ? "settings.apiManagement.securityNotice" : "platform.credentials_unavailable")}</small></div></div>
          {recognitionProfiles.length > 0 && !apiEditor && (
            <div className="onboarding-profile-select">
              <Select
                label={t("settings.recognition.selectApiProfile")}
                value={selectedProfileId}
                options={recognitionProfiles.map((profile) => ({
                  value: profile.id,
                  label: `${profile.name} · ${hasRecognitionProfileCredential(profile) ? t("settings.apiManagement.configured") : t("settings.apiManagement.notConfigured")}`,
                  icon: <ProviderIconBadge provider={profile.provider} label={profile.provider_display_name || profile.name} />,
                }))}
                disabled={operationBusy}
                onChange={onSelectProfile}
              />
              <button className="secondary-button" type="button" disabled={operationBusy} onClick={onAddApiProfile}>
                {t("onboarding.recognition.addAnother")}
              </button>
            </div>
          )}
          {selectedProfile && recognitionServices.length > 0 && !apiEditor && (
            <Select
              label={t("settings.recognition.cloudService")}
              value={selectedServiceId}
              options={recognitionServices.map((service) => ({
                value: service.id,
                label: service.display_name,
                description: service.recognition_transport
                  ? t(`settings.recognition.transports.${service.recognition_transport}`)
                  : undefined,
              }))}
              disabled={operationBusy}
              onChange={onSelectService}
            />
          )}
          {!apiEditor && recognitionProfiles.length === 0 && (
            <button className="onboarding-empty-action" type="button" disabled={operationBusy || apiProfiles.loading || apiProfiles.providerDefinitions.length === 0} onClick={onAddApiProfile}>
              <KeyRound size={19} /><span><strong>{t("onboarding.recognition.addApi")}</strong><small>{t(core?.credentials.supported ? "onboarding.recognition.addApiDescription" : "platform.credentials_unavailable")}</small></span><ChevronRight size={18} />
            </button>
          )}
          {apiEditor && (
            <ApiProfileEditor
              draft={apiEditor}
              saving={apiProfiles.busy === "create"}
              error={apiProfiles.editorError}
              errorField={apiProfiles.editorErrorField}
              providerDefinitions={apiProfiles.providerDefinitions}
              requireCredential
              requiredCapability="speech_to_text"
              onChange={onChangeApiEditor}
              onSave={onSaveApiEditor}
              onCancel={onCancelApiEditor}
            />
          )}
          {selectedProfile && selectedService && !apiEditor && (
            <>
              <div className={`onboarding-connection ${connectionReady ? "ready" : ""}`}>
                <span className="recognition-runtime-dot" />
                <div><strong>{selectedService.display_name}</strong><small>{connectionReady ? t("onboarding.recognition.connectionReady") : t("onboarding.recognition.testRequired")}</small></div>
                <button className="primary-button" type="button" disabled={operationBusy || !hasRecognitionProfileCredential(selectedProfile)} onClick={onTestAndApplyCloud}>
                  {busy ? <RefreshCw className="spin" size={15} /> : <ShieldCheck size={15} />}
                  {t("settings.apiManagement.testAsr")}
                </button>
              </div>
            </>
          )}
          {showSelectedFeedback && selectedFeedback && (
            selectedFeedback.failed ? (
              <InlineAlert tone="error" compact>
                {selectedFeedback.message}
              </InlineAlert>
            ) : (
              <p className="onboarding-feedback" role="status">
                {selectedFeedback.message}
              </p>
            )
          )}
          {selectedProfile && !apiEditor && selectedFeedback?.code === ALIBABA_FREE_TIER_ERROR && (
            <AlibabaQuotaHelp
              detail={selectedFeedback.detail}
              region={selectedProfile.region}
              provider={selectedProfile.provider}
              onChangeSource={() => (
                core?.inference.qwen_cpu.supported
                  ? onSetRecognitionMode("local")
                  : onAddApiProfile()
              )}
            />
          )}
          {showCatalogRetry && (
            <InlineAlert
              tone="error"
              compact
              actionLabel={t("common.retry")}
              onAction={() => void apiProfiles.retryCatalog()}
            >
              {apiProfiles.catalogError}
            </InlineAlert>
          )}
          {apiProfiles.message && !(apiProfiles.messageIsError && showCatalogRetry) && (
            apiProfiles.messageIsError ? (
              <InlineAlert tone="error" compact>
                {apiProfiles.message}
              </InlineAlert>
            ) : (
              <p className="onboarding-feedback" role="status">
                {apiProfiles.message}
              </p>
            )
          )}
        </div>
      ) : (
        <div className="onboarding-local-panel">
          <CapabilitySection capability={core?.inference.qwen_cpu}>
          <ManagedQwenSettings
            draft={draftController.draft}
            models={asr.qwenModels}
            ready={asr.qwenModelsReady}
            runtime={asr.qwenRuntime}
            disabled={operationBusy}
            onUpdateQwen={asr.updateManagedQwen}
            onDownloadRuntime={asr.downloadQwenRuntime}
            onCancelRuntimeDownload={asr.cancelQwenRuntimeDownload}
          />
          <ModelManagerPanel
            qwen={{
              models: asr.qwenModels,
              ready: asr.qwenModelsReady,
              loading: asr.qwenModelsLoading,
              message: asr.qwenMessage,
              selectedId: draftController.draft.asr.managed_qwen.package_id,
              onRetry: asr.retryQwenModels,
              onDownload: asr.downloadQwenModel,
              onCancel: asr.cancelQwenDownload,
              onRemove: asr.removeQwenModel,
            }}
            locale={locale}
            disabled={operationBusy}
            directoryText={asr.modelDirectoryText}
            saveState={draftController.saveState}
            onSetDirectoryText={asr.setModelDirectoryText}
            onUpdateDirectory={asr.updateModelDirectory}
            onChooseDirectory={asr.chooseModelDirectory}
          />
          {!localReady && <p className="onboarding-feedback">{t("onboarding.recognition.downloadRequired")}</p>}
          </CapabilitySection>
        </div>
      )}
    </div>
  );
}
