import { useCallback, useEffect, useRef, useState } from "react";

import {
  combineSubtitleText,
  MAX_CACHED_QUICK_ANALYSES,
  mergeInlineBreakdownFields,
  pruneQuickAnalyses,
  type SubtitleQuickAnalysis,
} from "../../subtitles/subtitle-actions";
import type { Subtitle } from "../../subtitles/types";
import { learningApi } from "../api";
import { subtitleLearningKey, subtitleSelectionLearningKey } from "../learning";
import type { LearningItem, LearningTaskType } from "../types";
import type { LearningWorkspaceController } from "./useLearningWorkspace";

type QuickAnalysisOptions = {
  taskType?: LearningTaskType;
  force?: boolean;
  openPopover?: boolean;
  nativeText?: string | null;
};

type QuickAnalysisTarget = {
  key: string;
  anchorSubtitleId: number | null;
  sourceText: string;
  taskType: LearningTaskType;
  itemId?: number | null;
  collect?: () => Promise<LearningItem | null>;
  force?: boolean;
  openPopover?: boolean;
  nativeText?: string | null;
};

export { MAX_CACHED_QUICK_ANALYSES, pruneQuickAnalyses };

export function useSubtitleLearningActions({
  workspace,
  clearLookup,
  openLearningPage,
  conversationId = null,
}: {
  workspace: LearningWorkspaceController;
  clearLookup: () => void;
  openLearningPage: () => void;
  conversationId?: string | null;
}) {
  const [analysesByKey, setAnalysesByKey] = useState<Record<string, SubtitleQuickAnalysis>>({});
  const [openAnalysisKey, setOpenAnalysisKey] = useState<string | null>(null);
  const analysesByKeyRef = useRef(analysesByKey);
  const openAnalysisKeyRef = useRef(openAnalysisKey);
  openAnalysisKeyRef.current = openAnalysisKey;
  const requestSeqRef = useRef<Record<string, number>>({});
  const prevConversationIdRef = useRef<string | null>(conversationId);

  const commitAnalyses = useCallback((raw: Record<string, SubtitleQuickAnalysis>, openKey: string | null) => {
    const next = pruneQuickAnalyses(raw, openKey);
    for (const seqKey of Object.keys(requestSeqRef.current)) {
      if (!(seqKey in next)) {
        delete requestSeqRef.current[seqKey];
      }
    }
    analysesByKeyRef.current = next;
    setAnalysesByKey(next);
  }, []);

  const setAnalysisEntry = useCallback((key: string, entry: SubtitleQuickAnalysis) => {
    const raw = { ...analysesByKeyRef.current };
    delete raw[key];
    raw[key] = entry;
    commitAnalyses(raw, openAnalysisKeyRef.current);
  }, [commitAnalyses]);

  const removeAnalysisEntry = useCallback((key: string) => {
    if (!(key in analysesByKeyRef.current)) return;
    const next = { ...analysesByKeyRef.current };
    delete next[key];
    delete requestSeqRef.current[key];
    analysesByKeyRef.current = next;
    setAnalysesByKey(next);
  }, []);

  useEffect(() => {
    const previous = prevConversationIdRef.current;
    if (conversationId !== null) {
      prevConversationIdRef.current = conversationId;
    }
    if (previous === null || conversationId === null || previous === conversationId) return;
    openAnalysisKeyRef.current = null;
    setOpenAnalysisKey(null);
    const current = analysesByKeyRef.current;
    const keys = Object.keys(current);
    if (keys.length === 0) return;
    const retained: Record<string, SubtitleQuickAnalysis> = {};
    for (const key of keys) {
      if (current[key].status === "analyzing") {
        retained[key] = current[key];
      } else {
        delete requestSeqRef.current[key];
      }
    }
    analysesByKeyRef.current = retained;
    setAnalysesByKey(retained);
  }, [conversationId]);

  const openLearningItem = useCallback((itemId: number, item?: LearningItem) => {
    clearLookup();
    workspace.setStatusFilter("all");
    if (item && workspace.applyItem) workspace.applyItem(item, true);
    else workspace.setSelectedId(itemId);
    openLearningPage();
  }, [clearLookup, openLearningPage, workspace.applyItem, workspace.setSelectedId, workspace.setStatusFilter]);

  const openSubtitleLearning = useCallback(async (subtitle: Subtitle) => {
    const item = await workspace.collectSubtitle(subtitle);
    if (!item) return null;
    openLearningItem(item.id, item);
    return item;
  }, [openLearningItem, workspace.collectSubtitle]);

  const maybePrepareAlignment = useCallback((
    key: string,
    item: Pick<LearningItem, "id" | "working_text" | "source_language">,
    nativeText: string | null | undefined,
  ) => {
    const trimmedNative = nativeText?.trim();
    if (!trimmedNative || key.startsWith("subtitles:") || !workspace.prepareFillBlank) return;
    const current = analysesByKeyRef.current[key];
    if (current?.alignment && current.alignmentNativeText === trimmedNative) return;
    void workspace.prepareFillBlank(item.id, {
      workingText: item.working_text,
      nativeText: trimmedNative,
      speakingLanguage: item.source_language,
    }).then((response) => {
      if (!response) return;
      const latest = analysesByKeyRef.current[key];
      if (!latest || latest.itemId !== item.id) return;
      setAnalysisEntry(key, {
        ...latest,
        alignment: response,
        alignmentNativeText: trimmedNative,
      });
    }).catch(() => undefined);
  }, [setAnalysisEntry, workspace.prepareFillBlank]);

  const runQuickAnalysis = useCallback(async (
    target: QuickAnalysisTarget,
  ): Promise<SubtitleQuickAnalysis | null> => {
    clearLookup();
    const shouldOpenPopover = target.openPopover ?? true;

    if (!workspace.preferences.profileId || !workspace.preferences.model.trim()) {
      const item = target.collect ? await target.collect() : null;
      const itemId = item?.id ?? target.itemId;
      if (itemId != null) openLearningItem(itemId, item ?? undefined);
      return null;
    }

    const previousEntry = analysesByKeyRef.current[target.key];
    if (
      !target.force
      && previousEntry?.status === "completed"
      && previousEntry.analysis
      && previousEntry.taskType === target.taskType
    ) {
      let currentEntry = previousEntry;
      if (!shouldOpenPopover) {
        const merged = mergeInlineBreakdownFields(previousEntry, previousEntry.analysis, true);
        if (
          merged.inlineSegments !== previousEntry.inlineSegments
          || merged.inlineBreakdownReady !== previousEntry.inlineBreakdownReady
        ) {
          currentEntry = {
            ...previousEntry,
            ...merged,
          };
          setAnalysisEntry(target.key, currentEntry);
        }
      }
      if (shouldOpenPopover) setOpenAnalysisKey(target.key);
      if (currentEntry.itemId !== null && target.nativeText?.trim()) {
        maybePrepareAlignment(target.key, {
          id: currentEntry.itemId,
          working_text: currentEntry.sourceText,
          source_language: null,
        }, target.nativeText);
      }
      return currentEntry;
    }
    if (previousEntry?.status === "analyzing" && previousEntry.taskType === target.taskType) {
      if (shouldOpenPopover) setOpenAnalysisKey(target.key);
      return previousEntry;
    }

    const seq = (requestSeqRef.current[target.key] ?? 0) + 1;
    requestSeqRef.current[target.key] = seq;

    const baseEntry: SubtitleQuickAnalysis = {
      key: target.key,
      anchorSubtitleId: target.anchorSubtitleId ?? previousEntry?.anchorSubtitleId ?? null,
      sourceText: target.sourceText || previousEntry?.sourceText || "",
      itemId: target.itemId ?? previousEntry?.itemId ?? null,
      status: "analyzing",
      taskType: target.taskType,
      analysis: previousEntry?.analysis ?? null,
      error: "",
      inlineSegments: previousEntry?.inlineSegments,
      inlineBreakdownReady: previousEntry?.inlineBreakdownReady,
      alignment: previousEntry?.alignment,
      alignmentNativeText: previousEntry?.alignmentNativeText,
    };
    setAnalysisEntry(target.key, baseEntry);
    if (shouldOpenPopover) setOpenAnalysisKey(target.key);

    const restoreOrClear = () => {
      const latest = analysesByKeyRef.current[target.key];
      if (previousEntry?.analysis) {
        const restored: SubtitleQuickAnalysis = {
          ...previousEntry,
          status: "completed",
          taskType: previousEntry.analysis.task_type,
          error: "",
          alignment: latest?.alignment ?? previousEntry.alignment,
          alignmentNativeText: latest?.alignmentNativeText ?? previousEntry.alignmentNativeText,
        };
        setAnalysisEntry(target.key, restored);
        return restored;
      }
      removeAnalysisEntry(target.key);
      setOpenAnalysisKey((current) => (current === target.key ? null : current));
      return null;
    };

    let itemId = target.itemId ?? null;
    let collectedItem: LearningItem | null = null;
    if (target.collect) {
      collectedItem = await target.collect();
      if (requestSeqRef.current[target.key] !== seq) return null;
      if (!collectedItem) return restoreOrClear();
      itemId = collectedItem.id;
    } else if (itemId !== null) {
      collectedItem = workspace.selectedItem?.id === itemId
        ? workspace.selectedItem
        : await learningApi.learningItem(itemId).catch(() => null);
      if (requestSeqRef.current[target.key] !== seq) return null;
    }

    if (itemId === null) return restoreOrClear();

    if (collectedItem?.status === "archived") {
      removeAnalysisEntry(target.key);
      setOpenAnalysisKey((current) => (current === target.key ? null : current));
      openLearningItem(collectedItem.id, collectedItem);
      return null;
    }

    const analyzingEntry: SubtitleQuickAnalysis = {
      ...baseEntry,
      itemId,
      sourceText: baseEntry.sourceText || collectedItem?.working_text || "",
    };
    setAnalysisEntry(target.key, analyzingEntry);

    const alignmentNativeText = collectedItem && collectedItem.working_text !== target.sourceText
      ? collectedItem.source_translation
      : target.nativeText;
    maybePrepareAlignment(
      target.key,
      collectedItem ?? {
        id: itemId,
        working_text: analyzingEntry.sourceText,
        source_language: null,
      },
      alignmentNativeText,
    );

    if (
      !target.force
      && collectedItem?.analysis
      && collectedItem.analysis.task_type === target.taskType
      && !collectedItem.analysis_stale
    ) {
      const latest = analysesByKeyRef.current[target.key];
      const reused: SubtitleQuickAnalysis = {
        ...analyzingEntry,
        status: "completed",
        taskType: collectedItem.analysis.task_type,
        analysis: collectedItem.analysis,
        error: "",
        ...mergeInlineBreakdownFields(previousEntry, collectedItem.analysis, !shouldOpenPopover),
        alignment: latest?.alignment ?? analyzingEntry.alignment,
        alignmentNativeText: latest?.alignmentNativeText ?? analyzingEntry.alignmentNativeText,
      };
      setAnalysisEntry(target.key, reused);
      return reused;
    }

    const analyzed = await workspace.analyze(itemId, target.taskType);
    if (requestSeqRef.current[target.key] !== seq) return null;

    if (analyzed?.analysis) {
      const latest = analysesByKeyRef.current[target.key];
      const completed: SubtitleQuickAnalysis = {
        ...analyzingEntry,
        itemId: analyzed.id,
        status: "completed",
        taskType: analyzed.analysis.task_type,
        analysis: analyzed.analysis,
        error: "",
        ...mergeInlineBreakdownFields(previousEntry, analyzed.analysis, !shouldOpenPopover),
        alignment: latest?.alignment ?? analyzingEntry.alignment,
        alignmentNativeText: latest?.alignmentNativeText ?? analyzingEntry.alignmentNativeText,
      };
      setAnalysisEntry(target.key, completed);
      return completed;
    }

    const error = workspace.getItemError?.(itemId) ?? "";
    if (error) {
      const latest = analysesByKeyRef.current[target.key];
      const failed: SubtitleQuickAnalysis = {
        ...analyzingEntry,
        status: "error",
        error,
        alignment: latest?.alignment ?? analyzingEntry.alignment,
        alignmentNativeText: latest?.alignmentNativeText ?? analyzingEntry.alignmentNativeText,
      };
      setAnalysisEntry(target.key, failed);
      return failed;
    }

    return restoreOrClear();
  }, [
    clearLookup,
    maybePrepareAlignment,
    openLearningItem,
    removeAnalysisEntry,
    setAnalysisEntry,
    workspace.analyze,
    workspace.getItemError,
    workspace.items,
    workspace.preferences.model,
    workspace.preferences.profileId,
  ]);

  const analyzeSubtitleSentence = useCallback((
    subtitle: Subtitle,
    options?: QuickAnalysisOptions,
  ) => runQuickAnalysis({
    key: subtitleLearningKey(subtitle),
    anchorSubtitleId: subtitle.id,
    sourceText: subtitle.text.trim(),
    taskType: options?.taskType ?? "sentence_analysis",
    collect: () => workspace.collectSubtitle(subtitle),
    force: options?.force,
    openPopover: options?.openPopover,
    nativeText: options?.nativeText,
  }), [runQuickAnalysis, workspace.collectSubtitle]);

  const collectSubtitleSelection = useCallback((selection: Subtitle[]) => {
    const ids = subtitleIds(selection);
    return workspace.collectSubtitles(selection, ids, { mergeFragments: true });
  }, [workspace.collectSubtitles]);

  const openSubtitleSelectionLearning = useCallback(async (selection: Subtitle[]) => {
    const item = await collectSubtitleSelection(selection);
    if (!item) return null;
    openLearningItem(item.id, item);
    return item;
  }, [collectSubtitleSelection, openLearningItem]);

  const analyzeSubtitleSelection = useCallback((
    selection: Subtitle[],
    anchorSubtitleId: number | null,
    options?: { taskType?: LearningTaskType; force?: boolean; openPopover?: boolean },
  ) => {
    const ids = subtitleIds(selection);
    return runQuickAnalysis({
      key: subtitleSelectionLearningKey(ids),
      anchorSubtitleId,
      sourceText: combineSubtitleText(selection),
      taskType: options?.taskType ?? "sentence_analysis",
      collect: () => workspace.collectSubtitles(selection, ids, { mergeFragments: true }),
      force: options?.force,
      openPopover: options?.openPopover,
    });
  }, [runQuickAnalysis, workspace.collectSubtitles]);

  const reanalyzeQuickAnalysis = useCallback((
    key: string,
    taskType?: LearningTaskType,
  ) => {
    const entry = analysesByKeyRef.current[key];
    if (!entry || entry.itemId === null) return Promise.resolve(null);
    return runQuickAnalysis({
      key: entry.key,
      anchorSubtitleId: entry.anchorSubtitleId,
      sourceText: entry.sourceText,
      taskType: taskType ?? entry.taskType,
      itemId: entry.itemId,
      force: true,
      nativeText: entry.alignmentNativeText,
    });
  }, [runQuickAnalysis]);

  const cancelQuickAnalysis = useCallback((key: string) => {
    requestSeqRef.current[key] = (requestSeqRef.current[key] ?? 0) + 1;
    const entry = analysesByKeyRef.current[key];
    if (!entry) return;
    if (entry.itemId !== null) {
      workspace.cancelAnalysis(entry.itemId);
    }
    if (entry.analysis) {
      setAnalysisEntry(key, {
        ...entry,
        status: "completed",
        taskType: entry.analysis.task_type,
        error: "",
      });
      return;
    }
    removeAnalysisEntry(key);
    setOpenAnalysisKey((current) => (current === key ? null : current));
  }, [removeAnalysisEntry, setAnalysisEntry, workspace.cancelAnalysis]);

  const openQuickAnalysis = useCallback((key: string) => {
    clearLookup();
    setOpenAnalysisKey(key);
  }, [clearLookup]);

  const closeQuickAnalysis = useCallback(() => {
    setOpenAnalysisKey(null);
  }, []);

  const dismissQuickAnalysis = useCallback((key: string) => {
    requestSeqRef.current[key] = (requestSeqRef.current[key] ?? 0) + 1;
    const entry = analysesByKeyRef.current[key];
    if (entry?.status === "analyzing" && entry.itemId !== null) {
      workspace.cancelAnalysis(entry.itemId);
    }
    removeAnalysisEntry(key);
    setOpenAnalysisKey((current) => (current === key ? null : current));
  }, [removeAnalysisEntry, workspace.cancelAnalysis]);

  const isSubtitleLearningBusy = useCallback(
    (subtitle: Subtitle) => workspace.isCollecting(subtitleLearningKey(subtitle)),
    [workspace.isCollecting],
  );
  const isSubtitleLearningCaptured = useCallback(
    (subtitle: Subtitle) => workspace.isCaptured(subtitleLearningKey(subtitle)),
    [workspace.isCaptured],
  );
  const isSubtitleSelectionLearningBusy = useCallback(
    (selection: Subtitle[]) => workspace.isCollecting(
      subtitleSelectionLearningKey(subtitleIds(selection)),
    ),
    [workspace.isCollecting],
  );
  const isSubtitleSelectionLearningCaptured = useCallback(
    (selection: Subtitle[]) => workspace.isCaptured(
      subtitleSelectionLearningKey(subtitleIds(selection)),
    ),
    [workspace.isCaptured],
  );

  return {
    quickAnalyses: analysesByKey,
    openQuickAnalysisKey: openAnalysisKey,
    analyzeSubtitleSelection,
    analyzeSubtitleSentence,
    reanalyzeQuickAnalysis,
    cancelQuickAnalysis,
    openQuickAnalysis,
    closeQuickAnalysis,
    dismissQuickAnalysis,
    collectSubtitleSelection,
    isSubtitleLearningBusy,
    isSubtitleLearningCaptured,
    isSubtitleSelectionLearningBusy,
    isSubtitleSelectionLearningCaptured,
    openLearningItem,
    openLearningPage,
    openSubtitleLearning,
    openSubtitleSelectionLearning,
  };
}

function subtitleIds(subtitles: Subtitle[]): number[] {
  return subtitles.flatMap((subtitle) => subtitle.id === null ? [] : [subtitle.id]);
}
