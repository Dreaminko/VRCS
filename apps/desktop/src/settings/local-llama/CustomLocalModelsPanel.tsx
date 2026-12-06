import { Cpu, Download, FlaskConical, Pencil, Play, Plus, RefreshCw, Square, Trash2 } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { localizedError } from "../../app/app-utils";
import { ConfirmDialog } from "../../app/components/ConfirmDialog";
import { providersApi } from "../../providers/api";
import { refreshApiProfileCatalog } from "../../providers/useApiProfileCatalog";
import { InlineAlert } from "../../shared/ui/InlineAlert";
import {
  localLlamaApi,
  type CustomLocalModelView,
  type LocalLlamaModelsState,
} from "../local-llama-api";
import { formatBytes } from "../settings-derived";
import { CustomLocalModelDialog } from "./CustomLocalModelDialog";

interface RowFeedback {
  tone: "info" | "error";
  text: string;
}

export function CustomLocalModelsPanel({
  locale,
  disabled,
}: {
  locale: string;
  disabled: boolean;
}) {
  const { t } = useTranslation();
  const [state, setState] = useState<LocalLlamaModelsState | null>(null);
  const [loadError, setLoadError] = useState("");
  const [busyId, setBusyId] = useState<string | null>(null);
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

  const load = useCallback(async () => {
    try {
      const next = await localLlamaApi.status();
      if (!mountedRef.current) return;
      setState(next);
      setLoadError("");
    } catch (reason) {
      if (mountedRef.current) {
        setLoadError(localizedError(reason, t, "errors.localLlama.loadFailed"));
      }
    }
  }, [t]);

  useEffect(() => {
    void load();
  }, [load]);

  const runtime = state?.runtime ?? null;
  const installing = runtime?.installation.status === "downloading"
    || runtime?.installation.status === "verifying";

  useEffect(() => {
    if (!installing && runtime?.status !== "loading") return;
    const timer = window.setTimeout(() => {
      void load();
    }, 900);
    return () => window.clearTimeout(timer);
  }, [installing, load, runtime?.status]);

  const handleSaved = async () => {
    await load();
    await refreshApiProfileCatalog(true).catch(() => undefined);
  };

  const runRuntimeAction = async (action: () => Promise<unknown>) => {
    if (runtimeBusy) return;
    setRuntimeBusy(true);
    setLoadError("");
    try {
      await action();
      await load();
    } catch (reason) {
      setLoadError(localizedError(reason, t, "errors.localLlama.runtimeFailed"));
    } finally {
      setRuntimeBusy(false);
    }
  };

  const runModelAction = async (model: CustomLocalModelView, kind: "load" | "test") => {
    if (busyId) return;
    setBusyId(model.id);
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
                device: (result.device ?? "cpu").toUpperCase(),
                output: result.output_preview || "OK",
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
      if (mountedRef.current) setBusyId(null);
    }
  };

  const confirmDelete = async () => {
    if (!pendingDelete || busyId) return;
    setBusyId(pendingDelete.id);
    try {
      const result = await localLlamaApi.deleteModel(pendingDelete.id);
      if (mountedRef.current) setState(result.state);
      await refreshApiProfileCatalog(true).catch(() => undefined);
    } catch (reason) {
      if (mountedRef.current) {
        setLoadError(localizedError(reason, t, "errors.localLlama.deleteFailed"));
      }
    } finally {
      if (mountedRef.current) {
        setBusyId(null);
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
        <div className="custom-llama-header-actions">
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
            className="primary-button"
            type="button"
            disabled={disabled || Boolean(busyId)}
            onClick={() => {
              setEditing(null);
              setDialogOpen(true);
            }}
          >
            <Plus size={16} />
            {t("settings.localLlama.importButton")}
          </button>
        </div>
      </div>

      {!state ? (
        <div className="model-list-pending" role="status">
          <RefreshCw size={17} />
          <span>{t("settings.localLlama.checking")}</span>
        </div>
      ) : (
        <div className="model-list">
          {runtime && (!runtime.runtime_available || runtime.error) && (
            <article className={`model-row model-status-${runtime.status}`}>
              <div className="model-row-body">
                <div className="model-row-title">
                  <strong>{t("settings.translation.localRuntimeTitle")}</strong>
                  {runtime.device && (
                    <span className="model-size">{runtime.device.toUpperCase()}</span>
                  )}
                </div>
                <p role="status">
                  {runtime.runtime_available
                    ? t(`settings.translation.localStatus.${runtime.status}`)
                    : runtime.installation.update_available
                      ? t("settings.translation.localRuntimeUpdate")
                      : t("settings.translation.localRuntimeMissing")}
                </p>
                {runtime.error && (
                  <InlineAlert tone="error" compact className="model-error">
                    {runtime.error}
                  </InlineAlert>
                )}
              </div>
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
            <article className="model-row custom-llama-empty">
              <div className="model-row-body">
                <strong>{t("settings.localLlama.emptyTitle")}</strong>
                <p>{t("settings.localLlama.emptyDescription")}</p>
              </div>
            </article>
          ) : (
            models.map((model) => {
              const active = runtime?.active_model_id === model.id && runtime.status === "ready";
              const loadingThis = runtime?.active_model_id === model.id && runtime.status === "loading";
              const rowBusy = busyId === model.id || loadingThis;
              const rowFeedback = feedback[model.id];
              const metaParts = [
                model.metadata.architecture,
                model.metadata.quantization,
                ...model.capabilities.map((cap) => t(`settings.apiManagement.capabilities.${cap}`)),
              ].filter(Boolean);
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
                        </span>
                      )}
                      {model.status === "missing" && (
                        <span className="model-active-chip is-missing">
                          {t("settings.localLlama.missingBadge")}
                        </span>
                      )}
                      <span className="model-size">{formatBytes(model.total_bytes, locale)}</span>
                    </div>
                    <p>{metaParts.join(" · ")}</p>
                    <code title={model.model_path}>{model.model_path}</code>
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
                  <div className="model-row-action">
                    <button
                      className="api-row-icon-button"
                      type="button"
                      disabled={disabled || rowBusy || model.status !== "ready" || !runtime?.runtime_available}
                      aria-label={t("settings.localLlama.testAction")}
                      data-tooltip={t("settings.localLlama.testAction")}
                      onClick={() => void runModelAction(model, "test")}
                    >
                      <FlaskConical size={15} className={busyId === model.id ? "spin" : undefined} />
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
                        <Play size={14} />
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
      )}

      {loadError && (
        <InlineAlert tone="error" compact className="model-manager-feedback is-error">
          {loadError}
        </InlineAlert>
      )}

      <CustomLocalModelDialog
        open={dialogOpen}
        locale={locale}
        initial={editing}
        returnFocusRef={editing ? editButtonRef : addButtonRef}
        onClose={() => setDialogOpen(false)}
        onSaved={handleSaved}
      />

      <ConfirmDialog
        open={Boolean(pendingDelete)}
        title={t("settings.localLlama.deleteTitle")}
        message={t("settings.localLlama.confirmDelete", { name: pendingDelete?.name ?? "" })}
        confirmLabel={t("common.delete")}
        busy={Boolean(pendingDelete && busyId === pendingDelete.id)}
        icon={<Trash2 size={16} />}
        returnFocusRef={deleteButtonRef}
        onClose={() => setPendingDelete(null)}
        onConfirm={() => void confirmDelete()}
      />
    </section>
  );
}
