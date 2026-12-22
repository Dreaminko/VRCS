import { useEffect, useRef, useState } from "react";
import { Eye, Monitor, Plus, RectangleGoggles, ScanEye, ScanText, Trash2 } from "lucide-react";
import { useTranslation } from "react-i18next";
import { request } from "../../core-client/transport";
import { scanDesktopOcr } from "../../ocr/api";
import { localizedError } from "../../shared/app-utils";
import type { ApiProfileView } from "../../providers/types";
import type { OcrExecutionStatus, VrOcrSettings, VrOcrStatus, VrOcrWristSettings } from "../../integrations/types";
import { PreferenceToggle, RangeField, Select } from "../SettingsControls";
import {
  DEFAULT_OCR_VISION_MODEL,
  DEFAULT_OCR_WRIST_SETTINGS,
  diagnoseOcrReadiness,
  isOcrModeReady,
  isOcrReady,
  ocrModelDownloadProgressPercent,
} from "../vr-overlay-settings";
import { TranslationRouteList } from "../translation/TranslationRouteList";
import { updateTargetLanguageAtIndex } from "../translation/language-settings";
import type { DesktopOcrStatus } from "../../ocr/status";
import { ShortcutField } from "../../shared/ui/ShortcutField";
import { SettingsDisclosure } from "../components/SettingsDisclosure";
import { ModelSelectionField } from "../api/ModelSelectionField";
import { DEFAULT_MODEL_SELECTION, EMPTY_MODEL_BINDING, resolveModelSelection } from "../model-selection";
import type { ModelBinding } from "../types";
import { useOcrModels } from "../ocr/useOcrModels";
import { usePlatformCapabilities } from "../../core-client/capabilities";
import { ErrorDetailDisclosure } from "../../shared/ui/ErrorDetailDisclosure";
import { InlineAlert } from "../../shared/ui/InlineAlert";
import { LanguagePicker } from "../../shared/ui/LanguagePicker";
import { useUndoToast } from "../../shared/ui/UndoToast";
import { restoreListItemAtIndex } from "../../shared/ui/undo-list";
import { localizedLanguageName, TRANSLATION_LANGUAGE_CODES } from "../../translation/translation-languages";
import {
  buildGpuSelectOptions,
  FOLLOW_GLOBAL_GPU_VALUE,
  useLocalGpuInventory,
} from "../local-gpu";

export function OcrSettingsCard({ vrAvailable, config, profiles, defaultModel = EMPTY_MODEL_BINDING, defaultVisionModel = EMPTY_MODEL_BINDING, globalGpuPreference = "auto", disabled: saving, runtime, desktopStatus, onManageLocalModels, onOpenModelAssignments, onChange }: {
  vrAvailable: boolean;
  config: VrOcrSettings;
  profiles: ApiProfileView[];
  defaultModel?: ModelBinding;
  defaultVisionModel?: ModelBinding;
  globalGpuPreference?: string;
  disabled: boolean;
  runtime?: VrOcrStatus;
  desktopStatus: DesktopOcrStatus | null;
  onManageLocalModels?: () => void;
  onOpenModelAssignments?: () => void;
  onChange: (patch: Partial<VrOcrSettings>) => void;
}) {
  const { t, i18n } = useTranslation();
  const { showUndoToast } = useUndoToast();
  const configRef = useRef(config);
  const onChangeRef = useRef(onChange);
  configRef.current = config;
  onChangeRef.current = onChange;
  const { core, desktop } = usePlatformCapabilities();
  const { inventory: gpuInventory } = useLocalGpuInventory();
  const disabled = saving || !config.master_enabled;
  const { models, loading: modelsLoading, error: modelsError, retry: retryModels } = useOcrModels();
  const [execution, setExecution] = useState<OcrExecutionStatus | null>(null);
  const [captureError, setCaptureError] = useState("");
  const useVision = Boolean(config.use_vision_model);
  const localReady = isOcrReady(models?.state);
  const ocrReady = isOcrModeReady(config, models?.state, profiles, defaultVisionModel);
  const readinessIssue = diagnoseOcrReadiness({
    config,
    models,
    loading: modelsLoading,
    error: modelsError,
    profiles,
    visionDefault: defaultVisionModel,
  });
  const downloadPercent = ocrModelDownloadProgressPercent(models);
  const readinessMessage = readinessIssue === "loading"
    ? t("settings.vrOcr.readiness.loading")
    : readinessIssue === "model_status_error"
      ? t("settings.vrOcr.readiness.modelStatusError")
      : readinessIssue === "local_model_missing"
        ? t("settings.vrOcr.readiness.localModelMissing")
        : readinessIssue === "local_model_downloading"
          ? t("settings.vrOcr.readiness.localModelDownloading", { progress: downloadPercent })
          : readinessIssue === "local_model_error"
            ? t("settings.vrOcr.readiness.localModelError")
            : readinessIssue === "vision_model_missing"
              ? t("settings.vrOcr.readiness.visionModelMissing")
              : undefined;
  const showModelAlert = !useVision && ((!modelsLoading && Boolean(modelsError)) || models?.state === "error");
  const rawModelError = !modelsError ? models?.error?.trim() ?? "" : "";
  const modelAlertMessage = modelsError
    || (rawModelError
      ? localizedError(rawModelError, t, "errors.ocr.assetDownloadFailed")
      : t("settings.vrOcr.modelFailed"));
  const readinessAction = (readinessIssue === "local_model_missing" || readinessIssue === "local_model_error") && onManageLocalModels
    ? { label: t("settings.modelAssignments.manageLocalModels"), onClick: onManageLocalModels }
    : readinessIssue === "vision_model_missing" && onOpenModelAssignments
      ? { label: t("settings.translation.goToModelAssignments"), onClick: onOpenModelAssignments }
      : null;
  const renderReadinessHint = () => {
    if (ocrReady || !readinessMessage) return null;
    return (
      <div className="ocr-readiness-hint" role="status" aria-live="polite">
        <small>{readinessMessage}</small>
        {readinessAction && (
          <button
            className="secondary-button ocr-readiness-hint-action"
            type="button"
            onClick={readinessAction.onClick}
          >
            {readinessAction.label}
          </button>
        )}
      </div>
    );
  };
  const needsLocalRuntime = !useVision || (vrAvailable && config.enabled && config.display_mode === "stereo" && localReady);

  useEffect(() => {
    if (!needsLocalRuntime) {
      setExecution(null);
      return;
    }
    let disposed = false;
    let loaded = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    let controller: AbortController | undefined;
    const active = config.master_enabled && ((vrAvailable && config.enabled) || config.desktop_enabled);
    const desktopBusy = ["capturing", "selecting", "recognizing", "translating"].includes(desktopStatus?.state ?? "");
    const vrBusy = vrAvailable && ["capturing", "loading_model", "recognizing", "translating"].includes(runtime?.state ?? "");
    const polling = active && (desktopBusy || vrBusy);
    const schedule = () => {
      if (disposed || !polling || document.hidden || timer !== undefined) return;
      timer = setTimeout(() => {
        timer = undefined;
        void load();
      }, 2000);
    };
    const load = async () => {
      if (disposed || document.hidden) return;
      if (timer !== undefined) {
        clearTimeout(timer);
        timer = undefined;
      }
      controller?.abort();
      const nextController = new AbortController();
      controller = nextController;
      try {
        const next = await request<OcrExecutionStatus>("/api/ocr/runtime", { signal: nextController.signal });
        if (!disposed && !nextController.signal.aborted) {
          loaded = true;
          setExecution(next);
        }
      } catch {
        if (!disposed && !nextController.signal.aborted) setExecution(null);
      } finally {
        if (!disposed && !nextController.signal.aborted) schedule();
      }
    };
    const onVisibility = () => {
      if (!document.hidden && (polling || !loaded)) void load();
    };
    document.addEventListener("visibilitychange", onVisibility);
    if (!document.hidden) void load();
    return () => {
      disposed = true;
      if (timer !== undefined) clearTimeout(timer);
      controller?.abort();
      document.removeEventListener("visibilitychange", onVisibility);
    };
  }, [needsLocalRuntime, vrAvailable, config.device, config.gpu_device, globalGpuPreference, config.master_enabled, config.enabled, config.desktop_enabled, desktopStatus?.state, runtime?.state]);

  const wrist = config.wrist ?? DEFAULT_OCR_WRIST_SETTINGS;
  const updateWrist = (patch: Partial<VrOcrWristSettings>) => onChange({ wrist: { ...wrist, ...patch } });
  const vrState = runtime?.state ?? "disabled";
  const gestureUnavailable = config.hand_gesture_enabled && !runtime?.gesture_available;
  const visionModel = config.vision_model ?? DEFAULT_OCR_VISION_MODEL;
  const addVisionTarget = () => {
    if (config.targets.length >= 3) return;
    const used = new Set(config.targets.map((item) => item.target_language));
    const target_language = TRANSLATION_LANGUAGE_CODES.find((code) => !used.has(code)) ?? "en";
    onChange({
      targets: [...config.targets, { target_language, use_default_model: true, backend: "api", profile_id: null, model: "", thinking_enabled: false }],
    });
  };
  const removeVisionTarget = (index: number) => {
    const latest = configRef.current;
    const removedTarget = latest.targets[index];
    if (!removedTarget) return;
    const snapshot = structuredClone(removedTarget);
    onChangeRef.current({ targets: latest.targets.filter((_, i) => i !== index) });
    showUndoToast({
      message: t("settings.vrOcr.targetDeletedToast", {
        language: localizedLanguageName(snapshot.target_language, i18n.language),
      }),
      onUndo: () => {
        const current = configRef.current;
        const nextTargets = restoreListItemAtIndex(
          current.targets,
          snapshot,
          index,
          (item) => item.target_language === snapshot.target_language,
          3,
        );
        if (nextTargets !== current.targets) {
          onChangeRef.current({ targets: nextTargets });
        }
      },
    });
  };
  const timeoutField = (
    <RangeField label={t("settings.vrOcr.timeout")} value={config.timeout_seconds} min={5} max={120} step={5}
      disabled={disabled} formatValue={(value) => `${value}s`} onCommit={(timeout_seconds) => onChange({ timeout_seconds })} />
  );
  return (
    <section className="vr-overlay-card" aria-labelledby="ocr-heading">
      <header className="vr-overlay-card-heading vr-overlay-feature-heading">
        <div><ScanText size={18} /><span><strong id="ocr-heading">{t("settings.vrOcr.title")}</strong>
          <small>{t("settings.vrOcr.description")}</small></span></div>
        <PreferenceToggle title={t("settings.ocr.enable")} hideLabel checked={config.master_enabled}
          disabled={saving} onChange={(master_enabled) => onChange({ master_enabled })} />
      </header>
      <SettingsDisclosure open={config.master_enabled}>
        <section className="ocr-settings-group" aria-labelledby="ocr-common-heading">
          <header className="vr-overlay-card-heading">
            <div><span><strong id="ocr-common-heading">{t("settings.ocr.common")}</strong></span></div>
          </header>
          <PreferenceToggle title={t("settings.vrOcr.useVisionModel")}
            description={t("settings.vrOcr.useVisionModelDescription")}
            checked={useVision} disabled={disabled}
            onChange={(use_vision_model) => onChange({ use_vision_model })} />
          {useVision && <>
            <ModelSelectionField icon={<Eye size={16} />} label={t("settings.vrOcr.visionModel")}
              value={{ ...visionModel, use_default_model: visionModel.use_default_model ?? true }}
              fallback={defaultVisionModel} profiles={profiles} capability="image_understanding"
              onChange={(value) => onChange({ vision_model: { ...visionModel, ...value } })} />
            <section className="translation-route-group">
              <header className="translation-route-group-header">
                <div><strong>{t("settings.vrOcr.targetLanguages")}</strong></div>
              </header>
              <p className="field-description">{t("settings.vrOcr.targetLanguagesHint")}</p>
              <div className="translation-route-list">
                {config.targets.map((target, index) => (
                  <div className="translation-route-row" key={`${target.target_language}-${index}`}>
                    <div className="translation-route-rank">{index + 1}</div>
                    <LanguagePicker compact label={t("settings.translation.targetLanguageSettings")}
                      value={target.target_language}
                      languageCodes={TRANSLATION_LANGUAGE_CODES.filter((code) => code === target.target_language || !config.targets.some((item) => item.target_language === code))}
                      excludedLanguageCodes={config.targets.filter((_, i) => i !== index).map((item) => item.target_language)}
                      allowCustom={true} disabled={disabled}
                      onChange={(target_language) => {
                        const nextTargets = updateTargetLanguageAtIndex(config.targets, index, target_language);
                        if (nextTargets !== config.targets) onChange({ targets: nextTargets });
                      }} />
                    <div className="translation-route-actions">
                      <button type="button" aria-label={t("common.delete")} data-tooltip={t("common.delete")}
                        disabled={disabled}
                        onClick={() => removeVisionTarget(index)}>
                        <Trash2 size={14} />
                      </button>
                    </div>
                  </div>
                ))}
              </div>
              <button className="secondary-button translation-route-add" type="button"
                disabled={disabled || config.targets.length >= 3} onClick={addVisionTarget}>
                <Plus size={14} />{t("settings.vrOcr.addTargetLanguage")}
              </button>
            </section>
          </>}
          {needsLocalRuntime ? <>
            <div className="vr-overlay-field-grid">
              <Select label={t("settings.vrOcr.device")} value={config.device}
                options={[
                  { value: "cpu", label: "CPU" },
                  { value: "directml", label: "GPU (DirectML)", disabled: !core?.inference.ocr_directml.supported,
                    description: !core?.inference.ocr_directml.supported ? t("platform.directml_unsupported") : undefined },
                ]}
                disabled={disabled} onChange={(device) => onChange({ device: device as VrOcrSettings["device"] })} />
              {config.device === "directml" && (
                <Select
                  label={t("settings.localGpu.targetGpu")}
                  value={config.gpu_device ?? FOLLOW_GLOBAL_GPU_VALUE}
                  options={buildGpuSelectOptions(gpuInventory.directml, t, {
                    includeFollowGlobal: true,
                    globalPreference: globalGpuPreference,
                    currentValue: config.gpu_device,
                  })}
                  disabled={disabled}
                  onChange={(value) => onChange({
                    gpu_device: value === FOLLOW_GLOBAL_GPU_VALUE ? null : value,
                  })}
                />
              )}
              {timeoutField}
            </div>
            <PreferenceToggle
              title={t("settings.vrOcr.keepLoaded")}
              description={t("settings.vrOcr.keepLoadedDescription")}
              checked={config.keep_loaded === true}
              disabled={disabled}
              onChange={(keep_loaded) => onChange({ keep_loaded })}
            />
            {execution?.active_device && <p role="status">
              {t("settings.vrOcr.activeDevice", {
                device: execution.active_device === "directml"
                  ? (execution.active_gpu_name
                    ? `GPU (DirectML) · ${execution.active_gpu_name}`
                    : "GPU (DirectML)")
                  : "CPU",
              })}
            </p>}
            {execution?.fallback_reason && (
              <InlineAlert
                tone="warning"
                compact
                role="status"
                tooltip={execution.fallback_reason}
                className="vr-overlay-native-error"
              >
                {t("settings.vrOcr.cpuFallback")}
              </InlineAlert>
            )}
          </> : timeoutField}
          {!useVision && <TranslationRouteList title={t("settings.vrOcr.translation")} targets={config.targets}
            modelSelection={resolveModelSelection(config.model_selection ?? DEFAULT_MODEL_SELECTION, defaultModel)}
            profiles={profiles} disabled={disabled} onChange={(targets) => onChange({ targets })} />}
          {!useVision && <RangeField label={t("settings.vrOcr.confidence")} value={config.minimum_confidence} min={0} max={1} step={0.05}
            disabled={disabled} formatValue={(value) => `${Math.round(value * 100)}%`} onCommit={(minimum_confidence) => onChange({ minimum_confidence })} />}
          {showModelAlert && (
            <InlineAlert
              tone="error"
              compact
              className="vr-overlay-native-error"
              actionLabel={t("common.retry")}
              onAction={() => { void retryModels(); }}
            >
              {modelAlertMessage}
              <ErrorDetailDisclosure detail={rawModelError} />
            </InlineAlert>
          )}
        </section>
        <section className="ocr-settings-group" aria-labelledby="ocr-desktop-heading">
          <header className="vr-overlay-card-heading vr-overlay-feature-heading">
            <div><Monitor size={18} /><span><strong id="ocr-desktop-heading">{t("settings.ocr.desktop")}</strong></span></div>
            <PreferenceToggle title={t("settings.ocr.desktopEnabled")} hideLabel checked={config.desktop_enabled}
              disabled={disabled || (!config.desktop_enabled && !ocrReady)}
              tooltip={!config.desktop_enabled && !ocrReady ? readinessMessage : undefined}
              onChange={(desktop_enabled) => onChange({ desktop_enabled })} />
          </header>
          {renderReadinessHint()}
          <SettingsDisclosure open={config.desktop_enabled}>
            <ShortcutField label={t("settings.ocr.shortcut")} value={config.shortcut} disabled={disabled}
              onChange={(shortcut) => onChange({ shortcut })} />
            {desktopStatus?.shortcut_error && (
              <InlineAlert tone="error" compact className="vr-overlay-native-error">
                {t(`ocrWindow.errors.${desktopStatus.shortcut_error.replace("desktop_ocr.", "")}`, { defaultValue: t("ocrWindow.errors.failed") })}
              </InlineAlert>
            )}
            {captureError && (
              <InlineAlert tone="error" compact className="vr-overlay-native-error">
                {captureError}
              </InlineAlert>
            )}
            <div className="vr-overlay-card-actions">
              <button className="secondary-button" type="button"
                disabled={disabled || !config.desktop_enabled || !desktop?.screenshot.available || ["capturing", "selecting", "recognizing", "translating"].includes(desktopStatus?.state ?? "")}
                onClick={() => { setCaptureError(""); void scanDesktopOcr().catch((reason) => setCaptureError(localizedError(reason, t, "ocrWindow.errors.failed"))); }}>
                <ScanEye size={15} />{t("visionWindow.capture")}
              </button>
            </div>
          </SettingsDisclosure>
        </section>
        {vrAvailable && <section className="ocr-settings-group" aria-labelledby="ocr-vr-heading">
          <header className="vr-overlay-card-heading vr-overlay-feature-heading">
            <div><RectangleGoggles size={18} /><span><strong id="ocr-vr-heading">{t("settings.ocr.vr")}</strong></span></div>
            <PreferenceToggle title={t("settings.vrOcr.enable")} hideLabel checked={config.enabled}
              disabled={disabled || (!config.enabled && !ocrReady)}
              tooltip={!config.enabled && !ocrReady ? readinessMessage : undefined}
              onChange={(enabled) => onChange({ enabled })} />
          </header>
          {renderReadinessHint()}
          <SettingsDisclosure open={config.enabled}>
            <Select label={t("settings.vrOcr.displayMode")} value={config.display_mode}
              options={[
                { value: "wrist", label: t("settings.vrOcr.displayModes.wrist") },
                { value: "stereo", label: t("settings.vrOcr.displayModes.stereo") },
              ]}
              disabled={disabled} onChange={(display_mode) => onChange({ display_mode: display_mode as VrOcrSettings["display_mode"] })} />
            {useVision && config.display_mode === "stereo" && !localReady && (
              <p className="field-description" role="status">{t("settings.vrOcr.visionStereoFallbackHint")}</p>
            )}
            {(vrState !== "ready" || gestureUnavailable) && <div className="vr-overlay-runtime-facts" role="status" aria-live="polite">
              {vrState !== "ready" && (
                <span className={`vr-overlay-fact ${vrState === "error" ? "is-error" : "is-pending"}`} role={vrState === "error" ? "alert" : undefined}>
                  <i className="vr-overlay-fact-dot" aria-hidden="true" />
                  {t(`settings.vrOcr.states.${vrState}`)}
                </span>
              )}
              {gestureUnavailable && (
                <span className="vr-overlay-fact is-error" role="alert">
                  <i className="vr-overlay-fact-dot" aria-hidden="true" />
                  {t("settings.vrOcr.gestureUnavailable")}
                </span>
              )}
            </div>}
            {(runtime?.last_error_code || runtime?.last_error) && (
              <InlineAlert tone="error" compact className="vr-overlay-native-error">
                {t(`settings.vrOcr.errors.${runtime.last_error_code ?? "unavailable"}`, { defaultValue: t("settings.vrOcr.errors.unavailable") })}
              </InlineAlert>
            )}
            {runtime?.wrist_error && (
              <InlineAlert tone="error" compact className="vr-overlay-native-error">
                {localizedError(runtime.wrist_error, t, "settings.vrOcr.errors.unavailable")}
                <ErrorDetailDisclosure detail={runtime.wrist_error} />
              </InlineAlert>
            )}
            {runtime && (runtime.completed_translations > 0 || runtime.failed_translations > 0) && <p className="field-description" role="status">
              {t("settings.vrOcr.results", { completed: runtime.completed_translations, failed: runtime.failed_translations })}
            </p>}
            {runtime?.layout_limited && (
              <InlineAlert tone="warning" compact role="status" className="vr-overlay-native-error">
                {t("settings.vrOcr.layoutLimited")}
              </InlineAlert>
            )}
            <div className="vr-overlay-range-grid">
              <RangeField label={t("settings.vrOcr.lifetime")} value={config.display_seconds} min={5} max={120} step={5}
                disabled={disabled} formatValue={(value) => `${value}s`} onCommit={(display_seconds) => onChange({ display_seconds })} />
              <RangeField label={t("settings.vrOcr.background")} value={config.background_opacity} min={0} max={1} step={0.05}
                disabled={disabled} formatValue={(value) => `${Math.round(value * 100)}%`} onCommit={(background_opacity) => onChange({ background_opacity })} />
            </div>
            {config.display_mode === "wrist" && <section className="ocr-settings-group" aria-labelledby="ocr-wrist-heading">
              <header className="vr-overlay-card-heading">
                <div><span><strong id="ocr-wrist-heading">{t("settings.vrOcr.wristTitle")}</strong></span></div>
              </header>
              <div className="vr-overlay-field-grid">
                <RangeField label={t("settings.vrOverlay.fontSize")} value={wrist.font_size_px} min={18} max={72} step={1}
                  disabled={disabled} formatValue={(value) => `${value}px`} onCommit={(font_size_px) => updateWrist({ font_size_px })} />
                <RangeField label={t("settings.vrOverlay.opacity")} value={wrist.opacity} min={0.1} max={1} step={0.05}
                  disabled={disabled} formatValue={(value) => `${Math.round(value * 100)}%`} onCommit={(opacity) => updateWrist({ opacity })} />
              </div>
            </section>}
          </SettingsDisclosure>
        </section>}
      </SettingsDisclosure>
    </section>
  );
}
