import { useState } from "react";
import { Download, HardDrive } from "lucide-react";
import { useTranslation } from "react-i18next";

import type { QwenModelRecord, QwenRuntimeStatus } from "../../providers/types";
import { managedQwenModelLabel } from "../../providers/recognition-services";
import type { Settings } from "../types";
import { PreferenceToggle, Select } from "../SettingsControls";
import { formatBytes } from "../settings-derived";
import { IS_MACOS } from "../../shared/app-environment";
import { localizedError } from "../../shared/app-utils";
import { ErrorDetailDisclosure } from "../../shared/ui/ErrorDetailDisclosure";
import { InlineAlert } from "../../shared/ui/InlineAlert";
import {
  buildGpuSelectOptions,
  FOLLOW_GLOBAL_GPU_VALUE,
  localGpuBackendLabel,
  useLocalGpuInventory,
} from "../local-gpu";

export function QwenRuntimePanel({
  runtime,
  disabled,
  onDownload,
  onCancelDownload,
  showWhenInstalled = false,
}: {
  runtime?: QwenRuntimeStatus | null;
  disabled: boolean;
  onDownload: () => Promise<void>;
  onCancelDownload: () => Promise<void>;
  showWhenInstalled?: boolean;
}) {
  const { t, i18n } = useTranslation();
  const [busy, setBusy] = useState(false);
  const installation = runtime?.installation;
  const installing = installation?.status === "downloading" || installation?.status === "verifying";
  if (!runtime || !installation || installation.status === "unsupported") return null;
  if (runtime.available && !showWhenInstalled) return null;
  const run = async (action: () => Promise<void>) => {
    setBusy(true);
    try {
      await action();
    } finally {
      setBusy(false);
    }
  };
  if (runtime.available) {
    return <article className="model-row model-status-installed">
      <div className="model-row-body">
        <div className="model-row-title">
          <strong>{t("settings.recognition.qwenRuntimeComponents")}</strong>
        </div>
        <p role="status">{t("settings.recognition.qwenRuntimeUpToDate", {
          version: installation.version,
        })}</p>
      </div>
    </article>;
  }
  const updateAvailable = installation.update_available;
  return <article className={`model-row model-status-${installation.status}`}>
    <div className="model-row-body">
      <div className="model-row-title">
        <strong>{t("settings.recognition.qwenRuntimeComponents")}</strong>
        {updateAvailable && installation.installed_version && <span className="model-size">
          {installation.installed_version} → {installation.version}
        </span>}
        <span className="model-size">
          {formatBytes(installation.total_bytes, i18n.resolvedLanguage ?? i18n.language)}
        </span>
      </div>
      <p role="status">{installing
        ? t(`settings.recognition.qwenStatus.${installation.status}`)
        : updateAvailable
          ? t("settings.recognition.qwenRuntimeUpdateAvailable", {
            current: installation.installed_version ?? "",
            next: installation.version,
          })
          : t("settings.recognition.qwenRuntimeMissing")}</p>
      {installing && <div className="model-progress-wrap">
        <div className="model-progress-track" role="progressbar"
          aria-label={t("settings.recognition.downloadProgress", {
            name: t("settings.recognition.qwenRuntimeComponents"),
          })}
          aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(installation.progress * 100)}>
          <span style={{ width: `${Math.max(0.02, installation.progress) * 100}%` }} />
        </div>
        <span>{Math.round(installation.progress * 100)}%</span>
      </div>}
      {installation.error && (
        <InlineAlert tone="error" compact className="model-error">
          {localizedError(installation.error, t, "errors.asr.runtimeDownloadFailed")}
          <ErrorDetailDisclosure detail={installation.error} />
        </InlineAlert>
      )}
    </div>
    <div className="model-row-action">
      {installing
        ? <button className="secondary-button" type="button" disabled={disabled || busy}
          onClick={() => void run(onCancelDownload)}>{t("common.cancel")}</button>
        : <button className="model-download-button" type="button" disabled={disabled || busy}
          onClick={() => void run(onDownload)}>
          <Download size={16} />{t(
            installation.status === "error"
              ? "common.retry"
              : updateAvailable
                ? "common.update"
                : "common.download",
          )}
        </button>}
    </div>
  </article>;
}

export function ManagedQwenSettings({
  draft,
  models,
  ready,
  runtime,
  disabled,
  onUpdateQwen,
  onDownloadRuntime,
  onCancelRuntimeDownload,
}: {
  draft: Settings;
  models: QwenModelRecord[];
  ready: boolean;
  runtime: QwenRuntimeStatus | null;
  disabled: boolean;
  onUpdateQwen: <K extends keyof Settings["asr"]["managed_qwen"]>(key: K, value: Settings["asr"]["managed_qwen"][K]) => void;
  onDownloadRuntime?: () => Promise<void>;
  onCancelRuntimeDownload?: () => Promise<void>;
}) {
  const { t } = useTranslation();
  const { inventory: gpuInventory } = useLocalGpuInventory();
  const installation = runtime?.installation;
  const installing = installation?.status === "downloading" || installation?.status === "verifying";
  const hasVulkanGpu = Boolean(runtime?.gpu_devices.length || gpuInventory.vulkan.length);
  const gpuBackendLabel = localGpuBackendLabel(gpuInventory.vulkan, IS_MACOS);
  const globalGpuPreference = draft.local_inference?.gpu_preference ?? "auto";
  const gpuDeviceValue = draft.asr.managed_qwen.gpu_device ?? FOLLOW_GLOBAL_GPU_VALUE;
  return <>
    {runtime && !runtime.available && installation && (
      onDownloadRuntime && onCancelRuntimeDownload
        ? <QwenRuntimePanel
          runtime={runtime}
          disabled={disabled}
          onDownload={onDownloadRuntime}
          onCancelDownload={onCancelRuntimeDownload}
        />
        : <p className="settings-field-note local-model-runtime-note" role="status">
          {installing
            ? t(`settings.recognition.qwenStatus.${installation.status}`)
            : t("settings.recognition.qwenRuntimeMissing")}
        </p>
    )}
    <div className="recognition-config-row">
      <div className="recognition-config-title">
        <HardDrive size={17} />
        <span><strong>{t("settings.recognition.content")}</strong></span>
      </div>
      <div className="recognition-config-fields">
        <Select
          label={t("settings.recognition.model")}
          value={draft.asr.managed_qwen.package_id}
          options={[
            ...(!draft.asr.managed_qwen.package_id ? [{ value: "", label: t("settings.recognition.modelStatus.notSelected") }] : []),
            ...(models.length
            ? models.map((model) => ({ value: model.id, label: `${managedQwenModelLabel(model.id)} · ${t(`settings.recognition.qwenStatus.${model.status}`)}` }))
            : draft.asr.managed_qwen.package_id ? [{ value: draft.asr.managed_qwen.package_id, label: managedQwenModelLabel(draft.asr.managed_qwen.package_id) }] : []),
          ]}
          disabled={disabled || !ready}
          onChange={(value) => onUpdateQwen("package_id", value)}
        />
      </div>
    </div>
    <div className="recognition-config-row">
      <div className="recognition-config-title">
        <HardDrive size={17} />
        <span><strong>{t("settings.recognition.execution")}</strong></span>
      </div>
      <div className="recognition-config-fields">
        <Select
          label={t("settings.recognition.device")}
          value={draft.asr.managed_qwen.device}
          options={[
            { value: "auto", label: t("common.autoSelect") },
            { value: "cpu", label: "CPU" },
            ...(hasVulkanGpu ? [{ value: "gpu", label: gpuBackendLabel }] : []),
            ...(draft.asr.managed_qwen.device === "gpu" && !hasVulkanGpu
              ? [{ value: "gpu", label: `${gpuBackendLabel} · ${t("common.unavailable")}` }]
              : []),
          ]}
          disabled={disabled}
          onChange={(value) => onUpdateQwen("device", value as "auto" | "cpu" | "gpu")}
        />
        {draft.asr.managed_qwen.device !== "cpu" && (
          <Select
            label={t("settings.localGpu.targetGpu")}
            value={gpuDeviceValue}
            options={buildGpuSelectOptions(gpuInventory.vulkan, t, {
              includeFollowGlobal: true,
              globalPreference: globalGpuPreference,
              currentValue: draft.asr.managed_qwen.gpu_device,
            })}
            disabled={disabled}
            onChange={(value) => onUpdateQwen(
              "gpu_device",
              value === FOLLOW_GLOBAL_GPU_VALUE ? null : value,
            )}
          />
        )}
        <div className="qwen-keep-loaded-setting">
          <PreferenceToggle
            title={t("settings.recognition.qwenKeepLoaded")}
            description={t("settings.recognition.qwenKeepLoadedDescription")}
            checked={draft.asr.managed_qwen.keep_loaded === true}
            disabled={disabled}
            onChange={(enabled) => onUpdateQwen("keep_loaded", enabled)}
          />
        </div>
      </div>
    </div>
    {runtime?.status === "ready" && runtime.device === "gpu" && runtime.device_name && (
      <p className="model-manager-feedback" role="status">
        {t("settings.localGpu.activeDevice", { device: `${gpuBackendLabel} · ${runtime.device_name}` })}
      </p>
    )}
    {runtime?.fallback && <p className="model-manager-feedback" role="status">{t("settings.recognition.qwenCpuFallback")}</p>}
    {runtime?.error && (
      <InlineAlert tone="error" compact className="model-error">
        {localizedError(runtime.error, t, "errors.asr.runtimeFailed")}
        <ErrorDetailDisclosure detail={runtime.error} />
      </InlineAlert>
    )}
  </>;
}
