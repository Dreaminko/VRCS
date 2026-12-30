import { Cpu, Download, FlaskConical, FolderOpen, Image, LoaderCircle, Pencil, Play, Plus, Square, Trash2 } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { localizedError } from "../../shared/app-utils";
import { Popconfirm } from "../../shared/ui/Popconfirm";
import { ErrorDetailDisclosure } from "../../shared/ui/ErrorDetailDisclosure";
import { providersApi } from "../../providers/api";
import { refreshApiProfileCatalog } from "../../providers/useApiProfileCatalog";
import { InlineAlert } from "../../shared/ui/InlineAlert";
import {
  isDedicatedTranslationProtocol,
  localLlamaApi,
  refreshLocalLlamaModels,
  splitLocalPath,
  type CustomLocalModelView,
  type LocalLlamaModelsState,
} from "../local-llama-api";
import { formatBytes } from "../settings-derived";
import { notifyLocalRuntimeAvailable } from "../local-gpu";
import { LocalPanelStatusGate } from "../shared/LocalPanelStatusGate";
import { useLocalPanelStatus } from "../shared/useLocalPanelStatus";
import { CustomLocalModelDialog } from "./CustomLocalModelDialog";

interface RowFeedback {
  tone: "info" | "error";
  text: string;
}

export function isCustomLocalModelsBusy(state: LocalLlamaModelsState | null): boolean {
  if (!state) return false;
  return state.runtime.status === "loading"
    || state.runtime.installation.status === "downloading"
    || state.runtime.installation.status === "verifying";
}

export function CustomLocalModelsPanel({
  locale,
  disabled,
  hideRuntimeRow = false,
  runtimeAvailable,
}: {
  locale: string;
  disabled: boolean;
  hideRuntimeRow?: boolean;
  runtimeAvailable?: boolean;
}) {
  const { t } = useTranslation();
  const {
    data: state,
    setData: setState,
    loading: statusLoading,
    error: statusError,
    load,
    retry: retryStatus,
  } = useLocalPanelStatus<LocalLlamaModelsState>({
    fetcher: localLlamaApi.status,
    formatError: (reason) => localizedError(reason, t, "errors.localLlama.loadFailed"),
  });
  const [actionError, setActionError] = useState("");
  const [busyAction, setBusyAction] = useState<{
    id: string;
    kind: "load" | "test" | "delete";
  } | null>(null);
  const [runtimeBusy, setRuntimeBusy] = useState(false);
  const [feedback, setFeedback] = useState<Record<string, RowFeedback>>({});
  const [dialogOpen, setDialogOpen] = useState(false);
  const [editing, setEditing] = useState<CustomLocalModelView | null>(null);
  const [pendingDelete, setPendingDelete] = useState<CustomLocalModelView | null>(null);
  const addButtonRef = useRef<HTMLButtonElement>(null);
  const editButtonRef = useRef<HTMLButtonElement>(null);
  const deleteButtonRef = useRef<HTMLButtonElement>(null);
  const mountedRef = useRef(true);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  useEffect(() => {
    void load();
  }, [load, runtimeAvailable]);

  const runtime = state?.runtime ?? null;
  useEffect(() => {
    if (runtime) notifyLocalRuntimeAvailable(runtime.runtime_available);
  }, [runtime?.runtime_available]);
  const installing = runtime?.installation.status === "downloading"
    || runtime?.installation.status === "verifying";
  const pollingBusy = isCustomLocalModelsBusy(state);

  useEffect(() => {
    if (!pollingBusy) return;
    let cancelled = false;
    let inFlight = false;
    let timer: number | null = null;
    const schedule = (delay = 900) => {
      if (cancelled || document.hidden || timer !== null) return;
      timer = window.setTimeout(() => {
        timer = null;
        void tick();
      }, delay);
    };
    const tick = async () => {
      if (cancelled || document.hidden || inFlight) return;
      if (timer !== null) {
        window.clearTimeout(timer);
        timer = null;
      }
      inFlight = true;
      let next: LocalLlamaModelsState | null;
      try {
        next = await load();
      } finally {
        inFlight = false;
      }
      if (cancelled) return;
      if (next === null) schedule(3_000);
      else if (isCustomLocalModelsBusy(next)) schedule(900);
    };
    const onVisibility = () => {
      if (document.hidden) {
        if (timer !== null) {
          window.clearTimeout(timer);
          timer = null;
        }
        return;
      }
      void tick();
    };
    document.addEventListener("visibilitychange", onVisibility);
    schedule();
    return () => {
      cancelled = true;
      if (timer !== null) window.clearTimeout(timer);
      document.removeEventListener("visibilitychange", onVisibility);
    };
  }, [load, pollingBusy]);

  const handleSaved = async () => {
    await load();
    await Promise.all([
      refreshApiProfileCatalog(true),
      refreshLocalLlamaModels(true),
    ]).catch(() => undefined);
  };

  const runRuntimeAction = async (action: () => Promise<unknown>) => {
    if (runtimeBusy) return;
    setRuntimeBusy(true);
    setActionError("");
    try {
      await action();
      await load();
    } catch (reason) {
      setActionError(localizedError(reason, t, "errors.localLlama.runtimeFailed"));
    } finally {
      setRuntimeBusy(false);
    }
  };

  const runModelAction = async (model: CustomLocalModelView, kind: "load" | "test") => {
    if (busyAction) return;
    setBusyAction({ id: model.id, kind });
    setFeedback((current) => {
      const next = { ...current };
      delete next[model.id];
      return next;
    });
    try {
      if (kind === "load") {
        const next = await localLlamaApi.loadModel(model.id);
        if (mountedRef.current) setState(next);
      } else {
        const result = await localLlamaApi.testModel(model.id);
        await load();
        if (mountedRef.current) {
          setFeedback((current) => ({
            ...current,
            [model.id]: {
              tone: "info",
              text: t("settings.localLlama.testSuccess", {
                ms: result.latency_ms,
                device: result.device === "gpu" && result.device_name
                  ? `GPU (${result.device_name})`
                  : (result.device ?? "cpu").toUpperCase(),
                output: result.output_preview || t("common.ok"),
              }),
            },
          }));
        }
      }
    } catch (reason) {
      if (mountedRef.current) {
        setFeedback((current) => ({
          ...current,
          [model.id]: {
            tone: "error",
            text: localizedError(reason, t, "errors.localLlama.runtimeFailed"),
          },
        }));
      }
    } finally {
      if (mountedRef.current) setBusyAction(null);
    }
  };

  const confirmDelete = async () => {
    if (!pendingDelete || busyAction) return;
    setBusyAction({ id: pendingDelete.id, kind: "delete" });
    try {
      const result = await localLlamaApi.deleteModel(pendingDelete.id);
      if (mountedRef.current) setState(result.state);
      await Promise.all([
        refreshApiProfileCatalog(true),
        refreshLocalLlamaModels(true),
      ]).catch(() => undefined);
    } catch (reason) {
      if (mountedRef.current) {
        setActionError(localizedError(reason, t, "errors.localLlama.deleteFailed"));
      }
    } finally {
      if (mountedRef.current) {
        setBusyAction(null);
        setPendingDelete(null);
      }
    }
  };

  const models = state?.models ?? [];

  return (
    <section className="model-section custom-llama-models" aria-labelledby="custom-llama-heading">
      <div className="section-heading">
        <div>
          <Cpu size={18} />
          <h3 id="custom-llama-heading">{t("settings.localLlama.title")}</h3>
        </div>
        <div className="settings-inline-actions custom-llama-header-actions">
          {runtime && runtime.status === "ready" && (
            <button
              className="secondary-button"
              type="button"
              disabled={disabled || runtimeBusy}
              onClick={() => void runRuntimeAction(localLlamaApi.unloadModel)}
            >
              <Square size={13} />
              {t("settings.localLlama.unload")}
            </button>
          )}
          <button
            ref={addButtonRef}
            className="primary-button api-add-button custom-llama-import-button"
            type="button"
            disabled={disabled || Boolean(busyAction)}
            onClick={() => {
              setEditing(null);
              setDialogOpen(true);
            }}
          >
            <Plus size={16} aria-hidden="true" />
            {t("settings.localLlama.importButton")}
          </button>
        </div>
      </div>

      <LocalPanelStatusGate
        ready={Boolean(state)}
        loading={statusLoading}
        error={statusError}
        checkingLabel={t("settings.localLlama.checking")}
        disabled={disabled}
        onRetry={retryStatus}
      >
        <div className="model-list">
          {!hideRuntimeRow && runtime && (!runtime.runtime_available || runtime.error) && (
            <article className={`model-row model-status-${runtime.status}`}>
              <div className="model-row-body">
                <div className="model-row-title">
                  <strong>{t("settings.localLlama.runtimeTitle")}</strong>
                  {runtime.device && (
                    <span className="model-selection-badge">{runtime.device.toUpperCase()}</span>
                  )}
                </div>
                <p role="status">
                  {installing
                    ? t(`settings.recognition.qwenStatus.${runtime.installation.status}`)
                    : runtime.runtime_available
                      ? t(`settings.translation.localStatus.${runtime.status}`)
                      : runtime.installation.update_available
                        ? t("settings.localLlama.runtimeUpdate")
                        : t("settings.localLlama.runtimeMissing")}
                </p>
                {installing && (
                  <div className="model-progress-wrap">
                    <div
                      className="model-progress-track"
                      role="progressbar"
                      aria-label={t("settings.localLlama.runtimeTitle")}
                      aria-valuemin={0}
                      aria-valuemax={100}
                      aria-valuenow={Math.round(runtime.installation.progress * 100)}
                    >
                      <span style={{ width: `${Math.max(0.02, runtime.installation.progress) * 100}%` }} />
                    </div>
                    <span>{Math.round(runtime.installation.progress * 100)}%</span>
                  </div>
                )}
                {runtime.error && (
                  <InlineAlert tone="error" compact className="model-error">
                    {localizedError(runtime.error, t, "errors.localLlama.runtimeFailed")}
                    <ErrorDetailDisclosure detail={runtime.error} />
                  </InlineAlert>
                )}
              </div>
              {runtime.installation.total_bytes > 0 && (
                <span className="model-size">{formatBytes(runtime.installation.total_bytes, locale)}</span>
              )}
              <div className="model-row-action">
                {!runtime.runtime_available && (
                  installing ? (
                    <button
                      className="secondary-button"
                      type="button"
                      disabled={disabled || runtimeBusy}
                      onClick={() => void runRuntimeAction(providersApi.cancelQwenRuntimeDownload)}
                    >
                      <Square size={14} />
                      {t("common.cancel")}
                    </button>
                  ) : (
                    <button
                      className="model-download-button"
                      type="button"
                      disabled={disabled || runtimeBusy}
                      onClick={() => void runRuntimeAction(providersApi.downloadQwenRuntime)}
                    >
                      <Download size={16} />
                      {t(
                        runtime.installation.update_available
                          ? "settings.translation.localUpdateRuntime"
                          : "settings.translation.localDownloadRuntime",
                      )}
                    </button>
                  )
                )}
              </div>
            </article>
          )}

          {models.length === 0 ? (
            <div className="api-profile-empty custom-llama-empty">
              <span className="custom-llama-empty-icon" aria-hidden="true">
                <Cpu size={16} />
              </span>
              <div className="custom-llama-empty-copy">
                <strong>{t("settings.localLlama.emptyTitle")}</strong>
                <small>{t("settings.localLlama.emptyDescription")}</small>
              </div>
            </div>
          ) : (
            models.map((model) => {
              const active = runtime?.active_model_id === model.id && runtime.status === "ready";
              const loadingThis = runtime?.active_model_id === model.id && runtime.status === "loading";
              const testingThis = busyAction?.id === model.id && busyAction.kind === "test";
              const loadingAction = busyAction?.id === model.id && busyAction.kind === "load";
              const rowBusy = busyAction?.id === model.id || loadingThis;
              const rowFeedback = feedback[model.id];
              const badgeItems = [
                model.metadata.architecture,
                model.metadata.quantization,
                isDedicatedTranslationProtocol(model.effective_translation_protocol)
                  ? t(`settings.localLlama.translationProtocols.${model.effective_translation_protocol}`)
                  : null,
                model.shard_files.length > 1
                  ? t("settings.localLlama.shardCount", { count: model.shard_files.length })
                  : null,
                model.mmproj_path ? t("settings.localLlama.mmprojBadge") : null,
                ...model.capabilities.map((cap) => t(`settings.apiManagement.capabilities.${cap}`)),
              ].filter((item): item is string => Boolean(item));
              return (
                <article
                  key={model.id}
                  className={`model-row model-status-${model.status === "missing" ? "error" : "installed"}`}
                >
                  <div className="model-row-body">
                    <div className="model-row-title">
                      <strong>{model.name}</strong>
                      {active && (
                        <span className="model-active-chip">
                          {t("settings.recognition.inUse")} · {(runtime?.device ?? "cpu").toUpperCase()}
                          {runtime?.device === "gpu" && runtime.device_name ? ` · ${runtime.device_name}` : ""}
                        </span>
                      )}
                      {loadingThis && (
                        <span className="model-active-chip is-loading">
                          <LoaderCircle size={11} className="spinning" aria-hidden="true" />
                          {t("settings.localLlama.loadingBadge")}
                        </span>
                      )}
                      {model.status === "missing" && (
                        <span className="model-active-chip is-missing">
                          {t("settings.localLlama.missingBadge")}
                        </span>
                      )}
                    </div>
                    <div className="model-selection-badges custom-llama-row-badges">
                      {badgeItems.map((badge, index) => (
                        <span className="model-selection-badge" key={`${index}:${badge}`}>{badge}</span>
                      ))}
                    </div>
                    {(() => {
                      const mainPath = splitLocalPath(model.model_path);
                      const mmprojPath = model.mmproj_path ? splitLocalPath(model.mmproj_path) : null;
                      return (
                        <>
                          <div className="custom-llama-path-display" title={mainPath.full}>
                            <FolderOpen size={13} aria-hidden="true" />
                            <span className="custom-llama-path-text">
                              {mainPath.dir && <span className="custom-llama-path-dir">{mainPath.dir}</span>}
                              <span className="custom-llama-path-file">{mainPath.file}</span>
                            </span>
                          </div>
                          {mmprojPath && (
                            <div className="custom-llama-path-display is-mmproj" title={mmprojPath.full}>
                              <Image size={13} aria-hidden="true" />
                              <span className="custom-llama-path-text">
                                {mmprojPath.dir && <span className="custom-llama-path-dir">{mmprojPath.dir}</span>}
                                <span className="custom-llama-path-file">{mmprojPath.file}</span>
                              </span>
                            </div>
                          )}
                        </>
                      );
                    })()}
                    {rowFeedback && (
                      <InlineAlert
                        tone={rowFeedback.tone === "error" ? "error" : "info"}
                        compact
                        className="model-error"
                      >
                        {rowFeedback.text}
                      </InlineAlert>
                    )}
                  </div>
                  <span className="model-size">{formatBytes(model.total_bytes, locale)}</span>
                  <div className="model-row-action">
                    <button
                      className="api-row-icon-button"
                      type="button"
                      disabled={disabled || rowBusy || model.status !== "ready" || !runtime?.runtime_available}
                      aria-label={t("settings.localLlama.testAction")}
                      data-tooltip={t("settings.localLlama.testAction")}
                      onClick={() => void runModelAction(model, "test")}
                    >
                      {testingThis ? <LoaderCircle size={14} className="spinning" /> : <FlaskConical size={15} />}
                    </button>
                    {active ? (
                      <button
                        className="api-row-icon-button"
                        type="button"
                        disabled={disabled || runtimeBusy}
                        aria-label={t("settings.localLlama.unload")}
                        data-tooltip={t("settings.localLlama.unload")}
                        onClick={() => void runRuntimeAction(localLlamaApi.unloadModel)}
                      >
                        <Square size={14} />
                      </button>
                    ) : (
                      <button
                        className="api-row-icon-button"
                        type="button"
                        disabled={disabled || rowBusy || model.status !== "ready" || !runtime?.runtime_available}
                        aria-label={t("settings.localLlama.loadAction")}
                        data-tooltip={t("settings.localLlama.loadAction")}
                        onClick={() => void runModelAction(model, "load")}
                      >
                        {loadingAction ? <LoaderCircle size={14} className="spinning" /> : <Play size={14} />}
                      </button>
                    )}
                    <button
                      className="api-row-icon-button"
                      type="button"
                      disabled={disabled || rowBusy}
                      aria-label={t("common.edit")}
                      data-tooltip={t("common.edit")}
                      onClick={(event) => {
                        editButtonRef.current = event.currentTarget;
                        setEditing(model);
                        setDialogOpen(true);
                      }}
                    >
                      <Pencil size={15} />
                    </button>
                    <button
                      className="api-row-icon-button danger"
                      type="button"
                      disabled={disabled || rowBusy}
                      aria-label={t("common.delete")}
                      data-tooltip={t("common.delete")}
                      onClick={(event) => {
                        deleteButtonRef.current = event.currentTarget;
                        setPendingDelete(model);
                      }}
                    >
                      <Trash2 size={15} />
                    </button>
                  </div>
                </article>
              );
            })
          )}
        </div>
      </LocalPanelStatusGate>

      {((Boolean(state) && statusError) || actionError || (hideRuntimeRow && runtime?.error)) && (() => {
        const primaryError = (Boolean(state) ? statusError : "") || actionError;
        const rawRuntimeError = !primaryError && hideRuntimeRow ? runtime?.error ?? "" : "";
        return (
          <InlineAlert tone="error" compact className="model-manager-feedback is-error">
            {primaryError || localizedError(rawRuntimeError, t, "errors.localLlama.runtimeFailed")}
            <ErrorDetailDisclosure detail={rawRuntimeError} />
          </InlineAlert>
        );
      })()}

      <CustomLocalModelDialog
        open={dialogOpen}
        locale={locale}
        initial={editing}
        returnFocusRef={editing ? editButtonRef : addButtonRef}
        onClose={() => setDialogOpen(false)}
        onSaved={handleSaved}
      />

      <Popconfirm
        open={Boolean(pendingDelete)}
        anchorRef={deleteButtonRef}
        title={t("settings.localLlama.deleteTitle")}
        message={t("settings.localLlama.confirmDelete", { name: pendingDelete?.name ?? "" })}
        confirmLabel={t("common.delete")}
        busy={Boolean(pendingDelete && busyAction?.id === pendingDelete.id && busyAction.kind === "delete")}
        icon={<Trash2 size={15} />}
        returnFocusRef={deleteButtonRef}
        onClose={() => setPendingDelete(null)}
        onConfirm={() => void confirmDelete()}
      />
    </section>
  );
}
