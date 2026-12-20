import { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { BookOpenText, Check, LoaderCircle, PlusCircle, Sparkles, TriangleAlert, X } from "lucide-react";

import { ankiApi } from "../anki/api";
import { ankiButtonLabel } from "../anki/anki";
import type { AnkiAddState } from "../anki/anki";
import { contextExcerpt, localizedError } from "../shared/app-utils";
import type { Lookup } from "../shared/protocol/lookup";
import { ankiDictionaryContent, definitionGlosses, groupDictionaryEntries } from "./dictionary";
import { LOOKUP_POPOVER_HEIGHT } from "../shared/lib/popover-placement";
import { SelectionPopoverSurface } from "../selection/SelectionPopoverSurface";
import { InlineAlert } from "../shared/ui/InlineAlert";

export function DictionaryPopover({
  lookup,
  loading = false,
  error = null,
  onRetry,
  ankiEnabled,
  captured = false,
  compact = false,
  closing = false,
  onAskAi,
  onAddLearning,
  onOpenLearning,
  onClose,
}: {
  lookup: Lookup;
  loading?: boolean;
  error?: string | null;
  onRetry?: () => void;
  ankiEnabled: boolean;
  captured?: boolean;
  compact?: boolean;
  closing?: boolean;
  onAskAi: () => void;
  onAddLearning?: (lookup: Lookup) => Promise<unknown>;
  onOpenLearning?: () => void;
  onClose: () => void;
}) {
  const { t } = useTranslation();
  const [ankiState, setAnkiState] = useState<AnkiAddState>("idle");
  const [ankiFeedback, setAnkiFeedback] = useState("");
  const [learningState, setLearningState] = useState<"idle" | "adding" | "success" | "error">("idle");
  const [learningFeedback, setLearningFeedback] = useState("");
  const [expanded, setExpanded] = useState(false);
  const groupedEntries = useMemo(
    () => groupDictionaryEntries(lookup.entries),
    [lookup.entries],
  );
  const entry = groupedEntries[0];
  const visibleEntries = expanded ? groupedEntries : groupedEntries.slice(0, 6);
  const remainingCount = Math.max(0, groupedEntries.length - visibleEntries.length);
  const savedToLearning = captured || learningState === "success";

  useEffect(() => {
    setAnkiState("idle");
    setAnkiFeedback("");
    setLearningState("idle");
    setLearningFeedback("");
    setExpanded(false);
  }, [lookup.term, lookup.context]);

  const add = async () => {
    if (!entry || ankiState === "adding") return;
    const cardContent = ankiDictionaryContent(visibleEntries, t("dictionary.builtIn"));
    setAnkiState("adding");
    setAnkiFeedback("");
    try {
      const result = await ankiApi.createCard({
        term: lookup.term,
        reading: entry.reading,
        definition: cardContent.definition,
        context: lookup.context,
        dictionary: cardContent.dictionary,
        language: entry.language,
        labels: {
          definition: t("anki.card.definition"),
          context: t("anki.card.context"),
        },
      });
      setAnkiState("success");
      setAnkiFeedback(t("dictionary.anki.created", {
        noteId: result.note_id,
        count: visibleEntries.length,
      }));
    } catch (reason) {
      setAnkiState("error");
      setAnkiFeedback(localizedError(reason, t, "errors.anki.createCard"));
    }
  };

  const addLearning = async () => {
    if (savedToLearning) {
      onOpenLearning?.();
      return;
    }
    if (loading || !onAddLearning || learningState === "adding") return;
    setLearningState("adding");
    setLearningFeedback("");
    try {
      const result = await onAddLearning(lookup);
      if (!result) {
        setLearningState("error");
        setLearningFeedback(t("dictionary.learning.failed"));
        return;
      }
      setLearningState("success");
    } catch (reason) {
      setLearningState("error");
      setLearningFeedback(localizedError(reason, t, "dictionary.learning.failed"));
    }
  };

  return (
    <SelectionPopoverSurface
      target={lookup}
      compact={compact}
      closing={closing}
      className="dictionary-popover"
      width={340}
      height={LOOKUP_POPOVER_HEIGHT}
      label={t("dictionary.dialogLabel", { term: lookup.term })}
      onClose={onClose}
    >
      <div className="dictionary-header">
        <div className="dictionary-title-block">
          <div className="dictionary-title-copy">
            <div className="dictionary-term-row"><h2>{lookup.term}</h2>{entry && <span className="language-chip">{entry.language.toUpperCase()}</span>}</div>
            {entry?.reading && <span className="reading">{entry.reading}</span>}
          </div>
        </div>
        <button type="button" aria-label={t("dictionary.close")} onClick={onClose}><X size={19} /></button>
      </div>
      <div className="dictionary-scroll">
        {loading ? (
          <div className="dictionary-loading" role="status">
            <LoaderCircle className="spinning" size={18} />
            <span>{t("selection.dictionaryLoading")}</span>
          </div>
        ) : error ? (
          <InlineAlert
            tone="error"
            compact
            className="dictionary-lookup-error"
            actionLabel={onRetry ? t("dictionary.retry") : undefined}
            onAction={onRetry}
          >
            {error}
          </InlineAlert>
        ) : visibleEntries.length ? (
          <div className="dictionary-definitions">
            {visibleEntries.map((item, index) => (
              <article className="dictionary-definition-item" key={`${item.dictionary ?? "local"}-${item.term}-${item.reading ?? ""}-${index}`}>
                <div className="dictionary-entry-meta">
                  <span className="dictionary-source-name">{item.dictionary || t("dictionary.builtIn")}</span>
                  {visibleEntries.length > 1 && <span className="dictionary-entry-index">{String(index + 1).padStart(2, "0")}</span>}
                </div>
                <ol className="definition-glosses">
                  {definitionGlosses(item.definition).map((gloss, glossIndex) => <li key={`${gloss}-${glossIndex}`}>{gloss}</li>)}
                </ol>
              </article>
            ))}
            {remainingCount > 0 && (
              <button
                className="dictionary-show-more"
                type="button"
                onClick={() => setExpanded(true)}
              >
                {t("dictionary.showMore", { count: remainingCount })}
              </button>
            )}
          </div>
        ) : <p className="definition muted">{t("dictionary.noDefinitions")}</p>}
        <div className="lookup-context"><span>{t("dictionary.context")}</span><q>{contextExcerpt(lookup.context, lookup.term)}</q></div>
      </div>
      <div className="dictionary-action-area">
        <div className="dictionary-action-row">
          <button
            className="dictionary-ai-button"
            type="button"
            data-tooltip={t("selection.askAi")}
            aria-label={t("selection.askAi")}
            onClick={onAskAi}
          >
            <Sparkles size={14} aria-hidden="true" />
            {t("dictionary.actions.askAi")}
          </button>
          {onAddLearning && (
              <button
                className={`dictionary-learning-button learning-state-${savedToLearning ? "success" : learningState}`}
                type="button"
                disabled={loading || learningState === "adding" || (savedToLearning && !onOpenLearning)}
                data-tooltip={t(savedToLearning ? (onOpenLearning ? "live.contextMenu.openLearning" : "dictionary.learning.savedAction") : "dictionary.learning.add")}
                aria-label={t(savedToLearning ? (onOpenLearning ? "live.contextMenu.openLearning" : "dictionary.learning.savedAction") : "dictionary.learning.add")}
                onClick={() => void addLearning()}
              >
                {savedToLearning
                  ? <Check size={14} aria-hidden="true" />
                  : learningState === "error"
                    ? <TriangleAlert size={14} aria-hidden="true" />
                    : <BookOpenText size={14} aria-hidden="true" />}
                {t(savedToLearning
                  ? onOpenLearning ? "dictionary.actions.openLearning" : "dictionary.learning.savedAction"
                  : learningState === "adding"
                    ? "dictionary.learning.saving"
                    : learningState === "error"
                      ? "dictionary.learning.retry"
                      : "dictionary.actions.learn")}
              </button>
          )}
          {ankiEnabled && (
            <button
              className={`anki-button anki-state-${ankiState}`}
              type="button"
              disabled={!entry || ankiState === "adding" || ankiState === "success"}
              data-tooltip={ankiButtonLabel(ankiState, (key) => t(key))}
              aria-label={ankiButtonLabel(ankiState, (key) => t(key))}
              onClick={() => void add()}
            >
              {ankiState === "success"
                ? <Check size={14} aria-hidden="true" />
                : ankiState === "error"
                  ? <TriangleAlert size={14} aria-hidden="true" />
                  : <PlusCircle size={14} aria-hidden="true" />}
              {t(ankiState === "adding"
                ? "dictionary.anki.adding"
                : ankiState === "success"
                  ? "dictionary.actions.ankiAdded"
                  : ankiState === "error"
                    ? "dictionary.learning.retry"
                    : "dictionary.actions.anki")}
            </button>
          )}
        </div>
        {learningFeedback && (
          learningState === "error" ? (
            <InlineAlert tone="error" compact className="dictionary-anki-feedback error">
              {learningFeedback}
            </InlineAlert>
          ) : (
            <p className={`dictionary-anki-feedback ${learningState}`} role="status">{learningFeedback}</p>
          )
        )}
        {ankiFeedback && (
          ankiState === "error" ? (
            <InlineAlert tone="error" compact className="dictionary-anki-feedback error">
              {ankiFeedback}
            </InlineAlert>
          ) : (
            <p className={`dictionary-anki-feedback ${ankiState}`} role="status">
              {ankiFeedback}
            </p>
          )
        )}
      </div>
    </SelectionPopoverSurface>
  );
}
