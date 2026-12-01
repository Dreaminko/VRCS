import { useLayoutEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Check, ChevronDown, CreditCard, PlusCircle, RefreshCw, RotateCcw, Save, Sparkles } from "lucide-react";

import { prefersReducedMotion } from "../../app/app-motion";
import {
  CARD_DEFINITION_MAX_LENGTH,
  CARD_TERM_MAX_LENGTH,
  appendAnalysisToDraft,
  formatAnalysisForCard,
  type AnalysisSectionKey,
} from "../analysis-format";
import { useLearningCardDraftEditor } from "../hooks/useLearningCardDraftEditor";
import type { LearningWorkspaceController } from "../hooks/useLearningWorkspace";
import type {
  LearningCardType,
  LearningCardDraft,
  LearningItem,
} from "../types";
import { DropdownField } from "../../shared/ui/DropdownField";
import { AppendAnalysisControl, analysisFormatLabels } from "./AppendAnalysisControl";

export function LearningCardEditor({
  item,
  workspace,
  ankiEnabled,
  ankiAvailable,
  workingText,
  prepareWorkingText,
}: {
  item: LearningItem;
  workspace: LearningWorkspaceController;
  ankiEnabled: boolean;
  ankiAvailable: boolean;
  workingText: string;
  prepareWorkingText: () => Promise<boolean>;
}) {
  const { t } = useTranslation();
  const editor = useLearningCardDraftEditor(item, workspace);
  const { cardType, draft, dirty: draftDirty } = editor;
  const cardRef = useRef<HTMLElement>(null);
  const [generation, setGeneration] = useState(0);
  const [appendUndo, setAppendUndo] = useState<{ itemId: number; draft: LearningCardDraft; statusKey: string } | null>(null);
  const hasDraft = Boolean(draft);
  const generating = workspace.busyByItem[item.id] === "draft";
  const analyzing = workspace.busyByItem[item.id] === "analysis";
  const saving = workspace.busyByItem[item.id] === "save";
  const exporting = workspace.busyByItem[item.id] === "export";
  const busy = workspace.isItemBusy(item.id);
  const disabled = busy || item.status === "archived";
  const workingTextDirty = workingText !== item.working_text;
  const canUseAi = Boolean(workspace.preferences.profileId && workspace.preferences.model.trim());
  const hasFreshBreakdown = !item.analysis_stale && !workingTextDirty && item.analysis?.task_type === "word_for_word_breakdown";
  const needsSave = draftDirty || workingTextDirty || item.draft_stale;
  const ankiSynced = item.anki_note_id !== null && !item.anki_sync_pending && !needsSave;
  const invalidDraft = !draft?.term.trim() || !draft.definition.trim();
  const canSave = Boolean(draft) && !disabled && needsSave && Boolean(draft?.term.trim()) && Boolean(workingText.trim());
  const exportHint = invalidDraft ? "learning.card.requiredFields"
    : item.draft_stale || workingTextDirty ? "learning.card.stale"
    : draftDirty ? "learning.card.saveBeforeExport"
    : ankiAvailable && !ankiEnabled ? "learning.card.ankiDisabled"
    : "";
  const activeAppendState = appendUndo?.itemId === item.id ? appendUndo : null;

  // Replay only for new drafts and successful regeneration, not edits or saves.
  useLayoutEffect(() => {
    if (!hasDraft || !cardRef.current?.animate || prefersReducedMotion()) return;
    const animation = cardRef.current.animate([
      { opacity: 0, transform: "translateY(12px) scale(0.97)" },
      { opacity: 1, transform: "translateY(0) scale(1)" },
    ], { duration: 420, easing: "cubic-bezier(0.34, 1.56, 0.64, 1)" });
    return () => animation.cancel();
  }, [hasDraft, generation]);

  const generate = async () => {
    if (!await prepareWorkingText()) return;
    setAppendUndo(null);
    const generated = await workspace.generateDraft(item.id, cardType);
    if (generated) {
      editor.acceptItem(generated);
      setGeneration((current) => current + 1);
    }
  };
  const generateBreakdownWithAi = async () => {
    if (!canUseAi || !await prepareWorkingText()) return;
    setAppendUndo(null);
    const analyzed = await workspace.analyze(item.id, "word_for_word_breakdown");
    if (!analyzed) return;
    const generated = await workspace.generateDraft(item.id, "word_for_word_breakdown");
    if (generated) {
      editor.acceptItem(generated);
      setGeneration((current) => current + 1);
    }
  };
  const save = async () => {
    if (!draft || !await prepareWorkingText()) return;
    setAppendUndo(null);
    const saved = await workspace.saveDraft(item.id, draft);
    if (saved) editor.acceptItem(saved);
  };
  const appendAnalysis = (target: "back" | "front", sections: AnalysisSectionKey[]) => {
    if (!draft || !item.analysis) return;
    const formatted = formatAnalysisForCard(
      item.analysis,
      analysisFormatLabels(t, item.analysis.task_type),
      sections,
    );
    const result = appendAnalysisToDraft(draft, target, formatted);
    if (result.duplicate) {
      setAppendUndo({ itemId: item.id, draft, statusKey: "learning.card.appendDuplicate" });
      return;
    }
    if (!result.appended) return;
    workspace.editItem(item.id, { draft: result.draft });
    setAppendUndo({
      itemId: item.id,
      draft,
      statusKey: result.truncated
        ? "learning.card.appendTruncated"
        : target === "front"
          ? "learning.card.appendedFront"
          : "learning.card.appendedBack",
    });
  };
  const updateField = <Key extends keyof LearningCardDraft>(key: Key, value: LearningCardDraft[Key]) => {
    if (activeAppendState) setAppendUndo(null);
    editor.update(key, value);
  };

  return (
    <section
      className="learning-card-section"
      ref={cardRef}
      aria-label={t("learning.card.title")}
      onKeyDown={(event) => {
        if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "s") {
          event.preventDefault();
          if (canSave) void save();
        }
      }}
    >
      <div className="learning-section-heading">
        <div>
          <h3>{t("learning.card.title")}</h3>
          <p>{t("learning.card.description")}</p>
        </div>
        {item.anki_note_id !== null && <span><Check size={13} />{t("learning.card.noteId", { id: item.anki_note_id })}</span>}
      </div>
      <div className="learning-card-toolbar">
        <DropdownField
          compact
          floating
          label={t("learning.card.type")}
          value={cardType}
          options={cardTypeOptions(t)}
          disabled={disabled}
          onChange={(value) => editor.setCardType(value as LearningCardType)}
        />
        <button
          className={draft ? "secondary-button" : "primary-button"}
          type="button"
          aria-busy={generating}
          disabled={disabled || !workingText.trim()}
          onClick={() => void generate()}
        >
          {generating ? <RefreshCw className="learning-spin" size={15} /> : <PlusCircle size={15} />}
          {t(generating ? "common.loading" : draft ? "learning.card.regenerate" : "learning.card.generate")}
        </button>
        {cardType === "word_for_word_breakdown" && !hasFreshBreakdown && canUseAi && (
          <button
            className="secondary-button"
            type="button"
            aria-busy={analyzing}
            disabled={disabled || !workingText.trim()}
            onClick={() => void generateBreakdownWithAi()}
          >
            {analyzing ? <RefreshCw className="learning-spin" size={14} /> : <Sparkles size={14} />}
            {t(analyzing ? "learning.ai.analyzing" : "learning.card.generateBreakdownWithAi")}
          </button>
        )}
      </div>
      {draft ? (
        <>
          <div className="learning-card-action-bar">
            <div className="learning-card-actions">
              <button className={needsSave ? "primary-button" : "secondary-button"} type="button" aria-busy={saving} disabled={!canSave} onClick={() => void save()}>
                {saving ? <RefreshCw className="learning-spin" size={15} /> : <Save size={15} />}{t("learning.card.save")}
              </button>
              {ankiAvailable && <button className={needsSave ? "secondary-button" : "primary-button"} type="button" aria-busy={exporting} disabled={disabled || needsSave || !ankiEnabled || ankiSynced || invalidDraft} onClick={() => void workspace.exportItem(item.id)}>
                {exporting ? <RefreshCw className="learning-spin" size={15} /> : ankiSynced ? <Check size={15} /> : <PlusCircle size={15} />}
                {t(item.anki_note_id === null ? "learning.card.export" : ankiSynced ? "learning.card.exported" : "learning.card.update")}
              </button>}
              {item.analysis && (
                <AppendAnalysisControl
                  analysis={item.analysis}
                  disabled={disabled}
                  onAppend={appendAnalysis}
                />
              )}
            </div>
            {activeAppendState && (
              <div className="learning-append-feedback" role="status">
                <span className="learning-inline-hint">{t(activeAppendState.statusKey)}</span>
                {activeAppendState.statusKey !== "learning.card.appendDuplicate" && (
                  <button
                    className="secondary-button"
                    type="button"
                    disabled={disabled}
                    onClick={() => {
                      workspace.editItem(item.id, { draft: activeAppendState.draft });
                      setAppendUndo(null);
                    }}
                  >
                    <RotateCcw size={13} aria-hidden="true" />
                    {t("learning.card.undoAppend")}
                  </button>
                )}
              </div>
            )}
            {exportHint && <p className="learning-inline-hint" role="status">{t(exportHint)}</p>}
          </div>
          <div className="learning-card-form">
            {cardType === "vocabulary" && !draft.term.includes("\n") ? (
              <>
                <CardField label={t("learning.card.term")} value={draft.term} maxLength={CARD_TERM_MAX_LENGTH} disabled={disabled} onChange={(value) => updateField("term", value)} />
                <CardField label={t("learning.card.reading")} value={draft.reading ?? ""} maxLength={500} disabled={disabled} onChange={(value) => updateField("reading", value)} />
              </>
            ) : <CardTextArea label={t(cardType === "vocabulary" ? "learning.card.term" : "learning.card.front")} value={draft.term} maxLength={CARD_TERM_MAX_LENGTH} disabled={disabled} onChange={(value) => updateField("term", value)} />}
            <CardTextArea label={t("learning.card.definition")} value={draft.definition} maxLength={CARD_DEFINITION_MAX_LENGTH} disabled={disabled} onChange={(value) => updateField("definition", value)} />
          </div>
          <LearningCardPreview draft={draft} />
          <details className="learning-disclosure">
            <summary>{t("learning.card.additionalFields")}<ChevronDown size={15} aria-hidden="true" /></summary>
            <div className="learning-disclosure-body learning-card-form">
              <CardTextArea label={t("learning.card.context")} value={draft.context} maxLength={CARD_DEFINITION_MAX_LENGTH} disabled={disabled} onChange={(value) => updateField("context", value)} />
              {(cardType !== "vocabulary" || draft.term.includes("\n")) && <CardField label={t("learning.card.reading")} value={draft.reading ?? ""} maxLength={500} disabled={disabled} onChange={(value) => updateField("reading", value)} />}
              <CardField label={t("learning.card.language")} value={draft.language ?? ""} maxLength={35} disabled={disabled} onChange={(value) => updateField("language", value)} />
              <CardField label={t("learning.card.dictionary")} value={draft.dictionary ?? ""} maxLength={500} disabled={disabled} onChange={(value) => updateField("dictionary", value)} />
            </div>
          </details>
        </>
      ) : (
        <div className="learning-card-empty">
          <CreditCard size={18} aria-hidden="true" />
          <p>{t("learning.card.empty")}</p>
        </div>
      )}
    </section>
  );
}

function LearningCardPreview({ draft }: { draft: LearningCardDraft }) {
  const { t } = useTranslation();
  const [back, setBack] = useState(false);
  const [primaryTerm, ...frontNotes] = draft.term.replace(/\r\n?/g, "\n").trim().split(/\n\s*\n/);
  const frontNoteText = frontNotes.join("\n\n");
  return (
    <section className="learning-card-preview" aria-label={t("learning.card.preview")}>
      <div className="learning-section-heading">
        <h3>{t("learning.card.preview")}</h3>
        <div className="learning-tabs" data-active-index={back ? 1 : 0} role="group" aria-label={t("learning.card.preview")}>
          <button type="button" className={!back ? "active" : ""} aria-pressed={!back} onClick={() => setBack(false)}>{t("learning.card.front")}</button>
          <button type="button" className={back ? "active" : ""} aria-pressed={back} onClick={() => setBack(true)}>{t("learning.card.back")}</button>
        </div>
      </div>
      <div className="learning-card-preview-content" key={back ? "back" : "front"}>
        <p className="learning-reading-text">{primaryTerm}</p>
        {draft.reading && <p className="learning-card-preview-reading">{draft.reading}</p>}
        {!back && frontNoteText && <StructuredPreviewBlocks text={frontNoteText} className="learning-card-preview-front-notes" />}
        {back && <>
          <StructuredPreviewBlocks text={draft.definition} className="learning-card-preview-definition" />
          {draft.context && draft.context.trim() !== primaryTerm?.trim() && <div className="learning-source-translation"><span>{t("learning.card.context")}</span><p>{draft.context}</p></div>}
        </>}
      </div>
    </section>
  );
}

function StructuredPreviewBlocks({ text, className }: { text: string; className: string }) {
  const blocks = text.replace(/\r\n?/g, "\n").trim().split(/\n\s*\n/).filter(Boolean);
  if (!blocks.length) return null;
  return (
    <div className={`learning-card-preview-blocks ${className}`}>
      {blocks.map((block, index) => {
        const lines = block.split("\n").map((line) => line.trim()).filter(Boolean);
        const heading = lines[0]?.match(/^【(.+)】$/)?.[1];
        const contentLines = heading ? lines.slice(1) : lines;
        const isNumbered = contentLines.length > 0 && contentLines.every((line) => /^\d+[.)、]\s*/.test(line));
        const isBulleted = !isNumbered && contentLines.length > 0 && contentLines.every((line) => /^(?:[-*]|•)\s+/.test(line));
        return (
          <div key={index} className="learning-card-preview-block">
            {heading && <span className="learning-card-preview-pill">{heading}</span>}
            {isNumbered ? (
              <ol>{contentLines.map((line, i) => <li key={i}>{line.replace(/^\d+[.)、]\s*/, "")}</li>)}</ol>
            ) : isBulleted ? (
              <ul>{contentLines.map((line, i) => <li key={i}>{line.replace(/^(?:[-*]|•)\s+/, "")}</li>)}</ul>
            ) : contentLines.length > 0 ? (
              <p>{contentLines.join("\n")}</p>
            ) : null}
          </div>
        );
      })}
    </div>
  );
}

function CardField({ label, value, maxLength, disabled, onChange }: { label: string; value: string; maxLength?: number; disabled: boolean; onChange: (value: string) => void }) {
  return (
    <label className="learning-field">
      <span>{label}</span>
      <input value={value} maxLength={maxLength} disabled={disabled} onChange={(event) => onChange(event.target.value)} />
    </label>
  );
}

function CardTextArea({ label, value, maxLength, disabled, onChange }: { label: string; value: string; maxLength?: number; disabled: boolean; onChange: (value: string) => void }) {
  return (
    <label className="learning-field learning-field-wide">
      <span>{label}</span>
      <textarea value={value} maxLength={maxLength} disabled={disabled} onChange={(event) => onChange(event.target.value)} />
    </label>
  );
}

function cardTypeOptions(t: (key: string) => string) {
  return [
    { value: "vocabulary", label: t("learning.card.types.vocabulary") },
    { value: "sentence", label: t("learning.card.types.sentence") },
    { value: "word_for_word_breakdown", label: t("learning.card.types.wordForWordBreakdown") },
    { value: "fill_blank", label: t("learning.card.types.fillBlank") },
  ];
}
