import { useEffect, useLayoutEffect, useRef, useState, type RefObject } from "react";
import { useTranslation } from "react-i18next";
import { Check, ChevronDown, CreditCard, LayoutTemplate, Pencil, Plus, PlusCircle, RefreshCw, RotateCcw, Save, Sparkles } from "lucide-react";

import { prefersReducedMotion } from "../../app/app-motion";
import {
  CARD_DEFINITION_MAX_LENGTH,
  CARD_TERM_MAX_LENGTH,
  DEFAULT_CARD_TEMPLATES,
  analysisFormatLabels,
  applyAnalysisLayoutToDraft,
  resolveCardTemplateSelection,
  templateSelectionKey,
} from "../analysis-format";
import { useLearningCardDraftEditor } from "../hooks/useLearningCardDraftEditor";
import type { LearningWorkspaceController } from "../hooks/useLearningWorkspace";
import type {
  CardTemplateLayout,
  CustomCardTemplate,
  LearningCardDraft,
  LearningCardType,
  LearningItem,
} from "../types";
import { DropdownField } from "../../shared/ui/DropdownField";

export interface AppendFeedback {
  draft: LearningCardDraft;
  statusKey: string;
  focusTarget?: "front" | "back";
}

export function LearningCardEditor({
  item,
  workspace,
  ankiEnabled,
  ankiAvailable,
  workingText,
  prepareWorkingText,
  appendFeedback,
  onAppendFeedbackChange,
  onOpenCardTemplates,
}: {
  item: LearningItem;
  workspace: LearningWorkspaceController;
  ankiEnabled: boolean;
  ankiAvailable: boolean;
  workingText: string;
  prepareWorkingText: () => Promise<boolean>;
  appendFeedback: AppendFeedback | null;
  onAppendFeedbackChange: (next: AppendFeedback | null) => void;
  onOpenCardTemplates?: (templateKey?: string) => void;
}) {
  const { t } = useTranslation();
  const editor = useLearningCardDraftEditor(item, workspace);
  const { cardType, templateId, draft, dirty: draftDirty } = editor;
  const cardRef = useRef<HTMLElement>(null);
  const frontTextRef = useRef<HTMLTextAreaElement | null>(null);
  const backTextRef = useRef<HTMLTextAreaElement | null>(null);
  const [back, setBack] = useState(false);
  const [editingField, setEditingField] = useState<"term" | "definition" | null>(null);
  const [generation, setGeneration] = useState(0);
  const hasDraft = Boolean(draft);
  const prevHasDraftRef = useRef(hasDraft);
  const generating = workspace.busyByItem[item.id] === "draft";
  const analyzing = workspace.busyByItem[item.id] === "analysis";
  const saving = workspace.busyByItem[item.id] === "save";
  const exporting = workspace.busyByItem[item.id] === "export";
  const busy = workspace.isItemBusy(item.id);
  const disabled = busy || item.status === "archived";
  const workingTextDirty = workingText !== item.working_text;
  const canUseAi = Boolean(workspace.preferences.profileId && workspace.preferences.model.trim());
  const hasFreshBreakdown = !item.analysis_stale && !workingTextDirty && item.analysis?.task_type === "word_for_word_breakdown";
  const cardTemplates = workspace.cardTemplates ?? DEFAULT_CARD_TEMPLATES;
  const customCardTemplates = workspace.customCardTemplates ?? [];
  const activeTemplate = resolveCardTemplateSelection(
    templateSelectionKey(cardType, templateId, customCardTemplates),
    cardTemplates,
    customCardTemplates,
  );
  const needsSave = draftDirty || workingTextDirty || item.draft_stale;
  const ankiSynced = item.anki_note_id !== null && !item.anki_sync_pending && !needsSave;
  const invalidDraft = !draft?.term.trim() || !draft.definition.trim();
  const canSave = Boolean(draft) && !disabled && needsSave && Boolean(draft?.term.trim()) && Boolean(workingText.trim());
  const exportHint = invalidDraft ? "learning.card.requiredFields"
    : item.draft_stale || workingTextDirty ? "learning.card.stale"
    : draftDirty ? "learning.card.saveBeforeExport"
    : ankiAvailable && !ankiEnabled ? "learning.card.ankiDisabled"
    : "";

  // Replay only for new drafts and successful regeneration, not mount/edits/saves.
  useLayoutEffect(() => {
    const created = hasDraft && !prevHasDraftRef.current;
    prevHasDraftRef.current = hasDraft;
    if (!hasDraft || (!created && generation === 0) || !cardRef.current?.animate || prefersReducedMotion()) return;
    const animation = cardRef.current.animate([
      { opacity: 0, transform: "translateY(12px) scale(0.97)" },
      { opacity: 1, transform: "translateY(0) scale(1)" },
    ], { duration: 420, easing: "cubic-bezier(0.34, 1.56, 0.64, 1)" });
    return () => animation.cancel();
  }, [hasDraft, generation]);

  useEffect(() => {
    const target = appendFeedback?.focusTarget;
    if (!target || !draft) return;
    setBack(target === "back");
    setEditingField(target === "back" ? "definition" : "term");
    requestAnimationFrame(() => {
      const element = target === "back" ? backTextRef.current : frontTextRef.current;
      if (!element) return;
      element.focus();
      const length = element.value.length;
      element.setSelectionRange?.(length, length);
    });
  }, [appendFeedback, draft]);

  const generate = async () => {
    if (!await prepareWorkingText()) return;
    onAppendFeedbackChange(null);
    const generated = await workspace.generateDraft(item.id, activeTemplate.cardType, {
      templateId: activeTemplate.templateId,
      layout: activeTemplate.layout,
    });
    if (generated) {
      editor.acceptItem(generated);
      setGeneration((current) => current + 1);
    }
  };
  const generateBreakdownWithAi = async () => {
    if (!canUseAi || !await prepareWorkingText()) return;
    onAppendFeedbackChange(null);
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
    onAppendFeedbackChange(null);
    const saved = await workspace.saveDraft(item.id, draft);
    if (saved) editor.acceptItem(saved);
  };
  const appendAnalysis = () => {
    if (!draft || !item.analysis) return;
    const result = applyAnalysisLayoutToDraft(
      draft,
      item.analysis,
      analysisFormatLabels(t, item.analysis.task_type),
      activeTemplate.layout,
    );
    if (result.duplicate) {
      onAppendFeedbackChange({ draft, statusKey: "learning.card.appendDuplicate" });
      return;
    }
    if (!result.appendedFront && !result.appendedBack) return;
    workspace.editItem(item.id, { draft: result.draft });
    onAppendFeedbackChange({
      draft,
      statusKey: result.truncated
        ? "learning.card.appendTruncated"
        : result.appendedFront && result.appendedBack
          ? "learning.card.appendedBoth"
          : result.appendedFront
            ? "learning.card.appendedFront"
            : "learning.card.appendedBack",
      focusTarget: result.appendedBack ? "back" : "front",
    });
  };
  const updateField = <Key extends keyof LearningCardDraft>(key: Key, value: LearningCardDraft[Key]) => {
    if (appendFeedback) onAppendFeedbackChange(null);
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
        <div className="learning-control-field learning-card-type-field">
          <span>{t("learning.card.type")}</span>
          <DropdownField
            compact
            floating
            label={t("learning.card.type")}
            value={activeTemplate.selectionKey}
            options={cardTypeOptions(t, customCardTemplates)}
            disabled={disabled}
            onChange={(value) => {
              const next = resolveCardTemplateSelection(value, cardTemplates, customCardTemplates);
              editor.setTemplate(next.cardType, next.templateId);
            }}
          />
        </div>
        <button
          className="secondary-button learning-template-settings-btn"
          type="button"
          disabled={disabled}
          aria-label={t("learning.card.templates.customize")}
          data-tooltip={t("learning.card.templates.customize")}
          onClick={() => onOpenCardTemplates?.(activeTemplate.selectionKey)}
        >
          <LayoutTemplate size={14} aria-hidden="true" />
        </button>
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
        {activeTemplate.selectionKey === "word_for_word_breakdown" && !hasFreshBreakdown && canUseAi && (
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
                <button
                  className="secondary-button"
                  type="button"
                  disabled={disabled}
                  onClick={appendAnalysis}
                >
                  <Plus size={14} aria-hidden="true" />
                  {t("learning.card.appendAnalysis")}
                </button>
              )}
            </div>
            {appendFeedback && (
              <div className="learning-append-feedback" role="status">
                <span className="learning-inline-hint">{t(appendFeedback.statusKey)}</span>
                {appendFeedback.statusKey !== "learning.card.appendDuplicate" && (
                  <button
                    className="secondary-button"
                    type="button"
                    disabled={disabled}
                    onClick={() => {
                      workspace.editItem(item.id, { draft: appendFeedback.draft });
                      onAppendFeedbackChange(null);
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
          <LearningCardPreview
            draft={draft}
            cardType={cardType}
            layout={activeTemplate.layout}
            back={back}
            onBackChange={(nextBack) => {
              setBack(nextBack);
              setEditingField(null);
            }}
            editingField={editingField}
            onEditingFieldChange={setEditingField}
            disabled={disabled}
            frontTextRef={frontTextRef}
            backTextRef={backTextRef}
            onUpdateField={updateField}
          />
          <details className="learning-disclosure">
            <summary>{t("learning.card.additionalFields")}<ChevronDown size={15} aria-hidden="true" /></summary>
            <div className="learning-disclosure-body learning-card-form">
              {!(Boolean(draft.context.trim() && draft.context.trim() !== draft.term.replace(/\r\n?/g, "\n").trim().split(/\n\s*\n/)[0]?.trim()) || activeTemplate.layout.back.includes("source_sentence")) && (
                <CardTextArea label={t("learning.card.context")} value={draft.context} maxLength={CARD_DEFINITION_MAX_LENGTH} disabled={disabled} onChange={(value) => updateField("context", value)} />
              )}
              {!activeTemplate.layout.front.includes("reading") && !activeTemplate.layout.back.includes("reading") && (
                <CardField label={t("learning.card.reading")} value={draft.reading ?? ""} maxLength={500} disabled={disabled} onChange={(value) => updateField("reading", value)} />
              )}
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

function LearningCardPreview({
  draft,
  cardType,
  layout,
  back,
  onBackChange,
  editingField,
  onEditingFieldChange,
  disabled,
  frontTextRef,
  backTextRef,
  onUpdateField,
}: {
  draft: LearningCardDraft;
  cardType: LearningCardType;
  layout: CardTemplateLayout;
  back: boolean;
  onBackChange: (back: boolean) => void;
  editingField: "term" | "definition" | null;
  onEditingFieldChange: (field: "term" | "definition" | null) => void;
  disabled: boolean;
  frontTextRef: RefObject<HTMLTextAreaElement | null>;
  backTextRef: RefObject<HTMLTextAreaElement | null>;
  onUpdateField: <Key extends keyof LearningCardDraft>(key: Key, value: LearningCardDraft[Key]) => void;
}) {
  const { t } = useTranslation();
  const [primaryTerm, ...frontNotes] = draft.term.replace(/\r\n?/g, "\n").trim().split(/\n\s*\n/);
  const frontNoteText = frontNotes.join("\n\n");
  const readingOnFront = layout.front.includes("reading");
  const readingOnBack = layout.back.includes("reading");
  const termLabel = t(cardType === "vocabulary" ? "learning.card.term" : "learning.card.front");
  const showContextOnBack = Boolean(draft.context.trim() && draft.context.trim() !== primaryTerm?.trim())
    || layout.back.includes("source_sentence");

  return (
    <section className="learning-card-preview" aria-label={t("learning.card.preview")}>
      <div className="learning-section-heading">
        <h3>{t("learning.card.preview")}</h3>
        <div className="learning-tabs" data-active-index={back ? 1 : 0} role="group" aria-label={t("learning.card.preview")}>
          <button type="button" className={!back ? "active" : ""} aria-pressed={!back} onClick={() => onBackChange(false)}>{t("learning.card.front")}</button>
          <button type="button" className={back ? "active" : ""} aria-pressed={back} onClick={() => onBackChange(true)}>{t("learning.card.back")}</button>
        </div>
      </div>
      <div className="learning-card-preview-content" key={back ? "back" : "front"}>
        {!back ? (
          <>
            {frontNoteText && editingField !== "term" ? (
              <div
                className="learning-card-editable-block"
                role={disabled ? undefined : "button"}
                tabIndex={disabled ? -1 : 0}
                aria-label={termLabel}
                onClick={() => { if (!disabled) onEditingFieldChange("term"); }}
                onKeyDown={(event) => {
                  if (!disabled && (event.key === "Enter" || event.key === " ")) {
                    event.preventDefault();
                    onEditingFieldChange("term");
                  }
                }}
              >
                {!disabled && <span className="learning-card-edit-hint" aria-hidden="true"><Pencil size={12} /></span>}
                <p className="learning-reading-text">{primaryTerm}</p>
                <StructuredPreviewBlocks text={frontNoteText} className="learning-card-preview-front-notes" />
              </div>
            ) : (
              <InlineAutoTextArea
                textRef={frontTextRef}
                className="learning-card-inline-textarea learning-reading-text"
                ariaLabel={termLabel}
                placeholder={termLabel}
                value={draft.term}
                maxLength={CARD_TERM_MAX_LENGTH}
                disabled={disabled}
                autoFocus={editingField === "term"}
                onChange={(value) => onUpdateField("term", value)}
                onBlur={() => { if (editingField === "term") onEditingFieldChange(null); }}
              />
            )}
            {readingOnFront && (
              <input
                className="learning-card-inline-input learning-card-preview-reading"
                aria-label={t("learning.card.reading")}
                placeholder={t("learning.card.reading")}
                value={draft.reading ?? ""}
                maxLength={500}
                disabled={disabled}
                onChange={(event) => onUpdateField("reading", event.target.value)}
              />
            )}
          </>
        ) : (
          <>
            <p className="learning-reading-text">{primaryTerm}</p>
            {draft.reading && readingOnFront && <p className="learning-card-preview-reading">{draft.reading}</p>}
            <div className="learning-card-preview-back">
              {!readingOnFront && readingOnBack && (
                <input
                  className="learning-card-inline-input learning-card-preview-reading"
                  aria-label={t("learning.card.reading")}
                  placeholder={t("learning.card.reading")}
                  value={draft.reading ?? ""}
                  maxLength={500}
                  disabled={disabled}
                  onChange={(event) => onUpdateField("reading", event.target.value)}
                />
              )}
              {draft.definition.trim() && editingField !== "definition" ? (
                <div
                  className="learning-card-editable-block"
                  role={disabled ? undefined : "button"}
                  tabIndex={disabled ? -1 : 0}
                  aria-label={t("learning.card.definition")}
                  onClick={() => { if (!disabled) onEditingFieldChange("definition"); }}
                  onKeyDown={(event) => {
                    if (!disabled && (event.key === "Enter" || event.key === " ")) {
                      event.preventDefault();
                      onEditingFieldChange("definition");
                    }
                  }}
                >
                  {!disabled && <span className="learning-card-edit-hint" aria-hidden="true"><Pencil size={12} /></span>}
                  <StructuredPreviewBlocks text={draft.definition} className="learning-card-preview-definition" />
                </div>
              ) : (
                <InlineAutoTextArea
                  textRef={backTextRef}
                  className="learning-card-inline-textarea learning-card-preview-definition-input"
                  ariaLabel={t("learning.card.definition")}
                  placeholder={t("learning.card.definition")}
                  value={draft.definition}
                  maxLength={CARD_DEFINITION_MAX_LENGTH}
                  disabled={disabled}
                  autoFocus={editingField === "definition"}
                  onChange={(value) => onUpdateField("definition", value)}
                  onBlur={() => { if (editingField === "definition") onEditingFieldChange(null); }}
                />
              )}
              {showContextOnBack && (
                <div className="learning-source-translation">
                  <span>{t("learning.card.context")}</span>
                  <InlineAutoTextArea
                    className="learning-card-inline-textarea learning-card-preview-context-input"
                    ariaLabel={t("learning.card.context")}
                    placeholder={t("learning.card.context")}
                    value={draft.context}
                    maxLength={CARD_DEFINITION_MAX_LENGTH}
                    disabled={disabled}
                    onChange={(value) => onUpdateField("context", value)}
                  />
                </div>
              )}
            </div>
          </>
        )}
      </div>
    </section>
  );
}

function InlineAutoTextArea({
  value,
  ariaLabel,
  placeholder,
  maxLength,
  disabled,
  autoFocus,
  className,
  textRef,
  onChange,
  onBlur,
}: {
  value: string;
  ariaLabel: string;
  placeholder: string;
  maxLength?: number;
  disabled: boolean;
  autoFocus?: boolean;
  className: string;
  textRef?: RefObject<HTMLTextAreaElement | null>;
  onChange: (value: string) => void;
  onBlur?: () => void;
}) {
  const innerRef = useRef<HTMLTextAreaElement | null>(null);

  const syncHeight = () => {
    const element = innerRef.current;
    if (!element || element.offsetParent === null) return;
    element.style.height = "auto";
    if (element.scrollHeight > 0) {
      element.style.height = `${element.scrollHeight + (element.offsetHeight - element.clientHeight)}px`;
    }
  };

  useLayoutEffect(syncHeight, [value, className]);

  useEffect(() => {
    const element = innerRef.current;
    if (!element || typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(syncHeight);
    observer.observe(element);
    return () => observer.disconnect();
  }, []);

  return (
    <textarea
      ref={(node) => {
        innerRef.current = node;
        if (textRef) textRef.current = node;
      }}
      className={className}
      rows={1}
      aria-label={ariaLabel}
      placeholder={placeholder}
      value={value}
      maxLength={maxLength}
      disabled={disabled}
      autoFocus={autoFocus}
      onChange={(event) => onChange(event.target.value)}
      onBlur={onBlur}
      onKeyDown={(event) => {
        if (event.key === "Escape") {
          event.preventDefault();
          event.currentTarget.blur();
        }
      }}
    />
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

function cardTypeOptions(t: (key: string) => string, customTemplates: readonly CustomCardTemplate[]) {
  return [
    { value: "vocabulary", label: t("learning.card.types.vocabulary") },
    { value: "sentence", label: t("learning.card.types.sentence") },
    { value: "word_for_word_breakdown", label: t("learning.card.types.wordForWordBreakdown") },
    { value: "fill_blank", label: t("learning.card.types.fillBlank") },
    ...customTemplates.map((custom) => ({
      value: `custom:${custom.id}`,
      label: custom.name,
    })),
  ];
}
