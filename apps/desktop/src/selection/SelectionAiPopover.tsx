import { useEffect, useRef, useState } from "react";
import {
  ArrowLeft,
  BookOpenText,
  Check,
  Copy,
  LoaderCircle,
  RotateCcw,
  Send,
  Settings2,
  Sparkles,
  TriangleAlert,
  X,
} from "lucide-react";
import { useTranslation } from "react-i18next";

import type { SelectionTarget } from "../shared/protocol/lookup";
import { isImeComposingEvent } from "../shared/lib/ime";
import type { LearningPreferences } from "../learning/hooks/useLearningWorkspace";
import { VisionAnswerMarkdown } from "../vision/VisionAnswerMarkdown";
import { SelectionPopoverSurface } from "../shared/ui/SelectionPopoverSurface";
import { InlineAlert } from "../shared/ui/InlineAlert";
import { selectionAiConfigured } from "./selection-ai";
import { useSelectionAiQuery, type SelectionAiQueryController } from "./useSelectionAiQuery";

const QUICK_QUESTION_KEYS = ["meaning", "grammar", "expression"] as const;

export function SelectionAiPopover({
  target,
  preferences,
  query: sharedQuery,
  captured = false,
  compact = false,
  closing = false,
  onBack,
  onAddLearning,
  onOpenLearning,
  onConfigure,
  onClose,
}: {
  target: SelectionTarget;
  preferences: LearningPreferences;
  query?: SelectionAiQueryController;
  captured?: boolean;
  compact?: boolean;
  closing?: boolean;
  onBack?: () => void;
  onAddLearning?: () => Promise<unknown>;
  onOpenLearning?: () => void;
  onConfigure: () => void;
  onClose: () => void;
}) {
  const { t } = useTranslation();
  const configured = selectionAiConfigured(preferences);
  const localQuery = useSelectionAiQuery(preferences);
  const query = sharedQuery ?? localQuery;
  const [question, setQuestion] = useState("");
  const [lastQuestion, setLastQuestion] = useState("");
  const [copiedIndex, setCopiedIndex] = useState<number | null>(null);
  const [learningState, setLearningState] = useState<"idle" | "adding" | "success" | "error">("idle");
  const scrollRef = useRef<HTMLDivElement>(null);
  const stickBottomRef = useRef(true);
  const busy = query.status === "loading" || query.status === "streaming";

  useEffect(() => {
    setQuestion("");
    setLastQuestion("");
    setCopiedIndex(null);
    setLearningState("idle");
    stickBottomRef.current = true;
    if (!sharedQuery) localQuery.reset();
  }, [target, localQuery.reset, sharedQuery]);

  useEffect(() => {
    const el = scrollRef.current;
    if (el && stickBottomRef.current) {
      el.scrollTop = el.scrollHeight;
    }
  }, [query.turns.length, query.status, query.streamingAnswer]);

  const saved = captured || learningState === "success";

  const addLearning = async () => {
    if (saved) {
      onOpenLearning?.();
      return;
    }
    if (!onAddLearning || learningState === "adding") return;
    setLearningState("adding");
    try {
      const result = await onAddLearning();
      setLearningState(result ? "success" : "error");
    } catch {
      setLearningState("error");
    }
  };

  const ask = (nextQuestion = question) => {
    const normalized = nextQuestion.trim();
    if (!normalized || busy) return;
    stickBottomRef.current = true;
    setQuestion("");
    setLastQuestion(normalized);
    setCopiedIndex(null);
    void query.ask(target, normalized);
  };

  const copyAnswer = async (index: number, answer: string) => {
    try {
      await navigator.clipboard.writeText(answer);
      setCopiedIndex(index);
    } catch {
      setCopiedIndex(null);
    }
  };

  return (
    <SelectionPopoverSurface
      target={target}
      compact={compact}
      closing={closing}
      className="selection-ai-popover"
      width={440}
      height={460}
      label={t("selection.ai.dialogLabel", { text: target.selectedText })}
      onClose={onClose}
    >
      <header className="selection-panel-header">
        {onBack && <button type="button" aria-label={t("selection.back")} onClick={onBack}><ArrowLeft size={18} /></button>}
        <span className="selection-panel-icon" aria-hidden="true"><Sparkles size={16} /></span>
        <div>
          <h2>{t("selection.ai.title")}</h2>
          <p data-tooltip={target.selectedText}>{target.selectedText}</p>
        </div>
        <button type="button" aria-label={t("selection.close")} onClick={onClose}><X size={18} /></button>
      </header>

      {!configured ? (
        <div className="selection-ai-unconfigured">
          <Settings2 size={22} aria-hidden="true" />
          <strong>{t("selection.ai.configureTitle")}</strong>
          <p>{t("selection.ai.configureDescription")}</p>
          <button type="button" onClick={onConfigure}>{t("selection.ai.openSettings")}</button>
        </div>
      ) : (
        <>
          <div
            className="selection-ai-scroll"
            ref={scrollRef}
            onScroll={() => {
              const el = scrollRef.current;
              if (!el) return;
              stickBottomRef.current = el.scrollHeight - el.scrollTop - el.clientHeight <= 48;
            }}
          >
            <div className="selection-ai-context">
              <div className="selection-ai-context-header">
                <span>{t("selection.ai.selectedText")}</span>
                {onAddLearning && (
                  <button
                    type="button"
                    className={`selection-ai-learning-button${saved ? " saved" : ""}`}
                    aria-busy={learningState === "adding" || undefined}
                    disabled={learningState === "adding" || (saved && !onOpenLearning)}
                    onClick={() => void addLearning()}
                  >
                    {saved ? <Check size={13} /> : learningState === "error" ? <TriangleAlert size={13} /> : <BookOpenText size={13} />}
                    {t(saved
                      ? onOpenLearning ? "live.contextMenu.openLearning" : "dictionary.learning.savedAction"
                      : learningState === "adding"
                        ? "dictionary.learning.saving"
                        : learningState === "error"
                          ? "dictionary.learning.retry"
                          : "dictionary.learning.add")}
                  </button>
                )}
              </div>
              <q>{target.selectedText}</q>
            </div>

            {(query.turns.length > 0 || (query.status === "streaming" && query.streamingAnswer)) && (
              <div className="selection-ai-thread" aria-live="polite">
                {query.turns.map((turn, index) => (
                  <section className="selection-ai-answer" key={`${index}-${turn.question}`}>
                    <div className="selection-ai-answer-heading">
                      <strong>{turn.question}</strong>
                      <span>{turn.response.provider} · {turn.response.model}</span>
                    </div>
                    <div className="selection-ai-markdown" lang={preferences.explanationLanguage}>
                      <VisionAnswerMarkdown>{turn.response.answer}</VisionAnswerMarkdown>
                    </div>
                    <div className="selection-ai-answer-actions">
                      <button type="button" onClick={() => void copyAnswer(index, turn.response.answer)}>
                        {copiedIndex === index ? <Check size={14} /> : <Copy size={14} />}
                        {t(copiedIndex === index ? "selection.ai.copied" : "selection.ai.copy")}
                      </button>
                      {index === query.turns.length - 1 && (
                        <button type="button" aria-busy={busy || undefined} disabled={busy} onClick={() => ask(lastQuestion || turn.question)}>
                          <RotateCcw size={14} />{t("selection.ai.retry")}
                        </button>
                      )}
                    </div>
                  </section>
                ))}
                {query.status === "streaming" && query.streamingAnswer && (
                  <section className="selection-ai-answer">
                    <div className="selection-ai-answer-heading">
                      <strong>{query.streamingQuestion}</strong>
                      <span>{preferences.model}</span>
                    </div>
                    <div className="selection-ai-markdown" lang={preferences.explanationLanguage}>
                      <VisionAnswerMarkdown>{query.streamingAnswer}</VisionAnswerMarkdown>
                    </div>
                    <div className="selection-ai-answer-actions">
                      <button type="button" className="selection-ai-cancel-button" onClick={query.cancel}>
                        {t("common.cancel")}
                      </button>
                    </div>
                  </section>
                )}
              </div>
            )}

            {query.status === "loading" && (
              <div className="selection-ai-loading" role="status">
                <LoaderCircle className="spinning" size={18} />
                <span>{t("selection.ai.thinking")}</span>
                <button type="button" className="selection-ai-cancel-button" onClick={query.cancel}>
                  {t("common.cancel")}
                </button>
              </div>
            )}
            {query.error && (
              <InlineAlert tone="error" compact className="selection-ai-error">
                {query.error}
              </InlineAlert>
            )}
          </div>

          <form className="selection-ai-form" onSubmit={(event) => { event.preventDefault(); ask(); }}>
            <div className="selection-ai-quick-actions" aria-label={t("selection.ai.quickQuestions")}>
              {QUICK_QUESTION_KEYS.map((key) => {
                const text = t(`selection.ai.quick.${key}`);
                return <button key={key} type="button" aria-busy={busy || undefined} disabled={busy} onClick={() => ask(text)}>{text}</button>;
              })}
            </div>
            <div className="selection-ai-input-row">
              <textarea
                value={question}
                maxLength={1000}
                rows={2}
                placeholder={t("selection.ai.placeholder")}
                aria-label={t("selection.ai.questionLabel")}
                onChange={(event) => setQuestion(event.target.value)}
                onKeyDown={(event) => {
                  if (event.key === "Enter" && !event.shiftKey && !isImeComposingEvent(event)) {
                    event.preventDefault();
                    ask();
                  }
                }}
              />
              <button type="submit" aria-busy={busy || undefined} disabled={!question.trim() || busy} aria-label={t("selection.ai.send")}>
                {busy ? <LoaderCircle className="spinning" size={17} /> : <Send size={17} />}
              </button>
            </div>
          </form>
        </>
      )}
    </SelectionPopoverSurface>
  );
}
