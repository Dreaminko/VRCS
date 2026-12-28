import { invoke, isTauri } from "@tauri-apps/api/core";
import {
  ArrowDown,
  ArrowUp,
  Download,
  Eye,
  Link2,
  Pencil,
  Plus,
  RefreshCw,
  Trash2,
} from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { glossaryApi } from "./api";
import { localizedError } from "../../shared/app-utils";
import { Popconfirm } from "../../shared/ui/Popconfirm";
import {
  subscribeCoreGlossaryStatusesUpdated,
  subscribeCoreStreamResync,
} from "../../core-client/useCoreEventStream";
import { InlineAlert } from "../../shared/ui/InlineAlert";
import type {
  GlossaryLocalSource,
  GlossarySource,
  GlossarySourceStatus,
  GlossarySubscriptionSource,
} from "../types";
import {
  LocalGlossaryDialog,
  SubscriptionGlossaryDialog,
  SubscriptionPreviewDialog,
  type SubscriptionPreviewState,
} from "./GlossaryDialogs";
import {
  glossaryEntryDraft,
  glossaryEntryValue,
  exportFileName,
  glossarySourceId,
  validateLocalDraft,
  validateSubscriptionDraft,
  type LocalGlossaryDraft,
  type SubscriptionGlossaryDraft,
} from "./glossary-utils";

type Translate = ReturnType<typeof useTranslation>["t"];

function statusLabel(status: GlossarySourceStatus | undefined, enabled: boolean, loaded: boolean, t: Translate): string {
  if (!enabled) return t("settings.glossary.glossaryStates.disabled");
  if (!loaded) return t("settings.glossary.glossaryStates.loading");
  if (!status) return t("settings.glossary.glossaryStates.unavailable");
  const knownStates: Record<string, string> = {
    idle: t("settings.glossary.glossaryStates.idle"),
    refreshing: t("settings.glossary.glossaryStates.refreshing"),
    ready: t("settings.glossary.glossaryStates.ready"),
    stale: t("settings.glossary.glossaryStates.stale"),
    error: t("settings.glossary.glossaryStates.error"),
  };
  return knownStates[status.state] ?? status.state;
}

export function GlossaryEditor({
  sources,
  targetLanguages = ["zh-Hans"],
  disabled,
  onClearSettingsError,
  onChange,
}: {
  sources: GlossarySource[];
  targetLanguages?: string[];
  disabled: boolean;
  onClearSettingsError?: () => void;
  onChange: (
    sources: GlossarySource[],
    afterSave?: () => void,
    afterError?: () => void,
  ) => void;
}) {
  const { t } = useTranslation();
  const [statuses, setStatuses] = useState<GlossarySourceStatus[]>([]);
  const [statusesLoaded, setStatusesLoaded] = useState(false);
  const [statusError, setStatusError] = useState("");
  const [refreshingId, setRefreshingId] = useState<string | null>(null);
  const [localDraft, setLocalDraft] = useState<LocalGlossaryDraft | null>(null);
  const [subscriptionDraft, setSubscriptionDraft] = useState<SubscriptionGlossaryDraft | null>(null);
  const [previewState, setPreviewState] = useState<SubscriptionPreviewState | null>(null);
  const [editorSaving, setEditorSaving] = useState(false);
  const [editorError, setEditorError] = useState("");
  const [removing, setRemoving] = useState(false);
  const [busyActions, setBusyActions] = useState<Set<string>>(() => new Set());
  const busyActionsRef = useRef(new Set<string>());
  const returnFocusRef = useRef<HTMLButtonElement>(null);
  const [pendingRemoval, setPendingRemoval] = useState<{
    source: GlossarySource;
    name: string;
  } | null>(null);
  const removalTriggerRef = useRef<HTMLButtonElement>(null);
  const isActionBusy = (key: string) => busyActions.has(key);
  const runCardAction = async (key: string, action: () => Promise<void>) => {
    if (busyActionsRef.current.has(key)) return;
    busyActionsRef.current.add(key);
    setBusyActions(new Set(busyActionsRef.current));
    try {
      await action();
    } finally {
      busyActionsRef.current.delete(key);
      setBusyActions(new Set(busyActionsRef.current));
    }
  };
  const statusById = useMemo(
    () => new Map(statuses.map((status) => [status.id, status])),
    [statuses],
  );

  const loadStatuses = useCallback(async (preserveError = false) => {
    try {
      setStatuses(await glossaryApi.glossaryStatuses());
      setStatusesLoaded(true);
      if (!preserveError) setStatusError("");
    } catch (reason) {
      setStatusesLoaded(true);
      setStatusError(localizedError(reason, t, "errors.translation.failed"));
    }
  }, [t]);

  useEffect(() => {
    void loadStatuses();
  }, [loadStatuses]);

  useEffect(() => {
    const unsubscribeStatuses = subscribeCoreGlossaryStatusesUpdated((next) => {
      setStatuses(next);
      setStatusesLoaded(true);
    });
    const unsubscribeResync = subscribeCoreStreamResync(() => {
      void loadStatuses();
    });
    return () => {
      unsubscribeStatuses();
      unsubscribeResync();
    };
  }, [loadStatuses]);

  const persistSources = (
    next: GlossarySource[],
    afterSave?: () => void,
    afterError?: () => void,
  ) => {
    onChange(
      next,
      () => {
        void loadStatuses();
        afterSave?.();
      },
      afterError,
    );
  };

  const openLocalEditor = async (trigger: HTMLButtonElement, source?: GlossaryLocalSource) => {
    if (!source) {
      returnFocusRef.current = trigger;
      setEditorError("");
      setLocalDraft({
        id: null,
        name: "",
        entries: [glossaryEntryDraft()],
      });
      return;
    }
    await runCardAction(`edit:${source.id}`, async () => {
      returnFocusRef.current = trigger;
      setEditorError("");
      try {
        const { entries } = await glossaryApi.glossaryEntries(source.id);
        setLocalDraft({
          id: source.id,
          name: source.name,
          entries: entries.map(glossaryEntryDraft),
        });
      } catch (reason) {
        setStatusError(localizedError(reason, t, "errors.translation.failed"));
      }
    });
  };

  const openSubscriptionEditor = (trigger: HTMLButtonElement, source?: GlossarySubscriptionSource) => {
    returnFocusRef.current = trigger;
    setEditorError("");
    setSubscriptionDraft(source ? {
      id: source.id,
      url: source.url,
      displayName: source.display_name ?? "",
    } : {
      id: null,
      url: "",
      displayName: "",
    });
  };

  const openSubscriptionPreview = async (trigger: HTMLButtonElement, source: GlossarySubscriptionSource) => {
    await runCardAction(`preview:${source.id}`, async () => {
      returnFocusRef.current = trigger;
      const status = statusById.get(source.id);
      const name = source.display_name || status?.name || source.url;
      try {
        const { entries, omitted = [] } = await glossaryApi.glossaryEntries(source.id);
        setPreviewState({
          name,
          url: source.url,
          entries,
          omitted,
        });
      } catch (reason) {
        setStatusError(localizedError(reason, t, "errors.translation.failed"));
      }
    });
  };

  const saveLocalDraft = async () => {
    if (!localDraft) return;
    const validationError = validateLocalDraft(localDraft, t);
    if (validationError) {
      setEditorError(validationError);
      return;
    }
    setEditorSaving(true);
    setEditorError("");
    const id = localDraft.id ?? glossarySourceId("local");
    const name = localDraft.name.trim();
    const entries = localDraft.entries.map((draftEntry) => {
      const entry = glossaryEntryValue(draftEntry);
      return { ...entry, source: entry.source.trim() };
    });
    try {
      await glossaryApi.saveGlossaryEntries(id, entries);
    } catch (reason) {
      setEditorSaving(false);
      setEditorError(localizedError(reason, t, "settings.glossary.glossarySaveFailed"));
      return;
    }
    const existing = localDraft.id ? sources.find((source) => source.id === localDraft.id) : undefined;
    if (existing && existing.type === "local" && existing.name === name) {
      await loadStatuses();
      setEditorSaving(false);
      setLocalDraft(null);
      return;
    }
    const normalized: GlossaryLocalSource = {
      id,
      type: "local",
      name,
      enabled: existing?.enabled ?? true,
    };
    const next = localDraft.id
      ? sources.map((source) => source.id === localDraft.id ? normalized : source)
      : [normalized, ...sources];
    persistSources(next, () => {
      setEditorSaving(false);
      setLocalDraft(null);
    }, () => {
      setEditorSaving(false);
      onClearSettingsError?.();
      setEditorError(t("settings.glossary.glossarySaveFailed"));
    });
  };

  const saveSubscriptionDraft = () => {
    if (!subscriptionDraft) return;
    const validationError = validateSubscriptionDraft(subscriptionDraft, t);
    if (validationError) {
      setEditorError(validationError);
      return;
    }
    setEditorSaving(true);
    setEditorError("");
    const normalized: GlossarySubscriptionSource = {
      id: subscriptionDraft.id ?? glossarySourceId("subscription"),
      type: "subscription",
      url: subscriptionDraft.url.trim(),
      display_name: subscriptionDraft.displayName.trim() || null,
      enabled: subscriptionDraft.id
        ? (sources.find((source) => source.id === subscriptionDraft.id)?.enabled ?? true)
        : true,
    };
    const next = subscriptionDraft.id
      ? sources.map((source) => source.id === subscriptionDraft.id ? normalized : source)
      : [...sources, normalized];
    persistSources(next, () => {
      setEditorSaving(false);
      setSubscriptionDraft(null);
    }, () => {
      setEditorSaving(false);
      onClearSettingsError?.();
      setEditorError(t("settings.glossary.glossarySaveFailed"));
    });
  };

  const moveSource = (index: number, direction: -1 | 1) => {
    const targetIndex = index + direction;
    if (targetIndex < 0 || targetIndex >= sources.length) return;
    const next = [...sources];
    [next[index], next[targetIndex]] = [next[targetIndex], next[index]];
    persistSources(next);
  };

  const requestRemoval = (trigger: HTMLButtonElement, source: GlossarySource) => {
    const status = statusById.get(source.id);
    const name = source.type === "local"
      ? source.name
      : source.display_name || status?.name || source.url;
    removalTriggerRef.current = trigger;
    setPendingRemoval({ source, name });
  };

  const confirmRemoval = async () => {
    if (!pendingRemoval || removing) return;
    const removalId = pendingRemoval.source.id;
    setRemoving(true);
    try {
      await new Promise<void>((resolve) => {
        persistSources(
          sources.filter((item) => item.id !== removalId),
          () => resolve(),
          () => resolve(),
        );
      });
    } finally {
      setRemoving(false);
      setPendingRemoval(null);
    }
  };

  const refreshSource = async (id: string) => {
    setRefreshingId(id);
    setStatusError("");
    try {
      await glossaryApi.refreshGlossary(id);
      await loadStatuses();
    } catch (reason) {
      setStatusError(localizedError(reason, t, "errors.translation.failed"));
      await loadStatuses(true);
    } finally {
      setRefreshingId(null);
    }
  };

  const exportSource = async (source: GlossaryLocalSource) => {
    await runCardAction(`export:${source.id}`, async () => {
      try {
        const { entries } = await glossaryApi.glossaryEntries(source.id);
        const payload = `${JSON.stringify({
          version: 2,
          name: source.name,
          entries: entries.map((entry) => glossaryEntryValue(glossaryEntryDraft(entry))),
        }, null, 2)}\n`;
        if (isTauri()) {
          await invoke<boolean>("write_glossary_file", {
            defaultName: exportFileName(source.name),
            contents: payload,
          });
          return;
        }
        const url = URL.createObjectURL(new Blob([payload], { type: "application/json;charset=utf-8" }));
        const link = document.createElement("a");
        link.href = url;
        link.download = exportFileName(source.name);
        document.body.appendChild(link);
        link.click();
        link.remove();
        URL.revokeObjectURL(url);
      } catch (reason) {
        setStatusError(localizedError(reason, t, "settings.glossary.glossaryExportFailed"));
      }
    });
  };

  return (
    <div className="glossary-manager">
      <div className="glossary-heading">
        <span>
          <strong>{t("settings.glossary.sourcesTitle")}</strong>
          <small>{t("settings.glossary.glossaryPriorityHint")}</small>
        </span>
        <div className="glossary-heading-actions">
          <button
            className="secondary-button"
            type="button"
            disabled={disabled}
            onClick={(event) => void openLocalEditor(event.currentTarget)}
          >
            <Plus size={14} aria-hidden="true" />
            {t("settings.glossary.addGlossary")}
          </button>
          <button
            className="secondary-button"
            type="button"
            disabled={disabled}
            onClick={(event) => openSubscriptionEditor(event.currentTarget)}
          >
            <Link2 size={14} aria-hidden="true" />
            {t("settings.glossary.addSubscription")}
          </button>
        </div>
      </div>

      {statusError && (
        <InlineAlert tone="error" compact className="api-model-catalog-error">
          {statusError}
        </InlineAlert>
      )}
      <div className="glossary-list">
        {sources.length === 0 && (
          <div className="glossary-empty">
            <strong>{t("settings.glossary.noGlossaries")}</strong>
            <small>{t("settings.glossary.noGlossariesHint")}</small>
          </div>
        )}
        {sources.map((source, index) => {
          const status = statusById.get(source.id);
          const name = source.type === "local"
            ? source.name
            : source.display_name || status?.name || source.url;
          const entryCount = status?.entry_count ?? 0;
          const state = statusLabel(status, source.enabled, statusesLoaded, t);
          const statusClass = !source.enabled
            ? "disabled"
            : status?.state === "error" || status?.state === "stale"
              ? "error"
              : status?.state === "ready"
                ? "ready"
                : "pending";
          return (
            <article className={`glossary-card ${source.enabled ? "enabled" : ""}`} key={source.id}>
              <div className="glossary-card-main">
                <div className="glossary-card-title">
                  <span className={`glossary-type ${source.type}`}>
                    {t(`settings.glossary.glossaryTypes.${source.type}`)}
                  </span>
                  <strong>{name}</strong>
                </div>
                <small className={`glossary-card-detail ${source.type}`}>
                  {source.type === "subscription" ? source.url : t("settings.glossary.localGlossaryDetail")}
                </small>
                <div className="glossary-card-meta">
                  <span>{t("settings.glossary.glossaryEntryCount", { count: entryCount })}</span>
                  <span className={`glossary-status ${statusClass}`}>{state}</span>
                  {status?.omitted_entry_count ? (
                    <span>{t("settings.glossary.glossaryEntriesOmitted", { count: status.omitted_entry_count })}</span>
                  ) : null}
                </div>
                {status?.detail && (status.state === "error" || status.state === "stale") && (
                  <InlineAlert
                    tone={status.state === "stale" ? "warning" : "error"}
                    compact
                    role={status.state === "stale" ? "status" : "alert"}
                    className="glossary-status-detail"
                  >
                    {status.detail}
                  </InlineAlert>
                )}
              </div>
              <div className="glossary-card-controls">
                <button
                  className="settings-switch-button"
                  type="button"
                  role="switch"
                  aria-checked={source.enabled}
                  aria-label={t("settings.glossary.enableGlossary", { name })}
                  disabled={disabled}
                  onClick={() => persistSources(sources.map((item) => item.id === source.id
                    ? { ...item, enabled: !item.enabled }
                    : item))}
                >
                  <span className="switch-track" aria-hidden="true"><span /></span>
                </button>
                <div className="glossary-order-actions">
                  <button
                    className="api-row-icon-button"
                    type="button"
                    aria-label={t("settings.glossary.moveGlossaryUp", { name })}
                    data-tooltip={t("settings.glossary.moveUp")}
                    disabled={disabled || index === 0}
                    onClick={() => moveSource(index, -1)}
                  >
                    <ArrowUp size={15} aria-hidden="true" />
                  </button>
                  <button
                    className="api-row-icon-button"
                    type="button"
                    aria-label={t("settings.glossary.moveGlossaryDown", { name })}
                    data-tooltip={t("settings.glossary.moveDown")}
                    disabled={disabled || index === sources.length - 1}
                    onClick={() => moveSource(index, 1)}
                  >
                    <ArrowDown size={15} aria-hidden="true" />
                  </button>
                </div>
              </div>
              <div className="glossary-card-actions">
                {source.type === "local" ? (
                  <>
                    <button
                      className="secondary-button"
                      type="button"
                      disabled={disabled || isActionBusy(`edit:${source.id}`)}
                      onClick={(event) => void openLocalEditor(event.currentTarget, source)}
                    >
                      <Pencil size={14} aria-hidden="true" />
                      {t("common.edit")}
                    </button>
                    <button
                      className="secondary-button"
                      type="button"
                      disabled={disabled || isActionBusy(`export:${source.id}`)}
                      onClick={() => void exportSource(source)}
                    >
                      <Download size={14} aria-hidden="true" />
                      {t("settings.glossary.exportGlossary")}
                    </button>
                  </>
                ) : (
                  <>
                    <button
                      className="secondary-button"
                      type="button"
                      disabled={disabled || isActionBusy(`preview:${source.id}`)}
                      onClick={(event) => void openSubscriptionPreview(event.currentTarget, source)}
                    >
                      <Eye size={14} aria-hidden="true" />
                      {t("settings.glossary.preview")}
                    </button>
                    <button
                      className="secondary-button"
                      type="button"
                      disabled={disabled || refreshingId === source.id}
                      onClick={() => void refreshSource(source.id)}
                    >
                      <RefreshCw className={refreshingId === source.id ? "spin" : ""} size={14} aria-hidden="true" />
                      {t("common.refresh")}
                    </button>
                    <button
                      className="secondary-button"
                      type="button"
                      disabled={disabled}
                      onClick={(event) => openSubscriptionEditor(event.currentTarget, source)}
                    >
                      <Pencil size={14} aria-hidden="true" />
                      {t("common.edit")}
                    </button>
                  </>
                )}
                <button
                  className="secondary-button api-danger-button"
                  type="button"
                  disabled={disabled}
                  onClick={(event) => requestRemoval(event.currentTarget, source)}
                >
                  <Trash2 size={14} aria-hidden="true" />
                  {t("common.delete")}
                </button>
              </div>
            </article>
          );
        })}
      </div>

      <LocalGlossaryDialog
        open={Boolean(localDraft)}
        draft={localDraft}
        targetLanguages={targetLanguages}
        saving={editorSaving}
        error={editorError}
        returnFocusRef={returnFocusRef}
        onChange={(draft) => {
          setEditorError("");
          setLocalDraft(draft);
        }}
        onError={setEditorError}
        onSave={() => void saveLocalDraft()}
        onClose={() => {
          setEditorError("");
          setLocalDraft(null);
        }}
      />
      <SubscriptionGlossaryDialog
        open={Boolean(subscriptionDraft)}
        draft={subscriptionDraft}
        saving={editorSaving}
        error={editorError}
        returnFocusRef={returnFocusRef}
        onChange={(draft) => {
          setEditorError("");
          setSubscriptionDraft(draft);
        }}
        onSave={saveSubscriptionDraft}
        onClose={() => {
          setEditorError("");
          setSubscriptionDraft(null);
        }}
      />
      <SubscriptionPreviewDialog
        open={Boolean(previewState)}
        preview={previewState}
        returnFocusRef={returnFocusRef}
        onClose={() => setPreviewState(null)}
      />
      <Popconfirm
        open={Boolean(pendingRemoval)}
        anchorRef={removalTriggerRef}
        title={t("common.delete")}
        message={t("settings.glossary.confirmDeleteGlossary", { name: pendingRemoval?.name ?? "" })}
        confirmLabel={t("common.delete")}
        busy={removing}
        icon={<Trash2 size={15} />}
        returnFocusRef={removalTriggerRef}
        onClose={() => {
          if (!removing) setPendingRemoval(null);
        }}
        onConfirm={confirmRemoval}
      />
    </div>
  );
}
