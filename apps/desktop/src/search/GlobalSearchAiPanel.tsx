import { useTranslation } from "react-i18next";
import {
  ArrowRight,
  Bot,
  Check,
  Languages,
  LoaderCircle,
  MessageSquarePlus,
  Mic,
  SlidersHorizontal,
  X,
} from "lucide-react";

import { InlineAlert } from "../shared/ui/InlineAlert";
import type {
  CommandActionKind,
  PresetPreview,
  SettingsPreview,
} from "./command-ai-api";
import { formatSettingsDiffChanges } from "./settings-diff-format";
import type { SearchAiState } from "./useGlobalSearchAi";

const MAX_VISIBLE_DIFF_ROWS = 8;

function actionIcon(kind: CommandActionKind) {
  switch (kind) {
    case "set_capture":
      return Mic;
    case "new_conversation":
      return MessageSquarePlus;
    case "apply_language_preset":
      return Languages;
    case "update_settings":
      return SlidersHorizontal;
    default:
      return Bot;
  }
}

function isSettingsPreview(preview: unknown): preview is SettingsPreview {
  return Boolean(
    preview
    && typeof preview === "object"
    && Array.isArray((preview as SettingsPreview).changes),
  );
}

function isPresetPreview(preview: unknown): preview is PresetPreview {
  return Boolean(
    preview
    && typeof preview === "object"
    && typeof (preview as PresetPreview).preset_name === "string",
  );
}

export function GlobalSearchAiPanel({
  state,
  onConfirm,
  onCancel,
  onOpenModelAssignments,
}: {
  state: SearchAiState;
  onConfirm: () => void;
  onCancel: () => void;
  onOpenModelAssignments: () => void;
}) {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? i18n.language ?? "en-US";

  if (state.status === "idle") return null;

  if (state.status === "planning") {
    return (
      <section className="global-search-ai-card is-loading" aria-live="polite">
        <div className="global-search-ai-head">
          <span className="global-search-ai-title">
            <LoaderCircle size={14} className="spinning" aria-hidden="true" />
            <strong>{t("globalSearch.ai.planning")}</strong>
          </span>
          <button
            type="button"
            className="global-search-ai-dismiss"
            aria-label={t("common.cancel")}
            onClick={onCancel}
          >
            <X size={13} aria-hidden="true" />
          </button>
        </div>
        <p className="global-search-ai-query">{state.query}</p>
      </section>
    );
  }

  if (state.status === "error" && state.error) {
    const isNotConfigured = state.error.code === "command_ai.not_configured";
    return (
      <div className="global-search-ai-error-wrap">
        <InlineAlert
          tone="error"
          compact
          actionLabel={isNotConfigured ? t("globalSearch.ai.openModelSettings") : undefined}
          onAction={isNotConfigured ? onOpenModelAssignments : undefined}
          onClose={onCancel}
        >
          {state.error.message}
        </InlineAlert>
      </div>
    );
  }

  const plan = state.plan;
  if (!plan) return null;

  const action = plan.action ?? null;
  const ActionIcon = action ? actionIcon(action.kind) : Bot;

  if (state.status === "executed" && action) {
    return (
      <section className="global-search-ai-card is-executed" aria-live="polite">
        <div className="global-search-ai-head">
          <span className="global-search-ai-title">
            <span className="global-search-ai-status-icon is-success" aria-hidden="true">
              <Check size={12} />
            </span>
            <strong>{action.title}</strong>
            <span className="global-search-ai-badge is-success">
              {t("globalSearch.ai.executed")}
            </span>
          </span>
          <button
            type="button"
            className="global-search-ai-dismiss"
            aria-label={t("common.close")}
            onClick={onCancel}
          >
            <X size={13} aria-hidden="true" />
          </button>
        </div>
        {plan.reply && <p className="global-search-ai-reply">{plan.reply}</p>}
      </section>
    );
  }

  const formattedChanges = action?.kind === "update_settings" && isSettingsPreview(action.preview)
    ? formatSettingsDiffChanges(action.preview.changes, locale, t)
    : [];
  const visibleChanges = formattedChanges.slice(0, MAX_VISIBLE_DIFF_ROWS);
  const hiddenChangeCount = Math.max(0, formattedChanges.length - visibleChanges.length);
  const presetName = action?.kind === "apply_language_preset" && isPresetPreview(action.preview)
    ? action.preview.preset_name
    : null;
  const captureAction = action?.kind === "set_capture" && typeof action.params.action === "string"
    ? action.params.action
    : null;

  const executing = state.status === "executing";

  return (
    <section
      className={`global-search-ai-card${action ? " is-confirm" : " is-reply"}`}
      aria-live="polite"
    >
      <div className="global-search-ai-head">
        <span className="global-search-ai-title">
          <ActionIcon size={14} className="global-search-ai-icon" aria-hidden="true" />
          <strong>{action ? action.title : t("globalSearch.ai.title")}</strong>
          {plan.model && (
            <span className="global-search-ai-model" title={plan.model}>
              {plan.model}
            </span>
          )}
          {action?.requires_confirmation && (
            <span className="global-search-ai-badge is-confirm">
              {t("globalSearch.ai.confirmRequired")}
            </span>
          )}
        </span>
        <button
          type="button"
          className="global-search-ai-dismiss"
          aria-label={t("common.close")}
          disabled={executing}
          onClick={onCancel}
        >
          <X size={13} aria-hidden="true" />
        </button>
      </div>

      {plan.reply && <p className="global-search-ai-reply">{plan.reply}</p>}
      {action?.summary && action.summary !== plan.reply && visibleChanges.length === 0 && (
        <p className="global-search-ai-summary">{action.summary}</p>
      )}

      {visibleChanges.length > 0 && (
        <div className="global-search-ai-diff" role="region" aria-label={t("globalSearch.ai.changesLabel")}>
          {visibleChanges.map((change) => (
            <div key={change.key} className="global-search-ai-diff-row" title={change.rawPath}>
              <span className="global-search-ai-diff-label">
                {change.section && (
                  <span className="global-search-ai-diff-section">{change.section}</span>
                )}
                <span>{change.label}</span>
              </span>
              <span className="global-search-ai-diff-values">
                {change.kind === "changed" && (
                  <>
                    <span className="global-search-ai-diff-before">{change.before}</span>
                    <ArrowRight size={11} aria-hidden="true" />
                    <span className="global-search-ai-diff-after">{change.after}</span>
                  </>
                )}
                {change.kind === "added" && (
                  <span className="global-search-ai-diff-after">+ {change.after}</span>
                )}
                {change.kind === "removed" && (
                  <span className="global-search-ai-diff-before">- {change.before}</span>
                )}
              </span>
            </div>
          ))}
          {hiddenChangeCount > 0 && (
            <p className="global-search-ai-diff-more">
              {t("globalSearch.ai.moreChanges", { count: hiddenChangeCount })}
            </p>
          )}
        </div>
      )}

      {presetName && (
        <div className="global-search-ai-meta-pill">
          <Languages size={12} aria-hidden="true" />
          <span>{presetName}</span>
        </div>
      )}

      {captureAction && (
        <div className="global-search-ai-meta-pill">
          <Mic size={12} aria-hidden="true" />
          <span>
            {t(captureAction === "start"
              ? "globalSearch.ai.captureStart"
              : "globalSearch.ai.captureStop")}
          </span>
        </div>
      )}

      {action?.kind === "new_conversation" && (
        <div className="global-search-ai-meta-pill">
          <MessageSquarePlus size={12} aria-hidden="true" />
          <span>{t("conversations.create")}</span>
        </div>
      )}

      {action?.requires_confirmation && (
        <div className="global-search-ai-actions">
          <button
            type="button"
            className="global-search-ai-btn is-primary"
            disabled={executing}
            onClick={onConfirm}
          >
            {executing ? (
              <LoaderCircle size={13} className="spinning" aria-hidden="true" />
            ) : (
              <Check size={13} aria-hidden="true" />
            )}
            <span>{t(executing ? "globalSearch.ai.executing" : "globalSearch.ai.confirm")}</span>
          </button>
          <button
            type="button"
            className="global-search-ai-btn"
            disabled={executing}
            onClick={onCancel}
          >
            <span>{t("common.cancel")}</span>
          </button>
        </div>
      )}
    </section>
  );
}
