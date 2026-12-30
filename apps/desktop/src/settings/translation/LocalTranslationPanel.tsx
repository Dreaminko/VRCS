import { invoke, isTauri } from "@tauri-apps/api/core";
import { Download, Languages, Square, Trash2 } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { IS_MACOS } from "../../shared/app-environment";
import { localizedError } from "../../shared/app-utils";
import { Popconfirm } from "../../shared/ui/Popconfirm";
import { InlineAlert } from "../../shared/ui/InlineAlert";
import { providersApi } from "../../providers/api";
import { localTranslationApi } from "../local-translation-api";
import { formatBytes } from "../settings-derived";
import { LocalPanelStatusGate } from "../shared/LocalPanelStatusGate";
import { useLocalPanelStatus } from "../shared/useLocalPanelStatus";
import { Select } from "../SettingsControls";
import {
  buildGpuSelectOptions,
  FOLLOW_GLOBAL_GPU_VALUE,
  localGpuBackendLabel,
  notifyLocalRuntimeAvailable,
  useLocalGpuInventory,
} from "../local-gpu";
import type { LocalTranslationStatus, Settings } from "../types";

function isLocalTranslationBusy(status: LocalTranslationStatus | null): boolean {
  if (!status) return false;
  return status.model.status === "downloading"
    || status.model.status === "verifying"
    || status.runtime.status === "loading";
}

export function LocalTranslationPanel({
  locale,
  disabled,
  runtimeUpdateAvailable = false,
  hideRuntimeRow = false,
  runtimeAvailable,
  localTranslation,
  globalGpuPreference = "auto",
  onUpdateLocalTranslation,
}: {
  locale: string;
  disabled: boolean;
  runtimeUpdateAvailable?: boolean;
  hideRuntimeRow?: boolean;
  runtimeAvailable?: boolean;
  localTranslation?: Settings["local_translation"];
  globalGpuPreference?: string;
  onUpdateLocalTranslation?: (next: Settings["local_translation"]) => void;
}) {
  const { t } = useTranslation();
  const { inventory: gpuInventory } = useLocalGpuInventory();
  const {
    data: status,
    loading: statusLoading,
    error: statusError,
    load,
    retry: retryStatus,
  } = useLocalPanelStatus<LocalTranslationStatus>({
    fetcher: localTranslationApi.status,
    formatError: (reason) => localizedError(reason, t, "errors.translation.failed"),
  });
  const [actionMessage, setActionMessage] = useState("");
  const [busy, setBusy] = useState(false);
  const [accepted, setAccepted] = useState(false);
  const [confirmDelete, setConfirmDelete] = useState(false);
  const deleteButton = useRef<HTMLButtonElement>(null);

  const transferBusy = isLocalTranslationBusy(status);

  useEffect(() => {
    void load();
  }, [load, runtimeAvailable]);

  useEffect(() => {
    if (!transferBusy) return;
    let cancelled = false;
    let timer: number | null = null;
    const schedule = (delay = 1_000) => {
      if (cancelled || document.hidden || timer !== null) return;
      timer = window.setTimeout(() => {
        timer = null;
        void tick();
      }, delay);
    };
    const tick = async () => {
      if (cancelled || document.hidden) return;
      if (timer !== null) {
        window.clearTimeout(timer);
        timer = null;
      }
      const next = await load();
      if (cancelled) return;
      if (next === null) schedule(3_000);
      else if (isLocalTranslationBusy(next)) schedule(1_000);
    };
    const onVisibility = () => {
      if (!document.hidden) void tick();
    };
    document.addEventListener("visibilitychange", onVisibility);
    schedule();
    return () => {
      cancelled = true;
      if (timer !== null) window.clearTimeout(timer);
      document.removeEventListener("visibilitychange", onVisibility);
    };
  }, [load, transferBusy]);

  useEffect(() => setAccepted(status?.model.license_accepted ?? false), [status?.model.license_accepted]);

  const run = async (action: () => Promise<unknown>) => {
    if (busy) return;
    setBusy(true);
    setActionMessage("");
    try {
      await action();
      await load();
    } catch (reason) {
      setActionMessage(localizedError(reason, t, "errors.translation.failed"));
    } finally {
      setBusy(false);
    }
  };

  const model = status?.model;
  const runtime = status?.runtime;
  const license = status?.license;
  useEffect(() => {
    if (runtime) notifyLocalRuntimeAvailable(runtime.runtime_available);
  }, [runtime?.runtime_available]);
  const ready = Boolean(model && runtime && license);
  const downloading = model?.status === "downloading" || model?.status === "verifying";
  const needsRuntime = Boolean(!hideRuntimeRow && runtime && (!runtime.runtime_available || runtime.error));
  return <section className="model-section local-translation-model" aria-labelledby="local-translation-heading">
    <div className="section-heading">
      <div>
        <Languages size={18} />
        <h3 id="local-translation-heading">{t("settings.translation.localTranslation")}</h3>
      </div>
    </div>

    <LocalPanelStatusGate
      ready={ready}
      loading={statusLoading}
      error={statusError}
      checkingLabel={t("settings.translation.checkingLocalModel")}
      disabled={disabled}
      onRetry={retryStatus}
    >
      {model && runtime && license ? <div className="model-list">
        {needsRuntime && <article className={`model-row model-status-${runtime.status}`}>
          <div className="model-row-body">
            <div className="model-row-title">
              <strong>{t("settings.translation.localRuntimeTitle")}</strong>
            </div>
            <p role="status">{runtime.runtime_available
              ? t(`settings.translation.localStatus.${runtime.status}`)
              : runtimeUpdateAvailable
                ? t("settings.translation.localRuntimeUpdate")
                : t("settings.translation.localRuntimeMissing")}</p>
            {runtime.error && (
              <InlineAlert tone="error" compact className="model-error">
                {localizedError({
                  code: "translation.local_runtime_unavailable",
                  detail: runtime.error,
                }, t, "errors.translation.failed")}
              </InlineAlert>
            )}
          </div>
          <span className="model-size">{runtime.device.toUpperCase()}</span>
          <div className="model-row-action">
            {!runtime.runtime_available
              && <button className="model-download-button" type="button" disabled={disabled || busy}
                onClick={() => void run(providersApi.downloadQwenRuntime)}>
                <Download size={16} />{t(
                  runtimeUpdateAvailable
                    ? "settings.translation.localUpdateRuntime"
                    : "settings.translation.localDownloadRuntime",
                )}
              </button>}
          </div>
        </article>}
        <article className={`model-row model-status-${model.status}`}>
          <div className="model-row-body">
            <div className="model-row-title">
              <strong>PLaMo 3 Translate 0.8B Q4_K_M</strong>
              {runtime.status === "ready" && <span className="model-active-chip">
                {t("settings.recognition.inUse")} · {runtime.device.toUpperCase()}
                {runtime.device === "gpu" && runtime.device_name ? ` · ${runtime.device_name}` : ""}
              </span>}
              {model.status !== "installed" && (
                <span
                  className={`model-status-chip${downloading ? " is-progress" : model.status === "error" || model.status === "corrupt" ? " is-error" : ""}`}
                  role="status"
                >
                  {t(`settings.translation.localStatus.${model.status}`)}
                </span>
              )}
            </div>
            <code>{`${model.id}@${model.revision}`}</code>
            {downloading && <div className="model-progress-wrap">
              <div className="model-progress-track" role="progressbar"
                aria-label={t("settings.translation.localDownloadProgress")}
                aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(model.progress * 100)}>
                <span style={{ width: `${Math.max(0.02, model.progress) * 100}%` }} />
              </div>
              <span>{Math.round(model.progress * 100)}%</span>
            </div>}
            {model.error && (
              <InlineAlert tone="error" compact className="model-error">
                {localizedError({
                  code: "translation.local_download_failed",
                  detail: model.error,
                }, t, "errors.translation.failed")}
              </InlineAlert>
            )}
          </div>
          <span className="model-size">{formatBytes(model!.total_bytes, locale)}</span>
          <div className="model-row-action">
            {downloading
              ? <button className="secondary-button" type="button" disabled={disabled || busy}
                onClick={() => void run(localTranslationApi.cancel)}>
                <Square size={14} />{t("common.cancel")}
              </button>
              : model.status === "installed" ?
                <button ref={deleteButton} className="model-delete-button" type="button" disabled={disabled || busy}
                  aria-label={t("settings.translation.deleteLocalModel")} onClick={() => setConfirmDelete(true)}>
                  <Trash2 size={16} />{t("common.delete")}
                </button>
              : <button className="model-download-button" type="button" disabled={disabled || busy || !accepted}
                onClick={() => void run(() => localTranslationApi.download(model.id, model.revision))}>
                <Download size={16} />{t(model.status === "error" ? "common.retry" : "common.download")}
              </button>}
          </div>
        </article>
        {model.status !== "installed" && <label className="local-license-consent">
          <input type="checkbox" checked={accepted} disabled={disabled || downloading}
            onChange={(event) => setAccepted(event.target.checked)} />
          <span>
            {t("settings.translation.localLicenseConsent")}{" "}
            <a href={license.url} target="_blank" rel="noopener noreferrer"
              onClick={(event) => {
                if (!isTauri()) return;
                event.preventDefault();
                setActionMessage("");
                void invoke("open_project_link", { target: license.url })
                  .catch(() => setActionMessage(t("settings.about.openFailed")));
              }}>{license.name}</a>
          </span>
        </label>}
      </div> : null}
    </LocalPanelStatusGate>
    {localTranslation && onUpdateLocalTranslation && (
      <div className="local-translation-device-grid">
        <Select
          label={t("settings.recognition.device")}
          value={localTranslation.device}
          options={[
            { value: "auto", label: t("common.autoSelect") },
            ...(gpuInventory.vulkan.length > 0
              ? [{ value: "gpu", label: localGpuBackendLabel(gpuInventory.vulkan, IS_MACOS) }]
              : []),
            ...(localTranslation.device === "gpu" && gpuInventory.vulkan.length === 0
              ? [{
                value: "gpu",
                label: `${localGpuBackendLabel(gpuInventory.vulkan, IS_MACOS)} · ${t("common.unavailable")}`,
              }]
              : []),
            { value: "cpu", label: "CPU" },
          ]}
          disabled={disabled}
          onChange={(value) => onUpdateLocalTranslation({
            ...localTranslation,
            device: value as Settings["local_translation"]["device"],
          })}
        />
        {localTranslation.device !== "cpu" && (
          <Select
            label={t("settings.localGpu.targetGpu")}
            value={localTranslation.gpu_device ?? FOLLOW_GLOBAL_GPU_VALUE}
            options={buildGpuSelectOptions(gpuInventory.vulkan, t, {
              includeFollowGlobal: true,
              globalPreference: globalGpuPreference,
              currentValue: localTranslation.gpu_device,
            })}
            disabled={disabled}
            onChange={(value) => onUpdateLocalTranslation({
              ...localTranslation,
              gpu_device: value === FOLLOW_GLOBAL_GPU_VALUE ? null : value,
            })}
          />
        )}
      </div>
    )}
    {runtime?.fallback && (
      <p className="model-manager-feedback" role="status">{t("settings.recognition.qwenCpuFallback")}</p>
    )}
    {((ready && statusError) || actionMessage || (hideRuntimeRow && runtime?.error)) && (
      <InlineAlert tone="error" compact className="model-manager-feedback is-error">
        {(ready ? statusError : "") || actionMessage || localizedError({
          code: "translation.local_runtime_unavailable",
          detail: runtime?.error ?? "",
        }, t, "errors.translation.failed")}
      </InlineAlert>
    )}
    <Popconfirm
      open={confirmDelete}
      anchorRef={deleteButton}
      title={t("settings.translation.deleteLocalModel")}
      message={t("settings.translation.confirmDeleteLocalModel")}
      confirmLabel={t("common.delete")}
      busy={busy}
      icon={<Trash2 size={15} />}
      returnFocusRef={deleteButton}
      onClose={() => {
        if (!busy) setConfirmDelete(false);
      }}
      onConfirm={async () => {
        if (!model || busy) return;
        try {
          await run(() => localTranslationApi.delete(model.id));
        } finally {
          setConfirmDelete(false);
        }
      }} />
  </section>;
}
