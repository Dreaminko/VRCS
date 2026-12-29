import { AudioLines, Download, Trash2 } from "lucide-react";
import { useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { localizedError } from "../../shared/app-utils";
import { Popconfirm } from "../../shared/ui/Popconfirm";
import { ErrorDetailDisclosure } from "../../shared/ui/ErrorDetailDisclosure";
import { InlineAlert } from "../../shared/ui/InlineAlert";
import type { QwenModelRecord, QwenRuntimeStatus } from "../../providers/types";
import { managedQwenModelLabel } from "../../providers/recognition-services";
import { formatBytes } from "../settings-derived";
import type { SaveState } from "../settings-types";
import { LocalPanelStatusGate } from "../shared/LocalPanelStatusGate";
import { QwenRuntimePanel } from "./ManagedQwenSettings";
import { ModelDirectorySetting } from "./ModelDirectorySetting";

export function ModelManagerPanel({
  locale,
  disabled,
  qwen,
  title,
  directoryText,
  saveState,
  onSetDirectoryText,
  onUpdateDirectory,
  onChooseDirectory,
  runtime,
  onDownloadRuntime,
  onCancelRuntimeDownload,
  showInstalledRuntime = false,
  showDirectory = true,
}: {
  locale: string;
  disabled: boolean;
  title?: string;
  qwen: {
    models: QwenModelRecord[];
    ready: boolean;
    loading?: boolean;
    message: string;
    selectedId: string | null;
    onRetry?: () => Promise<unknown> | void;
    onDownload: (model: QwenModelRecord) => Promise<void>;
    onCancel: (model: QwenModelRecord) => Promise<void>;
    onRemove: (model: QwenModelRecord) => Promise<void>;
  };
  directoryText: string;
  saveState: SaveState;
  onSetDirectoryText: (value: string) => void;
  onUpdateDirectory: (value: string) => void;
  onChooseDirectory: () => Promise<void>;
  runtime?: QwenRuntimeStatus | null;
  onDownloadRuntime?: () => Promise<void>;
  onCancelRuntimeDownload?: () => Promise<void>;
  showInstalledRuntime?: boolean;
  showDirectory?: boolean;
}) {
  const { t } = useTranslation();
  const [pendingRemoval, setPendingRemoval] = useState<{
    name: string;
    remove: () => Promise<void>;
  } | null>(null);
  const [removing, setRemoving] = useState(false);
  const [busyModels, setBusyModels] = useState<Set<string>>(() => new Set());
  const busyModelsRef = useRef(new Set<string>());
  const returnFocusRef = useRef<HTMLButtonElement>(null);
  const runModelAction = async (modelId: string, action: () => Promise<void>) => {
    if (busyModelsRef.current.has(modelId)) return;
    busyModelsRef.current.add(modelId);
    setBusyModels(new Set(busyModelsRef.current));
    try {
      await action();
    } finally {
      busyModelsRef.current.delete(modelId);
      setBusyModels(new Set(busyModelsRef.current));
    }
  };
  const requestRemoval = (name: string, remove: () => Promise<void>, button: HTMLButtonElement) => {
    returnFocusRef.current = button;
    setPendingRemoval({ name, remove });
  };
  const confirmRemoval = async () => {
    if (!pendingRemoval || removing) return;
    setRemoving(true);
    try {
      await pendingRemoval.remove();
    } finally {
      setRemoving(false);
      setPendingRemoval(null);
    }
  };
  const downloadingCount = qwen.models.filter(
    (model) => model.status === "downloading" || model.status === "verifying",
  ).length;
  const ready = qwen.ready || qwen.models.length > 0;
  const loading = qwen.loading ?? (!ready && !qwen.message);
  return (
    <section className="model-section recognition-models" aria-labelledby="local-models-heading">
      <div className="section-heading">
        <div>
          <AudioLines size={18} />
          <h3 id="local-models-heading">{title ?? t("settings.recognition.localModels")}</h3>
        </div>
      </div>

      {showDirectory && <ModelDirectorySetting
        directoryText={directoryText}
        saveState={saveState}
        disabled={disabled}
        busy={downloadingCount > 0}
        title={t("settings.recognition.modelDirectory")}
        description={t("settings.recognition.modelDirectoryDescription")}
        onSetDirectoryText={onSetDirectoryText}
        onUpdateDirectory={onUpdateDirectory}
        onChooseDirectory={onChooseDirectory}
      />}

      <LocalPanelStatusGate
        ready={ready}
        loading={loading}
        error={qwen.message}
        checkingLabel={t("settings.recognition.checkingLocalModels")}
        disabled={disabled}
        onRetry={qwen.onRetry}
      >
        <div className="model-list">
          {runtime !== undefined && onDownloadRuntime && onCancelRuntimeDownload && <QwenRuntimePanel
            runtime={runtime}
            disabled={disabled}
            onDownload={onDownloadRuntime}
            onCancelDownload={onCancelRuntimeDownload}
            showWhenInstalled={showInstalledRuntime}
          />}
          {qwen.models.map((model) => {
            const busy = model.status === "downloading" || model.status === "verifying";
            const actionBusy = busyModels.has(model.id);
            const selectedModel = model.id === qwen.selectedId;
            return <article className={`model-row model-status-${model.status}`} key={model.id}>
              <div className="model-row-body">
                <div className="model-row-title">
                  <strong>{managedQwenModelLabel(model.id)}</strong>
                  {selectedModel && <span className="model-active-chip">{t("settings.recognition.inUse")}</span>}
                  {model.status !== "installed" && (
                    <span
                      className={`model-status-chip${busy ? " is-progress" : model.status === "error" || model.status === "corrupt" ? " is-error" : ""}`}
                      role="status"
                    >
                      {t(model.status === "corrupt"
                        ? "settings.translation.localStatus.corrupt"
                        : `settings.recognition.qwenStatus.${model.status}`)}
                    </span>
                  )}
                </div>
                {model.status === "corrupt" && <p>{t("settings.recognition.qwenStatus.corrupt")}</p>}
                <code>{model.repository}</code>
                {busy && <div className="model-progress-wrap">
                  <div className="model-progress-track" role="progressbar" aria-label={t("settings.recognition.downloadProgress", { name: model.id })} aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(model.progress * 100)}>
                    <span style={{ width: `${Math.max(0.02, model.progress) * 100}%` }} />
                  </div>
                  <span>{Math.round(model.progress * 100)}%</span>
                </div>}
                {model.error && (
                  <InlineAlert tone="error" compact className="model-error">
                    {localizedError(model.error, t, "errors.asr.modelDownloadFailed")}
                    <ErrorDetailDisclosure detail={model.error} />
                  </InlineAlert>
                )}
              </div>
              <span className="model-size">{formatBytes(model.total_bytes, locale)}</span>
              <div className="model-row-action">
                {busy ? <button className="secondary-button" type="button" disabled={disabled || actionBusy} onClick={() => void runModelAction(model.id, () => qwen.onCancel(model))}>{t("common.cancel")}</button>
                  : model.status === "installed" || model.status === "corrupt" ? (
                    <button className="model-delete-button" type="button" disabled={disabled || saveState === "saving"} aria-label={t("settings.recognition.deleteModel", { name: model.id })} onClick={(event) => requestRemoval(managedQwenModelLabel(model.id), () => qwen.onRemove(model), event.currentTarget)}><Trash2 size={16} />{t("common.delete")}</button>
                  )
                    : <button className="model-download-button" type="button" disabled={disabled || actionBusy} onClick={() => void runModelAction(model.id, () => qwen.onDownload(model))}><Download size={16} />{t(model.status === "error" ? "common.retry" : "common.download")}</button>}
              </div>
            </article>;
          })}
        </div>
      </LocalPanelStatusGate>
      {ready && qwen.message && (
        <InlineAlert tone="error" compact className="model-manager-feedback is-error">
          {qwen.message}
        </InlineAlert>
      )}
      <Popconfirm
        open={Boolean(pendingRemoval)}
        anchorRef={returnFocusRef}
        title={t("common.delete")}
        message={t("settings.recognition.confirmDelete", { name: pendingRemoval?.name ?? "" })}
        confirmLabel={t("common.delete")}
        busy={removing}
        icon={<Trash2 size={15} />}
        returnFocusRef={returnFocusRef}
        onClose={() => setPendingRemoval(null)}
        onConfirm={confirmRemoval}
      />
    </section>
  );
}
