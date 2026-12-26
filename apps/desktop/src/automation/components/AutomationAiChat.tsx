import {
  ArrowUp,
  Bot,
  Check,
  RotateCcw,
  Undo2,
  Workflow,
  X,
} from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { useScrollEdges } from "../../shared/hooks/use-scroll-edges";
import { isImeComposingEvent } from "../../shared/lib/ime";
import { InlineAlert } from "../../shared/ui/InlineAlert";
import { VisionAnswerMarkdown } from "../../vision/VisionAnswerMarkdown";
import { automationApi } from "../api";
import { countDefinitionBlocks, normalizeFlows, syncDefinitionWithFlows } from "../block-tree";
import type { AutomationAiChatMessage, AutomationInput } from "../types";

// macOS WKWebView and some third-party CJK IMEs fire `compositionend` right before
// the confirming Enter/Escape `keydown` in the same keystroke dispatch.
const IME_COMPOSITION_END_GRACE_MS = 60;

interface ChatTurn {
  id: string;
  role: "user" | "assistant";
  content: string;
  summary?: string | null;
  draft?: AutomationInput | null;
  applied?: boolean;
  previousDraft?: AutomationInput | null;
}

export function AutomationAiChat({
  open = true,
  hidden = false,
  inert = false,
  closing,
  currentDraft,
  onApplyDraft,
  onClose,
}: {
  open?: boolean;
  hidden?: boolean;
  inert?: boolean;
  closing: boolean;
  currentDraft: AutomationInput;
  onApplyDraft: (nextDraft: AutomationInput) => void;
  onClose: () => void;
}) {
  const { t, i18n } = useTranslation();
  const [turns, setTurns] = useState<ChatTurn[]>([]);
  const turnsRef = useRef<ChatTurn[]>(turns);
  turnsRef.current = turns;
  const [inputText, setInputText] = useState("");
  const [sending, setSending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [activeModel, setActiveModel] = useState<string | null>(null);
  const scrollRef = useRef<HTMLDivElement | null>(null);
  const fadesRef = useRef<HTMLDivElement | null>(null);
  const inputRef = useRef<HTMLTextAreaElement | null>(null);
  const composingRef = useRef(false);
  const lastCompositionEndAtRef = useRef(0);
  const scrollEdges = useScrollEdges(
    scrollRef,
    `${open ? 1 : 0}:${turns.length}:${sending ? 1 : 0}`,
    { targetRef: fadesRef },
  );

  useEffect(() => {
    if (!open || hidden) return;
    const el = scrollRef.current;
    if (!el) return;
    el.scrollTop = el.scrollHeight;
    scrollEdges.update();
  }, [open, hidden, turns.length, sending, scrollEdges]);

  const sendMessage = useCallback(
    async (rawText?: string) => {
      const text = (rawText ?? inputText).trim();
      if (!text || sending) return;
      setInputText("");
      setError(null);

      const userTurn: ChatTurn = {
        id: `u_${Date.now()}_${Math.random().toString(36).slice(2, 6)}`,
        role: "user",
        content: text,
      };
      const nextTurns = [...turns, userTurn];
      setTurns(nextTurns);
      setSending(true);

      try {
        const apiMessages: AutomationAiChatMessage[] = nextTurns.map((turn) => ({
          role: turn.role,
          content: turn.content,
        }));
        const res = await automationApi.aiChat({
          messages: apiMessages,
          current_draft: currentDraft,
          locale: i18n.resolvedLanguage ?? i18n.language,
        });
        setActiveModel(res.model);
        const normalizedDraft = res.draft
          ? {
              ...res.draft,
              definition: syncDefinitionWithFlows(
                res.draft.definition,
                normalizeFlows(res.draft.definition),
              ),
            }
          : null;
        setTurns((prev) => [
          ...prev,
          {
            id: `a_${Date.now()}_${Math.random().toString(36).slice(2, 6)}`,
            role: "assistant",
            content: res.reply,
            summary: res.summary ?? null,
            draft: normalizedDraft,
            applied: false,
            previousDraft: null,
          },
        ]);
      } catch (reason) {
        const msg = reason instanceof Error ? reason.message : String(reason);
        setError(msg);
      } finally {
        setSending(false);
        window.requestAnimationFrame(() => inputRef.current?.focus());
      }
    },
    [currentDraft, i18n.language, i18n.resolvedLanguage, inputText, sending, turns],
  );

  const handleApply = useCallback(
    (turnId: string, proposed: AutomationInput) => {
      const target = turnsRef.current.find((turn) => turn.id === turnId);
      if (!target || target.applied) return;
      const snapshot = structuredClone(currentDraft);
      const nextTurns = turnsRef.current.map((turn) =>
        turn.id === turnId && !turn.applied
          ? { ...turn, applied: true, previousDraft: snapshot }
          : turn,
      );
      turnsRef.current = nextTurns;
      onApplyDraft(structuredClone(proposed));
      setTurns(nextTurns);
    },
    [currentDraft, onApplyDraft],
  );

  const handleUndoApply = useCallback(
    (turnId: string, previous: AutomationInput) => {
      const target = turnsRef.current.find((turn) => turn.id === turnId);
      if (!target || !target.applied || !target.previousDraft) return;
      const nextTurns = turnsRef.current.map((turn) =>
        turn.id === turnId
          ? { ...turn, applied: false, previousDraft: null }
          : turn,
      );
      turnsRef.current = nextTurns;
      onApplyDraft(structuredClone(previous));
      setTurns(nextTurns);
    },
    [onApplyDraft],
  );

  return (
    <aside
      className={`automation-ai-drawer ${closing ? "closing" : ""}`}
      data-automation-chrome="true"
      aria-label={t("automation.ai.title")}
      hidden={hidden}
      inert={inert || undefined}
      aria-hidden={hidden || inert ? "true" : undefined}
    >
      <div className="automation-history-header">
        <div className="automation-history-title">
          <Bot size={16} aria-hidden="true" />
          <span className="automation-drawer-title-text">{t("automation.ai.title")}</span>
          {activeModel && (
            <span className="automation-ai-model-pill" data-tooltip={activeModel}>
              {activeModel}
            </span>
          )}
        </div>
        <div className="automation-history-header-tools">
          {turns.length > 0 && (
            <button
              type="button"
              className="automation-library-icon-btn automation-history-tool-btn"
              data-tooltip={t("automation.ai.reset")}
              aria-label={t("automation.ai.reset")}
              disabled={sending}
              onClick={() => {
                setTurns([]);
                setError(null);
              }}
            >
              <RotateCcw size={15} aria-hidden="true" />
            </button>
          )}
          <button
            type="button"
            className="automation-library-icon-btn automation-history-tool-btn"
            data-tooltip={t("common.close")}
            aria-label={t("common.close")}
            onClick={onClose}
          >
            <X size={17} aria-hidden="true" />
          </button>
        </div>
      </div>

      <div className="automation-library-scroll-viewport automation-ai-feed-viewport">
        <div
          ref={scrollRef}
          className="automation-library-scroll automation-ai-feed"
          onScroll={scrollEdges.update}
        >
          {turns.length === 0 ? (
            <div className="automation-ai-welcome">
              <span className="automation-ai-welcome-icon" aria-hidden="true">
                <Bot size={20} />
              </span>
              <p>{t("automation.ai.welcome")}</p>
            </div>
          ) : (
            <div className="automation-ai-messages">
              {turns.map((turn) => {
                const draftFlows = turn.draft ? normalizeFlows(turn.draft.definition) : [];
                const draftBlocks = turn.draft ? countDefinitionBlocks(turn.draft.definition) : 0;
                return (
                  <div
                    key={turn.id}
                    className={`automation-ai-msg is-${turn.role}`}
                  >
                    <div className="automation-ai-bubble">
                      {turn.role === "assistant" ? (
                        <div className="automation-ai-markdown">
                          <VisionAnswerMarkdown>{turn.content}</VisionAnswerMarkdown>
                        </div>
                      ) : (
                        <p className="automation-ai-text">{turn.content}</p>
                      )}
                      {turn.draft && (
                        <div className="automation-ai-proposal">
                          <div className="automation-ai-proposal-head">
                            <span className="automation-ai-proposal-icon" aria-hidden="true">
                              <Workflow size={13} />
                            </span>
                            <div className="automation-ai-proposal-info">
                              <strong>{turn.draft.name}</strong>
                              <span>
                                {t("automation.gallery.flowCount", { count: draftFlows.length })}
                                {" · "}
                                {t("automation.gallery.blockCount", { count: draftBlocks })}
                              </span>
                            </div>
                          </div>
                          {turn.summary && (
                            <div className="automation-ai-proposal-summary">
                              <VisionAnswerMarkdown>{turn.summary}</VisionAnswerMarkdown>
                            </div>
                          )}
                          <div className="automation-ai-proposal-actions">
                            <button
                              type="button"
                              className={`automation-sim-btn ${turn.applied ? "is-active" : "is-primary"}`}
                              disabled={Boolean(turn.applied)}
                              onClick={() => handleApply(turn.id, turn.draft!)}
                            >
                              {turn.applied && <Check size={12} aria-hidden="true" />}
                              <span>
                                {t(turn.applied ? "automation.ai.applied" : "automation.ai.applyDraft")}
                              </span>
                            </button>
                            {turn.applied && turn.previousDraft && (
                              <button
                                type="button"
                                className="automation-sim-btn"
                                onClick={() => handleUndoApply(turn.id, turn.previousDraft!)}
                              >
                                <Undo2 size={12} aria-hidden="true" />
                                <span>{t("automation.ai.undoApply")}</span>
                              </button>
                            )}
                          </div>
                        </div>
                      )}
                    </div>
                  </div>
                );
              })}

              {sending && (
                <div className="automation-ai-msg is-assistant">
                  <div className="automation-ai-bubble automation-ai-thinking">
                    <span className="automation-ai-dots" aria-hidden="true">
                      <i />
                      <i />
                      <i />
                    </span>
                    <span>{t("automation.ai.thinking")}</span>
                  </div>
                </div>
              )}
            </div>
          )}
        </div>
        <div ref={fadesRef} className="automation-library-scroll-fades" aria-hidden="true">
          <div className="automation-library-scroll-fade automation-library-scroll-fade-top" data-visible={scrollEdges.top} />
          <div className="automation-library-scroll-fade automation-library-scroll-fade-bottom" data-visible={scrollEdges.bottom} />
        </div>
      </div>

      {error && (
        <InlineAlert
          tone="error"
          compact
          className="automation-ai-error"
          onClose={() => setError(null)}
        >
          {error}
        </InlineAlert>
      )}

      <div className="automation-ai-composer">
        <textarea
          ref={inputRef}
          className="automation-ai-textarea"
          rows={2}
          value={inputText}
          disabled={sending}
          placeholder={t("automation.ai.placeholder")}
          onChange={(e) => setInputText(e.target.value)}
          onCompositionStart={() => {
            composingRef.current = true;
          }}
          onCompositionUpdate={() => {
            composingRef.current = true;
          }}
          onCompositionEnd={() => {
            composingRef.current = false;
            lastCompositionEndAtRef.current = performance.now();
          }}
          onBlur={() => {
            composingRef.current = false;
          }}
          onKeyDown={(e) => {
            const recentlyEndedComposition =
              performance.now() - lastCompositionEndAtRef.current < IME_COMPOSITION_END_GRACE_MS;
            const isIme =
              composingRef.current || isImeComposingEvent(e) || recentlyEndedComposition;

            if (e.key === "Escape" && isIme) {
              e.stopPropagation();
              e.nativeEvent.stopPropagation();
              return;
            }

            if (
              e.key === "Enter" &&
              !e.shiftKey &&
              !e.altKey &&
              !e.repeat &&
              !isIme
            ) {
              e.preventDefault();
              e.stopPropagation();
              void sendMessage();
            }
          }}
        />
        <button
          type="button"
          className="automation-ai-send-btn"
          data-tooltip={t("automation.ai.send")}
          aria-label={t("automation.ai.send")}
          disabled={sending || !inputText.trim()}
          onClick={() => void sendMessage()}
        >
          <ArrowUp size={15} aria-hidden="true" />
        </button>
      </div>
    </aside>
  );
}
