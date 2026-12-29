import { useEffect, useId, useLayoutEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Check, ChevronDown, CreditCard, LayoutTemplate, Plus, PlusCircle, RefreshCw, RotateCcw, WholeWord } from "lucide-react";

import { prefersReducedMotion } from "../../shared/app-motion";
import { DropdownField } from "../../shared/ui/DropdownField";
import {
  CARD_DEFINITION_MAX_LENGTH,
  DEFAULT_CARD_TEMPLATES,
  analysisFormatLabels,
  buildStreamingCardDraft,
  parsePreviewBlocks,
  resolveCardTemplateSelection,
  templateSelectionKey,
} from "../analysis-format";
import { useLearningCardActions, type AppendFeedback } from "../hooks/useLearningCardActions";
import { useLearningCardDraftEditor } from "../hooks/useLearningCardDraftEditor";
import type { LearningWorkspaceController } from "../hooks/useLearningWorkspace";
import { useStreamingLearningAnalysis } from "../learning-store";
import type {
  LearningItem,
  LearningTaskType,
} from "../types";
import type { EditingBlockState } from "./EditableStructuredBlocks";
import { FillBlankBuilder, type FillBlankSelectionState } from "./FillBlankBuilder";
import { CardField, CardTextArea, cardTypeOptions } from "./LearningCardFields";
import { LearningCardPreview } from "./LearningCardPreview";

export type { AppendFeedback };

export function LearningCardEditor({
  item,
  workspace,
  ankiEnabled,
  ankiAvailable,
  workingText,
  active = true,
  speakingLanguage = null,
  explanationLanguage = "en",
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
  active?: boolean;
  speakingLanguage?: string | null;
  explanationLanguage?: string;
  prepareWorkingText: () => Promise<boolean>;
  appendFeedback: AppendFeedback | null;
  onAppendFeedbackChange: (next: AppendFeedback | null) => void;
  onOpenCardTemplates?: (templateKey?: string) => void;
}) {
  const { t } = useTranslation();
  const generateHintId = useId();
  const editor = useLearningCardDraftEditor(item, workspace);
  const { cardType, templateId, draft, dirty: draftDirty } = editor;
  const cardRef = useRef<HTMLElement>(null);
  const frontTextRef = useRef<HTMLTextAreaElement | null>(null);
  const backTextRef = useRef<HTMLTextAreaElement | null>(null);
  const activeBlockTextRef = useRef<HTMLTextAreaElement | null>(null);
  const [back, setBack] = useState(false);
  const [editingBlock, setEditingBlock] = useState<EditingBlockState | null>(null);
  const [generation, setGeneration] = useState(0);
  const [fillBlankSelection, setFillBlankSelection] = useState<FillBlankSelectionState>({
    nativeSentence: "",
    blanks: [],
    selectedNativeTexts: [],
    canGenerate: false,
  });
  const hasDraft = Boolean(draft);
  const prevHasDraftRef = useRef(hasDraft);
  const busyAction = workspace.busyByItem[item.id];
  const generating = busyAction === "draft";
  const analyzing = busyAction === "analysis";
  const saving = busyAction === "save";
  const exporting = busyAction === "export";
  const blockingBusy = Boolean(busyAction && busyAction !== "save");
  const disabled = blockingBusy || item.status === "archived";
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
  const streamingAnalysis = useStreamingLearningAnalysis(analyzing ? item.id : null);
  const streamingDraft = useMemo(() => {
    if (!analyzing || !streamingAnalysis) return null;
    const taskType = streamingAnalysis.partial.task_type === "word_for_word_breakdown"
      ? "word_for_word_breakdown"
      : undefined;
    return buildStreamingCardDraft(
      item,
      workingText,
      streamingAnalysis.partial,
      activeTemplate,
      analysisFormatLabels(t, taskType as LearningTaskType | undefined),
      workspace.customCardBlocks ?? [],
    );
  }, [activeTemplate, analyzing, item, streamingAnalysis, t, workingText, workspace.customCardBlocks]);
  const displayDraft = streamingDraft ?? draft;
  const needsSave = draftDirty || workingTextDirty || item.draft_stale;
  const ankiSynced = item.anki_note_id !== null && !item.anki_sync_pending && !needsSave;
  const invalidDraft = !draft?.term.trim() || !draft.definition.trim();
  const canSave = Boolean(draft) && !disabled && needsSave && Boolean(draft?.term.trim()) && Boolean(workingText.trim());
  const exportHint = invalidDraft ? "learning.card.requiredFields"
    : item.draft_stale || workingTextDirty ? "learning.card.stale"
    : ankiAvailable && !ankiEnabled ? "learning.card.ankiDisabled"
    : "";
  const fillBlankGenerateBlocked = activeTemplate.cardType === "fill_blank" && !fillBlankSelection.canGenerate;
  const fillBlankGenerateHint = !disabled && Boolean(workingText.trim()) && fillBlankGenerateBlocked
    ? t(canUseAi ? "learning.card.fillBlank.empty" : "learning.card.fillBlank.selectLearningWordsHint")
    : undefined;

  const actions = useLearningCardActions({
    item,
    workspace,
    editor,
    activeTemplate,
    workingText,
    workingTextDirty,
    canUseAi,
    blockingBusy,
    saving,
    disabled,
    invalidDraft,
    speakingLanguage,
    explanationLanguage,
    fillBlankSelection,
    appendFeedback,
    prepareWorkingText,
    onAppendFeedbackChange,
    setEditingBlock,
    setBack,
    onGenerated: () => setGeneration((current) => current + 1),
  });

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
    const field = target === "back" ? "definition" : "term";
    const blocks = parsePreviewBlocks(draft[field]);
    setBack(target === "back");
    if (blocks.length > 0) {
      const index = blocks.length - 1;
      setEditingBlock({
        field,
        index,
        blocks,
        value: blocks[index]!.body,
      });
    } else {
      setEditingBlock(null);
    }
    requestAnimationFrame(() => {
      const element = activeBlockTextRef.current
        ?? (target === "back" ? backTextRef.current : frontTextRef.current);
      if (!element) return;
      element.focus();
      const length = element.value.length;
      element.setSelectionRange?.(length, length);
    });
  }, [appendFeedback]);

  return (
    <section
      className="learning-card-section"
      ref={cardRef}
      aria-label={t("learning.card.title")}
      onKeyDown={(event) => {
        if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "s") {
          event.preventDefault();
          if (canSave) void actions.flushSave();
        }
      }}
    >
      <div className="learning-section-heading learning-card-heading">
        <div className="learning-card-heading-copy">
          <div className="learning-card-title-row">
            <h3>{t("learning.card.title")}</h3>
            {item.anki_note_id !== null && (
              <span className="learning-card-note-badge">
                <Check size={12} aria-hidden="true" />
                {t("learning.card.noteId", { id: item.anki_note_id })}
              </span>
            )}
          </div>
        </div>
        {draft && ankiAvailable && (
          <div className="learning-card-actions">
            <button
              className={ankiSynced ? "secondary-button" : "primary-button"}
              type="button"
              aria-busy={exporting || actions.exportPending}
              disabled={disabled || actions.exportPending || !ankiEnabled || ankiSynced || invalidDraft || !workingText.trim()}
              onClick={() => void actions.exportCard()}
            >
              {(exporting || actions.exportPending) ? <RefreshCw className="learning-spin" size={14} /> : ankiSynced ? <Check size={14} /> : <PlusCircle size={14} />}
              {t(item.anki_note_id === null ? "learning.card.export" : ankiSynced ? "learning.card.exported" : "learning.card.update")}
            </button>
          </div>
        )}
      </div>
      <div className="learning-card-toolbar">
        <div className="learning-control-field learning-card-type-field">
          <span>{t("learning.card.type")}</span>
          <div className="learning-card-type-controls">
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
          </div>
        </div>
        <div className="learning-card-toolbar-actions">
          {draft && item.analysis && (
            <button
              className="secondary-button"
              type="button"
              disabled={disabled}
              onClick={actions.appendAnalysis}
            >
              <Plus size={14} aria-hidden="true" />
              {t("learning.card.appendAnalysis")}
            </button>
          )}
          {activeTemplate.selectionKey === "word_for_word_breakdown" && !hasFreshBreakdown && canUseAi && (
            <button
              className="secondary-button"
              type="button"
              aria-busy={analyzing}
              disabled={disabled || !workingText.trim()}
              onClick={() => void actions.generateBreakdownWithAi()}
            >
              {analyzing ? <RefreshCw className="learning-spin" size={14} /> : <WholeWord size={14} aria-hidden="true" />}
              {t(analyzing ? "learning.ai.analyzing" : "learning.card.generateBreakdownWithAi")}
            </button>
          )}
          <span
            className="learning-card-generate-trigger"
            data-tooltip={fillBlankGenerateHint}
            data-tooltip-prose={fillBlankGenerateHint ? "" : undefined}
          >
            <button
              className={draft ? "secondary-button" : "primary-button"}
              type="button"
              aria-busy={generating}
              aria-describedby={fillBlankGenerateHint ? generateHintId : undefined}
              disabled={disabled || !workingText.trim() || fillBlankGenerateBlocked}
              onClick={() => void actions.generate()}
            >
              {generating ? (
                <RefreshCw className="learning-spin" size={14} />
              ) : draft ? (
                <RefreshCw size={14} />
              ) : (
                <PlusCircle size={14} />
              )}
              {t(generating ? "common.loading" : draft ? "learning.card.regenerate" : "learning.card.generate")}
            </button>
            {fillBlankGenerateHint && (
              <span id={generateHintId} className="learning-sr-only">
                {fillBlankGenerateHint}
              </span>
            )}
          </span>
        </div>
      </div>
      {activeTemplate.cardType === "fill_blank" && (
        <FillBlankBuilder
          item={item}
          active={active}
          workingText={workingText}
          speakingLanguage={speakingLanguage}
          explanationLanguage={explanationLanguage}
          canUseAi={canUseAi}
          disabled={disabled}
          draft={draft}
          workspace={workspace}
          onSelectionChange={setFillBlankSelection}
          onUpdateDraft={(nextDraft) => {
            if (appendFeedback) onAppendFeedbackChange(null);
            setEditingBlock(null);
            workspace.editItem(item.id, { draft: nextDraft });
          }}
        />
      )}
      {analyzing && (
        <div className="learning-analyzing-row">
          <p className="learning-inline-hint" role="status">
            {t(streamingAnalysis?.stage === "repairing" ? "learning.ai.repairing" : "learning.ai.analyzing")}
          </p>
          {workspace.cancelAnalysis && (
            <button className="secondary-button" type="button" onClick={() => workspace.cancelAnalysis(item.id)}>
              {t("common.cancel")}
            </button>
          )}
        </div>
      )}
      {displayDraft ? (
        <>
          {!streamingDraft && (appendFeedback || exportHint) && (
            <div className="learning-card-feedback">
              {appendFeedback && (
                <div className="learning-append-feedback" role="status">
                  <span className="learning-inline-hint">{t(appendFeedback.statusKey)}</span>
                  {appendFeedback.statusKey !== "learning.card.appendDuplicate" && (
                    <button
                      className="secondary-button"
                      type="button"
                      disabled={disabled}
                      onClick={() => {
                        setEditingBlock(null);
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
          )}
          <LearningCardPreview
            itemId={item.id}
            draft={displayDraft}
            cardType={cardType}
            layout={activeTemplate.layout}
            back={back}
            onBackChange={(nextBack) => {
              setBack(nextBack);
              setEditingBlock(null);
            }}
            editingBlock={streamingDraft ? null : editingBlock}
            onEditingBlockChange={setEditingBlock}
            disabled={disabled || Boolean(streamingDraft)}
            frontTextRef={frontTextRef}
            backTextRef={backTextRef}
            activeBlockTextRef={activeBlockTextRef}
            onUpdateField={actions.updateField}
          />
          {!streamingDraft && (
            <details className="learning-disclosure">
              <summary>{t("learning.card.additionalFields")}<ChevronDown size={15} aria-hidden="true" /></summary>
              <div className="learning-disclosure-body learning-card-form">
                {!(Boolean(displayDraft.context.trim() && displayDraft.context.trim() !== displayDraft.term.replace(/\r\n?/g, "\n").trim().split(/\n\s*\n/)[0]?.trim()) || activeTemplate.layout.back.includes("source_sentence")) && (
                  <CardTextArea label={t("learning.card.context")} value={displayDraft.context} maxLength={CARD_DEFINITION_MAX_LENGTH} disabled={disabled} onChange={(value) => actions.updateField("context", value)} />
                )}
                {!activeTemplate.layout.front.includes("reading") && !activeTemplate.layout.back.includes("reading") && (
                  <CardField label={t("learning.card.reading")} value={displayDraft.reading ?? ""} maxLength={500} disabled={disabled} onChange={(value) => actions.updateField("reading", value)} />
                )}
                <CardField label={t("learning.card.language")} value={displayDraft.language ?? ""} maxLength={35} disabled={disabled} onChange={(value) => actions.updateField("language", value)} />
                <CardField label={t("learning.card.dictionary")} value={displayDraft.dictionary ?? ""} maxLength={500} disabled={disabled} onChange={(value) => actions.updateField("dictionary", value)} />
              </div>
            </details>
          )}
        </>
      ) : (
        <div className="learning-card-empty">
          <CreditCard size={18} aria-hidden="true" />
          <p>{t(activeTemplate.cardType === "fill_blank" ? "learning.card.fillBlank.empty" : "learning.card.empty")}</p>
        </div>
      )}
    </section>
  );
}
