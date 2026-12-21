import { useEffect, useMemo, useRef, useState, type Dispatch, type SetStateAction } from "react";
import { useTranslation } from "react-i18next";

import {
  analysisFormatLabels,
  applyAnalysisLayoutToDraft,
  type resolveCardTemplateSelection,
} from "../analysis-format";
import { executeGenerateBreakdownWithAi } from "../card-actions";
import { normalizeLearningCardDraft } from "../learning";
import type { LearningCardDraft, LearningItem } from "../types";
import type { EditingBlockState } from "../components/EditableStructuredBlocks";
import type { FillBlankSelectionState } from "../components/FillBlankBuilder";
import type { useLearningCardDraftEditor } from "./useLearningCardDraftEditor";
import type { LearningWorkspaceController } from "./useLearningWorkspace";

export interface AppendFeedback {
  draft: LearningCardDraft;
  statusKey: string;
  focusTarget?: "front" | "back";
}

export function useLearningCardActions({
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
  onGenerated,
}: {
  item: LearningItem;
  workspace: LearningWorkspaceController;
  editor: ReturnType<typeof useLearningCardDraftEditor>;
  activeTemplate: ReturnType<typeof resolveCardTemplateSelection>;
  workingText: string;
  workingTextDirty: boolean;
  canUseAi: boolean;
  blockingBusy: boolean;
  saving: boolean;
  disabled: boolean;
  invalidDraft: boolean;
  speakingLanguage: string | null;
  explanationLanguage: string;
  fillBlankSelection: FillBlankSelectionState;
  appendFeedback: AppendFeedback | null;
  prepareWorkingText: () => Promise<boolean>;
  onAppendFeedbackChange: (next: AppendFeedback | null) => void;
  setEditingBlock: Dispatch<SetStateAction<EditingBlockState | null>>;
  setBack: Dispatch<SetStateAction<boolean>>;
  onGenerated: () => void;
}) {
  const { t } = useTranslation();
  const { draft, dirty: draftDirty } = editor;
  const [exportPending, setExportPending] = useState(false);
  const autoSaveTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  const normalizedDraftKey = useMemo(
    () => (draft ? JSON.stringify(normalizeLearningCardDraft(draft)) : ""),
    [draft],
  );
  const latestDraftStateRef = useRef({ itemId: item.id, draftKey: normalizedDraftKey });
  latestDraftStateRef.current = { itemId: item.id, draftKey: normalizedDraftKey };

  const clearAutoSaveTimer = () => {
    if (autoSaveTimerRef.current !== null) {
      clearTimeout(autoSaveTimerRef.current);
      autoSaveTimerRef.current = null;
    }
  };

  useEffect(() => {
    setEditingBlock(null);
    clearAutoSaveTimer();
  }, [item.id, setEditingBlock]);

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
        onGenerated();
      }
      return;
    }
    const generated = await workspace.generateDraft(item.id, activeTemplate.cardType, {
      templateId: activeTemplate.templateId,
      layout: activeTemplate.layout,
    });
    if (generated) {
      editor.acceptItem(generated);
      onGenerated();
    }
  };

  const generateBreakdownWithAi = async () => {
    await executeGenerateBreakdownWithAi({
      itemId: item.id,
      canUseAi,
      speakingLanguage,
      explanationLanguage,
      clearAutoSaveTimer,
      prepareWorkingText,
      clearAppendFeedback: () => onAppendFeedbackChange(null),
      clearEditingBlock: () => setEditingBlock(null),
      showBack: () => setBack(true),
      analyze: workspace.analyze,
      generateDraft: workspace.generateDraft,
      acceptItem: editor.acceptItem,
      onGenerated,
    });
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

  return {
    exportPending,
    generate,
    generateBreakdownWithAi,
    flushSave,
    exportCard,
    appendAnalysis,
    updateField,
  };
}
