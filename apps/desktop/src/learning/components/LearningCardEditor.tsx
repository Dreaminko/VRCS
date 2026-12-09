import { useEffect, useLayoutEffect, useMemo, useRef, useState, type RefObject } from "react";
import { useTranslation } from "react-i18next";
import { Check, ChevronDown, CreditCard, LayoutTemplate, Plus, PlusCircle, RefreshCw, RotateCcw, WholeWord } from "lucide-react";

import { prefersReducedMotion } from "../../app/app-motion";
import {
  CARD_DEFINITION_MAX_LENGTH,
  CARD_TERM_MAX_LENGTH,
  DEFAULT_CARD_TEMPLATES,
  type PreviewTextBlock,
  analysisFormatLabels,
  applyAnalysisLayoutToDraft,
  buildStreamingCardDraft,
  parsePreviewBlocks,
  resolveCardTemplateSelection,
  serializePreviewBlock,
  templateSelectionKey,
  updatePreviewBlock,
} from "../analysis-format";
import { normalizeLearningCardDraft } from "../learning";
import { useLearningCardDraftEditor } from "../hooks/useLearningCardDraftEditor";
import type { LearningWorkspaceController } from "../hooks/useLearningWorkspace";
import type {
  CardTemplateLayout,
  CustomCardTemplate,
  LearningCardDraft,
  LearningCardType,
  LearningItem,
  LearningTaskType,
} from "../types";
import { FillBlankBuilder, type FillBlankSelectionState } from "./FillBlankBuilder";
import { DropdownField } from "../../shared/ui/DropdownField";

export interface AppendFeedback {
  draft: LearningCardDraft;
  statusKey: string;
  focusTarget?: "front" | "back";
}

interface EditingBlockState {
  field: "term" | "definition";
  index: number;
  blocks: PreviewTextBlock[];
  value: string;
}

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
  const editor = useLearningCardDraftEditor(item, workspace);
  const { cardType, templateId, draft, dirty: draftDirty } = editor;
  const cardRef = useRef<HTMLElement>(null);
  const frontTextRef = useRef<HTMLTextAreaElement | null>(null);
  const backTextRef = useRef<HTMLTextAreaElement | null>(null);
  const activeBlockTextRef = useRef<HTMLTextAreaElement | null>(null);
  const [back, setBack] = useState(false);
  const [editingBlock, setEditingBlock] = useState<EditingBlockState | null>(null);
  const [generation, setGeneration] = useState(0);
  const [exportPending, setExportPending] = useState(false);
  const [fillBlankSelection, setFillBlankSelection] = useState<FillBlankSelectionState>({
    nativeSentence: "",
    blanks: [],
    selectedNativeTexts: [],
    canGenerate: false,
  });
  const hasDraft = Boolean(draft);
  const prevHasDraftRef = useRef(hasDraft);
  const autoSaveTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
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
  const streamingAnalysis = workspace.streamingAnalysisByItem?.[item.id];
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
  const normalizedDraftKey = useMemo(
    () => (draft ? JSON.stringify(normalizeLearningCardDraft(draft)) : ""),
    [draft],
  );
  const latestDraftStateRef = useRef({ itemId: item.id, draftKey: normalizedDraftKey });
  latestDraftStateRef.current = { itemId: item.id, draftKey: normalizedDraftKey };
  const exportHint = invalidDraft ? "learning.card.requiredFields"
    : item.draft_stale || workingTextDirty ? "learning.card.stale"
    : ankiAvailable && !ankiEnabled ? "learning.card.ankiDisabled"
    : "";

  const clearAutoSaveTimer = () => {
    if (autoSaveTimerRef.current !== null) {
      clearTimeout(autoSaveTimerRef.current);
      autoSaveTimerRef.current = null;
    }
  };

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
    setEditingBlock(null);
    clearAutoSaveTimer();
  }, [item.id]);

  useEffect(() => {
    clearAutoSaveTimer();
    if (
      !draft
      || !draftDirty
      || workingTextDirty
      || blockingBusy
      || saving
      || exportPending
      || item.status === "archived"
      || !draft.term.trim()
      || !workingText.trim()
    ) {
      return;
    }
    const targetItemId = item.id;
    const snapshotDraft = draft;
    const snapshotKey = normalizedDraftKey;
    autoSaveTimerRef.current = setTimeout(() => {
      autoSaveTimerRef.current = null;
      void workspace.saveDraft(targetItemId, snapshotDraft).then((saved) => {
        if (
          saved
          && latestDraftStateRef.current.itemId === targetItemId
          && latestDraftStateRef.current.draftKey === snapshotKey
        ) {
          editor.acceptItem(saved);
        }
      });
    }, 700);
    return clearAutoSaveTimer;
  }, [
    blockingBusy,
    draft,
    draftDirty,
    exportPending,
    item.id,
    item.status,
    normalizedDraftKey,
    saving,
    workingText,
    workingTextDirty,
    workspace.saveDraft,
  ]);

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

  const generate = async () => {
    clearAutoSaveTimer();
    if (!await prepareWorkingText()) return;
    onAppendFeedbackChange(null);
    setEditingBlock(null);
    if (activeTemplate.cardType === "fill_blank") {
      if (!fillBlankSelection.canGenerate) return;
      const prefs = workspace.fillBlankPreferences ?? {
        includeNativeOnFront: false,
        choiceCount: 4,
      };
      const generated = canUseAi
        ? await workspace.generateFillBlank(item.id, {
          nativeSentence: fillBlankSelection.nativeSentence,
          blanks: fillBlankSelection.blanks,
          selectedNativeTexts: fillBlankSelection.selectedNativeTexts,
          choiceCount: prefs.choiceCount,
          includeNativeOnFront: prefs.includeNativeOnFront,
          speakingLanguage,
          explanationLanguage,
          templateId: activeTemplate.templateId,
          layout: activeTemplate.layout,
        })
        : await workspace.generateDraft(item.id, "fill_blank", {
          templateId: activeTemplate.templateId,
          layout: activeTemplate.layout,
          fillBlankSpans: fillBlankSelection.blanks,
          includeNativeOnFront: prefs.includeNativeOnFront,
        });
      if (generated) {
        editor.acceptItem(generated);
        setGeneration((current) => current + 1);
      }
      return;
    }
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
    clearAutoSaveTimer();
    if (!canUseAi || !await prepareWorkingText()) return;
    onAppendFeedbackChange(null);
    setEditingBlock(null);
    setBack(true);
    const analyzed = await workspace.analyze(item.id, "word_for_word_breakdown");
    if (!analyzed) return;
    const generated = await workspace.generateDraft(item.id, "word_for_word_breakdown");
    if (generated) {
      editor.acceptItem(generated);
      setGeneration((current) => current + 1);
    }
  };
  const flushSave = async () => {
    clearAutoSaveTimer();
    if (!draft || !await prepareWorkingText()) return;
    onAppendFeedbackChange(null);
    const snapshotKey = normalizedDraftKey;
    const saved = await workspace.saveDraft(item.id, draft);
    if (
      saved
      && latestDraftStateRef.current.itemId === item.id
      && latestDraftStateRef.current.draftKey === snapshotKey
    ) {
      editor.acceptItem(saved);
    }
  };
  const exportCard = async () => {
    clearAutoSaveTimer();
    if (!draft || invalidDraft || !workingText.trim() || exportPending || disabled) return;
    setExportPending(true);
    onAppendFeedbackChange(null);
    setEditingBlock(null);
    try {
      if (!await prepareWorkingText()) return;
      if (draftDirty || item.draft_stale || workingTextDirty) {
        const saved = await workspace.saveDraft(item.id, draft);
        if (!saved) return;
        editor.acceptItem(saved);
      }
      await workspace.exportItem(item.id);
    } finally {
      setExportPending(false);
    }
  };
  const appendAnalysis = () => {
    if (!draft || !item.analysis) return;
    const result = applyAnalysisLayoutToDraft(
      draft,
      item.analysis,
      analysisFormatLabels(t, item.analysis.task_type),
      activeTemplate.layout,
      workspace.customCardBlocks ?? [],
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
          if (canSave) void flushSave();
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
              aria-busy={exporting || exportPending}
              disabled={disabled || exportPending || !ankiEnabled || ankiSynced || invalidDraft || !workingText.trim()}
              onClick={() => void exportCard()}
            >
              {(exporting || exportPending) ? <RefreshCw className="learning-spin" size={14} /> : ankiSynced ? <Check size={14} /> : <PlusCircle size={14} />}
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
              onClick={appendAnalysis}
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
              onClick={() => void generateBreakdownWithAi()}
            >
              {analyzing ? <RefreshCw className="learning-spin" size={14} /> : <WholeWord size={14} aria-hidden="true" />}
              {t(analyzing ? "learning.ai.analyzing" : "learning.card.generateBreakdownWithAi")}
            </button>
          )}
          <button
            className={draft ? "secondary-button" : "primary-button"}
            type="button"
            aria-busy={generating}
            disabled={disabled || !workingText.trim() || (activeTemplate.cardType === "fill_blank" && !fillBlankSelection.canGenerate)}
            onClick={() => void generate()}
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
            onUpdateField={updateField}
          />
          {!streamingDraft && (
            <details className="learning-disclosure">
              <summary>{t("learning.card.additionalFields")}<ChevronDown size={15} aria-hidden="true" /></summary>
              <div className="learning-disclosure-body learning-card-form">
                {!(Boolean(displayDraft.context.trim() && displayDraft.context.trim() !== displayDraft.term.replace(/\r\n?/g, "\n").trim().split(/\n\s*\n/)[0]?.trim()) || activeTemplate.layout.back.includes("source_sentence")) && (
                  <CardTextArea label={t("learning.card.context")} value={displayDraft.context} maxLength={CARD_DEFINITION_MAX_LENGTH} disabled={disabled} onChange={(value) => updateField("context", value)} />
                )}
                {!activeTemplate.layout.front.includes("reading") && !activeTemplate.layout.back.includes("reading") && (
                  <CardField label={t("learning.card.reading")} value={displayDraft.reading ?? ""} maxLength={500} disabled={disabled} onChange={(value) => updateField("reading", value)} />
                )}
                <CardField label={t("learning.card.language")} value={displayDraft.language ?? ""} maxLength={35} disabled={disabled} onChange={(value) => updateField("language", value)} />
                <CardField label={t("learning.card.dictionary")} value={displayDraft.dictionary ?? ""} maxLength={500} disabled={disabled} onChange={(value) => updateField("dictionary", value)} />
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

function LearningCardPreview({
  itemId,
  draft,
  cardType,
  layout,
  back,
  onBackChange,
  editingBlock,
  onEditingBlockChange,
  disabled,
  frontTextRef,
  backTextRef,
  activeBlockTextRef,
  onUpdateField,
}: {
  itemId: number;
  draft: LearningCardDraft;
  cardType: LearningCardType;
  layout: CardTemplateLayout;
  back: boolean;
  onBackChange: (back: boolean) => void;
  editingBlock: EditingBlockState | null;
  onEditingBlockChange: (next: EditingBlockState | null) => void;
  disabled: boolean;
  frontTextRef: RefObject<HTMLTextAreaElement | null>;
  backTextRef: RefObject<HTMLTextAreaElement | null>;
  activeBlockTextRef: RefObject<HTMLTextAreaElement | null>;
  onUpdateField: <Key extends keyof LearningCardDraft>(key: Key, value: LearningCardDraft[Key]) => void;
}) {
  const { t } = useTranslation();
  const termBlocks = editingBlock?.field === "term" ? editingBlock.blocks : parsePreviewBlocks(draft.term);
  const defBlocks = editingBlock?.field === "definition" ? editingBlock.blocks : parsePreviewBlocks(draft.definition);
  const primaryTerm = termBlocks[0] ? (termBlocks[0].heading ? `【${termBlocks[0].heading}】\n${termBlocks[0].body}` : termBlocks[0].body) : "";
  const editingPrimaryTerm = editingBlock?.field === "term" && editingBlock.index === 0;
  const hasFrontNotes = termBlocks.length > 1;
  const readingOnFront = layout.front.includes("reading");
  const readingOnBack = layout.back.includes("reading");
  const termLabel = t(cardType === "vocabulary" ? "learning.card.term" : "learning.card.front");
  const showContextOnBack = Boolean(draft.context.trim() && draft.context.trim() !== primaryTerm.trim())
    || layout.back.includes("source_sentence");
  const fullTranslationHeading = t("learning.card.sections.fullTranslation");
  const nativeBlockIndex = !back && cardType === "fill_blank"
    ? termBlocks.findIndex((block, idx) => idx >= 1 && block.heading === fullTranslationHeading)
    : -1;
  const currentNativeBlock = nativeBlockIndex !== -1 ? termBlocks[nativeBlockIndex]! : null;
  const lastNativeBlockRef = useRef<PreviewTextBlock | null>(null);
  useEffect(() => {
    lastNativeBlockRef.current = null;
  }, [itemId]);
  if (currentNativeBlock) {
    lastNativeBlockRef.current = currentNativeBlock;
  }
  const displayNativeBlock = currentNativeBlock ?? (!back && cardType === "fill_blank" ? lastNativeBlockRef.current : null);
  const nativeOpen = currentNativeBlock !== null;
  const hasOtherFrontNotes = termBlocks.some((_, idx) => idx >= 1 && idx !== nativeBlockIndex);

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
            <div className="learning-card-front-primary">
              <InlineAutoTextArea
                textRef={editingPrimaryTerm ? activeBlockTextRef : frontTextRef}
                className="learning-card-inline-textarea learning-reading-text"
                ariaLabel={termLabel}
                placeholder={termLabel}
                value={editingPrimaryTerm ? editingBlock.value : hasFrontNotes ? primaryTerm : draft.term}
                maxLength={CARD_TERM_MAX_LENGTH}
                disabled={disabled}
                onFocus={() => {
                  if (!hasFrontNotes || editingPrimaryTerm) return;
                  onEditingBlockChange({
                    field: "term",
                    index: 0,
                    blocks: termBlocks,
                    value: primaryTerm,
                  });
                }}
                onChange={(value) => {
                  if (!hasFrontNotes) {
                    onUpdateField("term", value);
                    return;
                  }
                  const baseBlocks = editingPrimaryTerm ? editingBlock.blocks : termBlocks;
                  const cleanHead = value.replace(/\r\n?/g, "\n").replace(/\n\s*\n+/g, "\n").trim();
                  const rest = baseBlocks.slice(1).map(serializePreviewBlock).filter(Boolean);
                  onEditingBlockChange({
                    field: "term",
                    index: 0,
                    blocks: baseBlocks,
                    value,
                  });
                  onUpdateField("term", [cleanHead, ...rest].filter(Boolean).join("\n\n"));
                }}
                onBlur={() => {
                  if (editingPrimaryTerm) onEditingBlockChange(null);
                }}
              />
              {displayNativeBlock && (
                <div
                  className="motion-reveal learning-card-native-reveal"
                  data-open={nativeOpen ? "true" : "false"}
                  aria-hidden={!nativeOpen}
                  inert={!nativeOpen}
                >
                  <div className="motion-reveal-clip">
                    <EditableStructuredBlocks
                      field="term"
                      startIndex={nativeOpen ? nativeBlockIndex : 0}
                      onlyIndex={nativeOpen ? nativeBlockIndex : 0}
                      blocks={nativeOpen ? termBlocks : [displayNativeBlock]}
                      fallbackLabel={termLabel}
                      className="learning-card-preview-front-notes learning-card-native-reveal-inner"
                      maxLength={CARD_TERM_MAX_LENGTH}
                      disabled={disabled || !nativeOpen}
                      editingBlock={nativeOpen ? editingBlock : null}
                      activeBlockTextRef={activeBlockTextRef}
                      onEditingBlockChange={onEditingBlockChange}
                      onUpdateField={onUpdateField}
                    />
                  </div>
                </div>
              )}
            </div>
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
            {hasOtherFrontNotes && (
              <EditableStructuredBlocks
                field="term"
                startIndex={1}
                excludeIndex={nativeBlockIndex}
                blocks={termBlocks}
                fallbackLabel={termLabel}
                className="learning-card-preview-front-notes"
                maxLength={CARD_TERM_MAX_LENGTH}
                disabled={disabled}
                editingBlock={editingBlock}
                activeBlockTextRef={activeBlockTextRef}
                onEditingBlockChange={onEditingBlockChange}
                onUpdateField={onUpdateField}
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
              {defBlocks.length > 0 ? (
                <EditableStructuredBlocks
                  field="definition"
                  startIndex={0}
                  blocks={defBlocks}
                  fallbackLabel={t("learning.card.definition")}
                  className="learning-card-preview-definition"
                  maxLength={CARD_DEFINITION_MAX_LENGTH}
                  disabled={disabled}
                  editingBlock={editingBlock}
                  activeBlockTextRef={activeBlockTextRef}
                  onEditingBlockChange={onEditingBlockChange}
                  onUpdateField={onUpdateField}
                />
              ) : (
                <InlineAutoTextArea
                  textRef={backTextRef}
                  className="learning-card-inline-textarea learning-card-preview-definition-input"
                  ariaLabel={t("learning.card.definition")}
                  placeholder={t("learning.card.definition")}
                  value={draft.definition}
                  maxLength={CARD_DEFINITION_MAX_LENGTH}
                  disabled={disabled}
                  onChange={(value) => onUpdateField("definition", value)}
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
  onFocus,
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
  onFocus?: () => void;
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
      onFocus={onFocus}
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

function EditableStructuredBlocks({
  field,
  startIndex,
  onlyIndex,
  excludeIndex = -1,
  blocks,
  fallbackLabel,
  className,
  maxLength,
  disabled,
  editingBlock,
  activeBlockTextRef,
  onEditingBlockChange,
  onUpdateField,
}: {
  field: "term" | "definition";
  startIndex: number;
  onlyIndex?: number;
  excludeIndex?: number;
  blocks: readonly PreviewTextBlock[];
  fallbackLabel: string;
  className: string;
  maxLength: number;
  disabled: boolean;
  editingBlock: EditingBlockState | null;
  activeBlockTextRef: RefObject<HTMLTextAreaElement | null>;
  onEditingBlockChange: (next: EditingBlockState | null) => void;
  onUpdateField: <Key extends keyof LearningCardDraft>(key: Key, value: LearningCardDraft[Key]) => void;
}) {
  const indexedBlocks = blocks
    .map((block, index) => ({ block, index }))
    .filter(({ index }) => index >= startIndex && index !== excludeIndex && (onlyIndex === undefined || index === onlyIndex));
  if (!indexedBlocks.length) return null;

  const openBlock = (index: number, block: PreviewTextBlock) => {
    if (disabled) return;
    onEditingBlockChange({
      field,
      index,
      blocks: [...blocks],
      value: block.body,
    });
  };

  return (
    <div className={`learning-card-preview-blocks ${className}`}>
      {indexedBlocks.map(({ block, index }) => {
        const isEditing = editingBlock?.field === field && editingBlock.index === index;
        const contentLines = block.body.split("\n").map((line) => line.trim()).filter(Boolean);
        const isNumbered = contentLines.length > 0 && contentLines.every((line) => /^\d+[.)、]\s*/.test(line));
        const isBulleted = !isNumbered && contentLines.length > 0 && contentLines.every((line) => /^(?:[-*]|•)\s+/.test(line));
        const hasMixedBullets = !isNumbered && !isBulleted && contentLines.some((line) => /^(?:[-*]|•)\s+/.test(line));

        let editControl: React.ReactNode = null;
        if (isEditing) {
          const otherLength = editingBlock.blocks.reduce(
            (sum, entry, i) => (i === index ? sum : sum + serializePreviewBlock(entry).length),
            0,
          );
          const headingOverhead = block.heading ? block.heading.length + 3 : 0;
          const maxBlockLength = Math.max(
            0,
            maxLength - otherLength - editingBlock.blocks.length * 2 - headingOverhead,
          );
          editControl = (
            <InlineAutoTextArea
              textRef={activeBlockTextRef}
              className="learning-card-inline-textarea learning-card-preview-definition-input"
              ariaLabel={block.heading ?? fallbackLabel}
              placeholder={block.heading ?? fallbackLabel}
              value={editingBlock.value}
              maxLength={maxBlockLength}
              disabled={disabled}
              autoFocus
              onChange={(nextValue) => {
                onEditingBlockChange({ ...editingBlock, value: nextValue });
                onUpdateField(field, updatePreviewBlock(editingBlock.blocks, index, nextValue));
              }}
              onBlur={() => {
                if (editingBlock?.field === field && editingBlock.index === index) {
                  onEditingBlockChange(null);
                }
              }}
            />
          );
        } else if (contentLines.length > 0) {
          editControl = (
            <div
              className="learning-card-editable-text"
              role={disabled ? undefined : "button"}
              tabIndex={disabled ? -1 : 0}
              aria-label={block.heading ?? fallbackLabel}
              onMouseDown={(event) => {
                if (disabled || !editingBlock) return;
                event.preventDefault();
                openBlock(index, block);
              }}
              onClick={() => openBlock(index, block)}
              onKeyDown={(event) => {
                if (!disabled && (event.key === "Enter" || event.key === " ")) {
                  event.preventDefault();
                  openBlock(index, block);
                }
              }}
            >
              {isNumbered ? (
                <ol>{contentLines.map((line, i) => <li key={i}>{line.replace(/^\d+[.)、]\s*/, "")}</li>)}</ol>
              ) : isBulleted ? (
                <ul>{contentLines.map((line, i) => <li key={i}>{line.replace(/^(?:[-*]|•)\s+/, "")}</li>)}</ul>
              ) : hasMixedBullets ? (
                <div className="learning-card-note-groups">
                  {groupNoteLines(contentLines).map((group, groupIdx) => (
                    <div key={groupIdx} className="learning-card-note-group">
                      {group.title && <strong>{group.title}</strong>}
                      {group.items.length > 0 && (
                        <ul>{group.items.map((itemLine, itemIdx) => <li key={itemIdx}>{itemLine}</li>)}</ul>
                      )}
                    </div>
                  ))}
                </div>
              ) : (
                <p>{contentLines.join("\n")}</p>
              )}
            </div>
          );
        }

        return (
          <div key={index} className="learning-card-preview-block">
            {block.heading && <span className="learning-card-preview-pill">{block.heading}</span>}
            {editControl}
          </div>
        );
      })}
    </div>
  );
}

function groupNoteLines(lines: readonly string[]) {
  const groups: { title: string | null; items: string[] }[] = [];
  for (const line of lines) {
    if (/^(?:[-*]|•)\s+/.test(line)) {
      const cleaned = line.replace(/^(?:[-*]|•)\s+/, "");
      if (groups.length === 0) groups.push({ title: null, items: [] });
      groups[groups.length - 1]!.items.push(cleaned);
    } else {
      groups.push({ title: line, items: [] });
    }
  }
  return groups;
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
