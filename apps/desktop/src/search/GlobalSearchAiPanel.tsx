import { useEffect, useRef, useState, type RefObject } from "react";
import type { TFunction } from "i18next";
import { useTranslation } from "react-i18next";
import {
  ArrowRight,
  Bot,
  Check,
  Copy,
  Eraser,
  GraduationCap,
  Languages,
  Layers,
  LoaderCircle,
  MessageSquare,
  MessageSquarePlus,
  Mic,
  Play,
  Power,
  RotateCcw,
  Send,
  SlidersHorizontal,
  Sparkles,
  Subtitles,
  Workflow,
  X,
} from "lucide-react";

import { useBusyMinWidth } from "../shared/hooks/use-busy-min-width";
import { useSmoothStreamText } from "../shared/hooks/use-smooth-stream-text";
import { InlineAlert } from "../shared/ui/InlineAlert";
import { VisionAnswerMarkdown } from "../vision/VisionAnswerMarkdown";
import type {
  AnkiCardPreview,
  AutomationActionPreview,
  ChatboxActionPreview,
  CommandActionKind,
  CommandReference,
  CommandToolTrace,
  LearningItemPreview,
  LiveToolActivity,
  PresetPreview,
  SearchAiTurn,
  SettingsPreview,
} from "./command-ai-api";
import { formatSettingsDiffChanges } from "./settings-diff-format";
import type { SearchAiState } from "./useGlobalSearchAi";

const MAX_VISIBLE_DIFF_ROWS = 8;

const STARTER_KEYS = ["summarizeChat", "roomContext", "runtimeStatus"] as const;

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
    case "send_chatbox":
      return Send;
    case "clear_unitext":
      return Eraser;
    case "create_learning_item":
      return GraduationCap;
    case "add_anki_card":
      return Layers;
    case "run_automation":
      return Play;
    case "set_automation_enabled":
      return Power;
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

function isChatboxPreview(preview: unknown): preview is ChatboxActionPreview {
  return Boolean(
    preview
    && typeof preview === "object"
    && typeof (preview as ChatboxActionPreview).rendered_text === "string",
  );
}

function isLearningItemPreview(preview: unknown): preview is LearningItemPreview {
  return Boolean(
    preview
    && typeof preview === "object"
    && typeof (preview as LearningItemPreview).text === "string"
    && typeof (preview as LearningItemPreview).kind === "string",
  );
}

function isAnkiCardPreview(preview: unknown): preview is AnkiCardPreview {
  return Boolean(
    preview
    && typeof preview === "object"
    && typeof (preview as AnkiCardPreview).front === "string"
    && typeof (preview as AnkiCardPreview).back === "string",
  );
}

function isAutomationPreview(preview: unknown): preview is AutomationActionPreview {
  return Boolean(
    preview
    && typeof preview === "object"
    && typeof (preview as AutomationActionPreview).name === "string"
    && typeof (preview as AutomationActionPreview).id === "string",
  );
}

function formatToolTraceLabel(
  trace: CommandToolTrace,
  t: TFunction,
): string {
  const base = t(`globalSearch.ai.tools.${trace.tool}`, { defaultValue: trace.tool });
  if (typeof trace.count === "number") {
    return `${base} (${trace.count})`;
  }
  return base;
}

function formatLiveToolLabel(
  tool: LiveToolActivity,
  t: TFunction,
): string {
  const base = t(`globalSearch.ai.tools.${tool.tool}`, { defaultValue: tool.tool });
  if (tool.status === "done" && typeof tool.count === "number") {
    return `${base} (${tool.count})`;
  }
  return base;
}

function resolvePlanningHeading(state: SearchAiState, t: TFunction): string {
  const runningTool = [...state.liveTools].reverse().find((item) => item.status === "running");
  if (runningTool) {
    const toolLabel = t(`globalSearch.ai.tools.${runningTool.tool}`, {
      defaultValue: runningTool.tool,
    });
    return t("globalSearch.ai.callingTool", { tool: toolLabel });
  }
  if (state.streamStage === "validating") {
    return t("globalSearch.ai.validatingAction");
  }
  if (state.streamingReply.length > 0) {
    return t("globalSearch.ai.streamingReply");
  }
  return t("globalSearch.ai.planning");
}

export interface GlobalSearchAiPanelProps {
  state: SearchAiState;
  scrollContainerRef?: RefObject<HTMLDivElement | null>;
  onConfirmAction: (turnId: string) => void;
  onDismissAction: (turnId: string) => void;
  onCancelPlanning: () => void;
  onDismissError: () => void;
  onRetry: (query: string) => void;
  onSubmitPrompt: (prompt: string) => void;
  onOpenModelAssignments: () => void;
  onActivateReference?: (reference: CommandReference) => void;
}

export function GlobalSearchAiPanel({
  state,
  scrollContainerRef,
  onConfirmAction,
  onDismissAction,
  onCancelPlanning,
  onDismissError,
  onRetry,
  onSubmitPrompt,
  onOpenModelAssignments,
  onActivateReference,
}: GlobalSearchAiPanelProps) {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? i18n.language ?? "en-US";
  const [copiedTurnId, setCopiedTurnId] = useState<string | null>(null);
  const copiedTimerRef = useRef<number | null>(null);
  const smoothStreamingReply = useSmoothStreamText(
    state.streamingReply,
    state.planning && state.streamingReply.length > 0,
  );

  useEffect(() => () => {
    if (copiedTimerRef.current !== null) {
      window.clearTimeout(copiedTimerRef.current);
      copiedTimerRef.current = null;
    }
  }, []);

  const stickToBottomRef = useRef(true);

  useEffect(() => {
    const el = scrollContainerRef?.current;
    if (!el || !state.active) return;
    const onScroll = () => {
      stickToBottomRef.current = el.scrollHeight - el.scrollTop - el.clientHeight < 96;
    };
    stickToBottomRef.current = true;
    el.addEventListener("scroll", onScroll, { passive: true });
    return () => el.removeEventListener("scroll", onScroll);
  }, [scrollContainerRef, state.active]);

  useEffect(() => {
    const el = scrollContainerRef?.current;
    if (!el || !state.active) return;
    stickToBottomRef.current = true;
    window.requestAnimationFrame(() => {
      el.scrollTop = el.scrollHeight;
    });
  }, [scrollContainerRef, state.active, state.error, state.planning, state.turns.length]);

  useEffect(() => {
    const el = scrollContainerRef?.current;
    if (!el || !state.active || !state.planning || !stickToBottomRef.current) return;
    window.requestAnimationFrame(() => {
      el.scrollTop = el.scrollHeight;
    });
  }, [scrollContainerRef, smoothStreamingReply, state.active, state.liveTools.length, state.planning, state.streamingReply]);

  const handleCopyReply = async (turnId: string, text: string) => {
    const writeText = navigator.clipboard?.writeText?.bind(navigator.clipboard);
    if (!writeText) return;
    try {
      await writeText(text);
      setCopiedTurnId(turnId);
      if (copiedTimerRef.current !== null) {
        window.clearTimeout(copiedTimerRef.current);
      }
      copiedTimerRef.current = window.setTimeout(() => {
        copiedTimerRef.current = null;
        setCopiedTurnId((current) => (current === turnId ? null : current));
      }, 1500);
    } catch {
      setCopiedTurnId(null);
    }
  };

  if (!state.active) return null;

  const isEmpty = state.turns.length === 0 && !state.planning && !state.error;

  return (
    <div className="global-search-ai-thread" aria-live="polite">
      {isEmpty && (
        <div className="global-search-ai-welcome">
          <div className="global-search-ai-welcome-head">
            <Sparkles size={15} className="global-search-ai-icon" aria-hidden="true" />
            <strong>{t("globalSearch.ai.welcomeTitle")}</strong>
          </div>
          <p className="global-search-ai-welcome-desc">{t("globalSearch.ai.welcomeDescription")}</p>
          <div className="global-search-ai-starters">
            {STARTER_KEYS.map((key) => {
              const prompt = t(`globalSearch.ai.starters.${key}`);
              return (
                <button
                  key={key}
                  type="button"
                  className="global-search-ai-starter-chip"
                  onClick={() => onSubmitPrompt(prompt)}
                >
                  <span>{prompt}</span>
                </button>
              );
            })}
          </div>
        </div>
      )}

      {state.turns.map((turn) => (
        turn.role === "user" ? (
          <div key={turn.id} className="global-search-ai-user-row">
            <div className="global-search-ai-user-bubble">{turn.content}</div>
          </div>
        ) : (
          <AssistantTurnCard
            key={turn.id}
            turn={turn}
            locale={locale}
            t={t}
            copied={copiedTurnId === turn.id}
            onCopy={() => void handleCopyReply(turn.id, turn.content)}
            onConfirm={() => onConfirmAction(turn.id)}
            onDismiss={() => onDismissAction(turn.id)}
            onActivateReference={onActivateReference}
          />
        )
      ))}

      {state.planning && (
        <>
          {state.pendingQuery && (
            <div className="global-search-ai-user-row">
              <div className="global-search-ai-user-bubble">{state.pendingQuery}</div>
            </div>
          )}
          <section className={`global-search-ai-card is-loading${state.streamingReply ? " is-streaming" : ""}`}>
            <div className="global-search-ai-head">
              <span className="global-search-ai-title">
                <LoaderCircle size={14} className="spinning" aria-hidden="true" />
                <strong>{resolvePlanningHeading(state, t)}</strong>
              </span>
              <button
                type="button"
                className="global-search-ai-dismiss"
                aria-label={t("common.cancel")}
                title={t("common.cancel")}
                onClick={onCancelPlanning}
              >
                <X size={13} aria-hidden="true" />
              </button>
            </div>
            {state.liveTools.length > 0 && (
              <div className="global-search-ai-traces" aria-label={t("globalSearch.ai.sourcesConsulted")}>
                {state.liveTools.map((tool) => (
                  <span
                    key={tool.callId}
                    className={`global-search-ai-trace-pill is-${tool.status === "error" ? "failed" : tool.status}`}
                  >
                    {tool.status === "running" && (
                      <LoaderCircle size={10} className="spinning" aria-hidden="true" />
                    )}
                    {tool.status === "done" && <Check size={10} aria-hidden="true" />}
                    {tool.status === "error" && <X size={10} aria-hidden="true" />}
                    <span>{formatLiveToolLabel(tool, t)}</span>
                  </span>
                ))}
              </div>
            )}
            {state.streamingReply && (
              <div className="global-search-ai-reply-body is-streaming">
                <VisionAnswerMarkdown streaming>{smoothStreamingReply}</VisionAnswerMarkdown>
                <span className="global-search-ai-stream-caret" aria-hidden="true" />
              </div>
            )}
          </section>
        </>
      )}

      {state.error && (
        <div className="global-search-ai-error-wrap">
          <InlineAlert
            tone="error"
            compact
            actionLabel={
              state.error.code === "command_ai.not_configured"
                ? t("globalSearch.ai.openModelSettings")
                : state.error.retryQuery
                  ? t("globalSearch.retry")
                  : undefined
            }
            onAction={
              state.error.code === "command_ai.not_configured"
                ? onOpenModelAssignments
                : state.error.retryQuery
                  ? () => onRetry(state.error!.retryQuery!)
                  : undefined
            }
            onClose={onDismissError}
          >
            {state.error.message}
          </InlineAlert>
        </div>
      )}

      {!state.planning && state.turns.length > 0 && (
        <p className="global-search-ai-followup-hint">
          {t("globalSearch.ai.followUpHint")}
        </p>
      )}
    </div>
  );
}

function AssistantTurnCard({
  turn,
  locale,
  t,
  copied,
  onCopy,
  onConfirm,
  onDismiss,
  onActivateReference,
}: {
  turn: SearchAiTurn;
  locale: string;
  t: TFunction;
  copied: boolean;
  onCopy: () => void;
  onConfirm: () => void;
  onDismiss: () => void;
  onActivateReference?: (reference: CommandReference) => void;
}) {
  const action = turn.action ?? null;
  const ActionIcon = action ? actionIcon(action.kind) : Bot;
  const toolTraces = turn.toolTraces ?? [];
  const references = turn.references ?? [];
  const actionStatus = turn.actionStatus ?? "pending";
  const executing = actionStatus === "executing";
  const confirmButtonLock = useBusyMinWidth(executing);
  const executed = actionStatus === "executed";
  const dismissed = actionStatus === "dismissed";
  const canConfirm = Boolean(action?.requires_confirmation && (actionStatus === "pending" || actionStatus === "error"));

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
  const chatboxPreview = action?.kind === "send_chatbox" && isChatboxPreview(action.preview)
    ? action.preview
    : null;
  const learningPreview = action?.kind === "create_learning_item" && isLearningItemPreview(action.preview)
    ? action.preview
    : null;
  const ankiPreview = action?.kind === "add_anki_card" && isAnkiCardPreview(action.preview)
    ? action.preview
    : null;
  const automationPreview = (
    action?.kind === "run_automation" || action?.kind === "set_automation_enabled"
  ) && isAutomationPreview(action.preview)
    ? action.preview
    : null;

  const cardToneClass = executed
    ? " is-executed"
    : canConfirm
      ? " is-confirm"
      : " is-reply";

  return (
    <section className={`global-search-ai-card${cardToneClass}`}>
      <div className="global-search-ai-head">
        <span className="global-search-ai-title">
          {executed ? (
            <span className="global-search-ai-status-icon is-success" aria-hidden="true">
              <Check size={12} />
            </span>
          ) : (
            <ActionIcon size={14} className="global-search-ai-icon" aria-hidden="true" />
          )}
          <strong>{action ? action.title : t("globalSearch.ai.title")}</strong>
          {canConfirm && (
            <span className="global-search-ai-badge is-confirm">
              {t("globalSearch.ai.confirmRequired")}
            </span>
          )}
          {executed && (
            <span className="global-search-ai-badge is-success">
              {t("globalSearch.ai.executed")}
            </span>
          )}
          {dismissed && (
            <span className="global-search-ai-badge is-muted">
              {t("globalSearch.ai.cancelled")}
            </span>
          )}
        </span>
        {turn.content && (
          <span className="global-search-ai-head-actions">
            <button
              type="button"
              className="global-search-ai-icon-btn"
              aria-label={t(copied ? "globalSearch.copied" : "globalSearch.copy")}
              title={t(copied ? "globalSearch.copied" : "globalSearch.copy")}
              onClick={onCopy}
            >
              {copied ? <Check size={12} aria-hidden="true" /> : <Copy size={12} aria-hidden="true" />}
            </button>
          </span>
        )}
      </div>

      {toolTraces.length > 0 && (
        <div className="global-search-ai-traces" aria-label={t("globalSearch.ai.sourcesConsulted")}>
          {toolTraces.map((trace, idx) => (
            <span
              key={`${trace.tool}-${idx}`}
              className={`global-search-ai-trace-pill${trace.ok ? "" : " is-failed"}`}
            >
              {formatToolTraceLabel(trace, t)}
            </span>
          ))}
        </div>
      )}

      {turn.content && (
        <div className="global-search-ai-reply-body">
          <VisionAnswerMarkdown>{turn.content}</VisionAnswerMarkdown>
        </div>
      )}
      {action?.summary && action.summary !== turn.content && visibleChanges.length === 0 && (
        <p className="global-search-ai-summary">{action.summary}</p>
      )}

      {!dismissed && visibleChanges.length > 0 && (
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

      {!dismissed && chatboxPreview && (
        <div className="global-search-ai-preview-box">
          <div className="global-search-ai-preview-meta">
            <span className="global-search-ai-diff-section">
              {t(`globalSearch.ai.chatboxTargets.${chatboxPreview.output_target}`)}
            </span>
            <span className="global-search-ai-preview-count">
              {chatboxPreview.limit
                ? `${chatboxPreview.char_count} / ${chatboxPreview.limit}`
                : `${chatboxPreview.char_count}`}
            </span>
          </div>
          <p className="global-search-ai-preview-text">{chatboxPreview.rendered_text}</p>
        </div>
      )}

      {!dismissed && learningPreview && (
        <div className="global-search-ai-preview-box">
          <div className="global-search-ai-preview-meta">
            <span className="global-search-ai-diff-section">
              {t(`learning.kinds.${learningPreview.kind}`, { defaultValue: learningPreview.kind })}
            </span>
            {learningPreview.source_language && (
              <span className="global-search-ai-preview-count">
                {learningPreview.source_language.toUpperCase()}
              </span>
            )}
          </div>
          <p className="global-search-ai-preview-text">{learningPreview.text}</p>
          {learningPreview.translation && (
            <p className="global-search-ai-preview-sub">{learningPreview.translation}</p>
          )}
        </div>
      )}

      {!dismissed && ankiPreview && (
        <div className="global-search-ai-preview-box">
          <div className="global-search-ai-preview-meta">
            <span className="global-search-ai-diff-section">{ankiPreview.deck}</span>
            <span className="global-search-ai-preview-count">{ankiPreview.model}</span>
          </div>
          <p className="global-search-ai-preview-text">
            {ankiPreview.front}
            {ankiPreview.reading ? ` (${ankiPreview.reading})` : ""}
          </p>
          <p className="global-search-ai-preview-sub">{ankiPreview.back}</p>
        </div>
      )}

      {!dismissed && automationPreview && (
        <div className="global-search-ai-meta-pill">
          <Workflow size={12} aria-hidden="true" />
          <span>{automationPreview.name}</span>
          {action?.kind === "set_automation_enabled" && typeof automationPreview.enabled === "boolean" && (
            <>
              <ArrowRight size={11} aria-hidden="true" />
              <span>
                {t(automationPreview.enabled
                  ? "globalSearch.ai.automationEnable"
                  : "globalSearch.ai.automationDisable")}
              </span>
            </>
          )}
        </div>
      )}

      {!dismissed && presetName && (
        <div className="global-search-ai-meta-pill">
          <Languages size={12} aria-hidden="true" />
          <span>{presetName}</span>
        </div>
      )}

      {!dismissed && captureAction && (
        <div className="global-search-ai-meta-pill">
          <Mic size={12} aria-hidden="true" />
          <span>
            {t(captureAction === "start"
              ? "globalSearch.ai.captureStart"
              : "globalSearch.ai.captureStop")}
          </span>
        </div>
      )}

      {!dismissed && action?.kind === "new_conversation" && (
        <div className="global-search-ai-meta-pill">
          <MessageSquarePlus size={12} aria-hidden="true" />
          <span>{t("conversations.create")}</span>
        </div>
      )}

      {!dismissed && action?.kind === "clear_unitext" && (
        <div className="global-search-ai-meta-pill">
          <Eraser size={12} aria-hidden="true" />
          <span>{t("globalSearch.ai.clearUnitext")}</span>
        </div>
      )}

      {turn.actionError && (
        <InlineAlert tone="error" compact>
          {turn.actionError}
        </InlineAlert>
      )}

      {references.length > 0 && onActivateReference && (
        <div className="global-search-ai-refs" aria-label={t("globalSearch.ai.referencesLabel")}>
          {references.map((ref) => {
            const key = ref.kind === "conversation"
              ? `conv:${ref.conversation_id}`
              : ref.kind === "subtitle"
                ? `sub:${ref.conversation_id}:${ref.subtitle_id}`
                : `learn:${ref.item_id}`;
            const RefIcon = ref.kind === "conversation"
              ? MessageSquare
              : ref.kind === "subtitle"
                ? Subtitles
                : GraduationCap;
            const label = ref.kind === "conversation" ? ref.title : ref.label;
            return (
              <button
                key={key}
                type="button"
                className="global-search-ai-ref-chip"
                onClick={() => onActivateReference(ref)}
              >
                <RefIcon size={12} aria-hidden="true" />
                <span>{label}</span>
              </button>
            );
          })}
        </div>
      )}

      {(canConfirm || executing) && (
        <div className="global-search-ai-actions">
          <button
            ref={confirmButtonLock.ref}
            style={confirmButtonLock.minWidthStyle}
            type="button"
            className="global-search-ai-btn is-primary"
            aria-busy={executing || undefined}
            disabled={executing}
            onClick={onConfirm}
          >
            {executing ? (
              <LoaderCircle size={13} className="spinning" aria-hidden="true" />
            ) : actionStatus === "error" ? (
              <RotateCcw size={13} aria-hidden="true" />
            ) : (
              <Check size={13} aria-hidden="true" />
            )}
            <span>
              {t(
                executing
                  ? "globalSearch.ai.executing"
                  : actionStatus === "error"
                    ? "globalSearch.retry"
                    : "globalSearch.ai.confirm",
              )}
            </span>
          </button>
          <button
            type="button"
            className="global-search-ai-btn"
            onClick={onDismiss}
          >
            <span>{t("common.cancel")}</span>
          </button>
        </div>
      )}
    </section>
  );
}
