import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { learningApi } from "../api";
import { localizedError } from "../../shared/app-utils";
import { cardBlockLabels } from "../analysis-format";
import {
  LEARNING_PAGE_SIZE,
  learningItemMatchesStatus,
  learningItemToSummary,
  mergeLearningItemPages,
  normalizeLearningCardDraft,
} from "../learning";
import {
  clearAllStreamingLearningAnalyses,
  clearStreamingLearningAnalysis,
  setStreamingLearningAnalysis,
  updateStreamingLearningAnalysisPartial,
  updateStreamingLearningAnalysisStage,
} from "../learning-store-core";
import type {
  CardTemplateLayout,
  CustomCardBlock,
  FillBlankGenerateInput,
  FillBlankSectionLabels,
  FillBlankSpan,
  LearningAnalysisInput,
  LearningCardDraft,
  LearningCardType,
  LearningItem,
  LearningItemKind,
  LearningItemPatchInput,
  LearningItemStatus,
  LearningItemSummary,
  LearningTranslateInput,
} from "../types";

export type LearningStatusFilter = LearningItemStatus | "all";
export type LearningKindFilter = LearningItemKind | "all";
export type LearningBusyAction = "save" | "analysis" | "translate" | "draft" | "export" | "status" | "delete";

const MAX_LOADED_LEARNING_ITEMS = 500;
const MAX_CACHED_LEARNING_DETAILS = 64;

export function useLearningInbox(active: boolean, enabled = active) {
  const { t } = useTranslation();
  const [items, setItems] = useState<LearningItemSummary[]>([]);
  const [statusFilter, setStatusFilterState] = useState<LearningStatusFilter>("all");
  const [kindFilter, setKindFilterState] = useState<LearningKindFilter>("all");
  const [searchQuery, setSearchQuery] = useState("");
  const [debouncedQuery, setDebouncedQuery] = useState("");
  const [selectedId, setSelectedId] = useState<number | null>(null);
  const [selectedItem, setSelectedItem] = useState<LearningItem | null>(null);
  const [detailLoading, setDetailLoading] = useState(false);
  const [detailError, setDetailError] = useState("");
  const [detailReloadToken, setDetailReloadToken] = useState(0);
  const [loading, setLoading] = useState(false);
  const [loadingMore, setLoadingMore] = useState(false);
  const [hasMore, setHasMore] = useState(false);
  const [error, setError] = useState("");
  const [itemErrors, setItemErrors] = useState<Record<number, string>>({});
  const [busyByItem, setBusyByItem] = useState<Record<number, LearningBusyAction | undefined>>({});
  const itemBusyRef = useRef(new Map<number, LearningBusyAction>());
  const analysisControllersRef = useRef(new Map<number, AbortController>());
  const detailCacheRef = useRef(new Map<number, LearningItem>());
  const detailControllerRef = useRef<AbortController | null>(null);
  const detailRequestRef = useRef(0);
  const selectedIdRef = useRef(selectedId);
  selectedIdRef.current = selectedId;
  const itemErrorsRef = useRef(itemErrors);
  itemErrorsRef.current = itemErrors;
  const itemsRef = useRef(items);
  itemsRef.current = items;
  const listRequestRef = useRef(0);
  const pageCursorRef = useRef<number | undefined>(undefined);
  const statusFilterRef = useRef(statusFilter);
  const kindFilterRef = useRef(kindFilter);
  const prevDebouncedQueryRef = useRef(debouncedQuery);
  const activeRef = useRef(active);
  activeRef.current = active;
  const wasActiveRef = useRef(active);
  const wasEnabledRef = useRef(enabled);
  const loadedForFilterRef = useRef(false);

  const cacheDetail = useCallback((item: LearningItem) => {
    const cache = detailCacheRef.current;
    cache.delete(item.id);
    cache.set(item.id, item);
    if (cache.size > MAX_CACHED_LEARNING_DETAILS) {
      const oldestId = cache.keys().next().value;
      if (oldestId !== undefined) cache.delete(oldestId);
    }
  }, []);

  const getCachedDetail = useCallback((itemId: number): LearningItem | undefined => {
    const cache = detailCacheRef.current;
    const cached = cache.get(itemId);
    if (!cached) return undefined;
    cache.delete(itemId);
    cache.set(itemId, cached);
    return cached;
  }, []);

  const setStatusFilter = useCallback((status: LearningStatusFilter) => {
    if (status === statusFilterRef.current) return;
    statusFilterRef.current = status;
    loadedForFilterRef.current = false;
    listRequestRef.current += 1;
    pageCursorRef.current = undefined;
    setStatusFilterState(status);
    setItems([]);
    setHasMore(false);
    setLoading(false);
    setLoadingMore(false);
    setSelectedId(null);
  }, []);

  const setKindFilter = useCallback((kind: LearningKindFilter) => {
    if (kind === kindFilterRef.current) return;
    kindFilterRef.current = kind;
    loadedForFilterRef.current = false;
    listRequestRef.current += 1;
    pageCursorRef.current = undefined;
    setKindFilterState(kind);
    setItems([]);
    setHasMore(false);
    setLoading(false);
    setLoadingMore(false);
    setSelectedId(null);
  }, []);

  useEffect(() => {
    const trimmed = searchQuery.trim();
    if (trimmed === debouncedQuery) return;
    if (!trimmed) {
      setDebouncedQuery("");
      return;
    }
    const timer = globalThis.setTimeout(() => setDebouncedQuery(trimmed), 220);
    return () => globalThis.clearTimeout(timer);
  }, [debouncedQuery, searchQuery]);

  const loadItems = useCallback(async (append = false, reset = false) => {
    const requestId = ++listRequestRef.current;
    if (append) setLoadingMore(true);
    else setLoading(true);
    setError("");
    try {
      const response = await learningApi.learningItems({
        status: statusFilter === "all" ? undefined : statusFilter,
        kind: kindFilter === "all" ? undefined : kindFilter,
        q: debouncedQuery || undefined,
        limit: LEARNING_PAGE_SIZE,
        beforeId: append ? pageCursorRef.current : undefined,
      });
      if (requestId !== listRequestRef.current) return;
      loadedForFilterRef.current = true;
      pageCursorRef.current = response.length
        ? Math.min(...response.map((item) => item.id))
        : undefined;
      const merged = reset
        ? mergeLearningItemPages([], response)
        : mergeLearningItemPages(itemsRef.current, response);
      const reachedCap = merged.length >= MAX_LOADED_LEARNING_ITEMS;
      setItems((current) => {
        const next = reset
          ? mergeLearningItemPages([], response)
          : mergeLearningItemPages(current, response);
        return next.length > MAX_LOADED_LEARNING_ITEMS ? next.slice(0, MAX_LOADED_LEARNING_ITEMS) : next;
      });
      setHasMore(response.length >= LEARNING_PAGE_SIZE && !reachedCap);
    } catch (reason) {
      if (requestId === listRequestRef.current) {
        setError(localizedError(reason, t, "errors.learning.load"));
      }
    } finally {
      if (requestId === listRequestRef.current) {
        setLoading(false);
        setLoadingMore(false);
      }
    }
  }, [debouncedQuery, kindFilter, statusFilter, t]);

  useEffect(() => {
    const queryChanged = debouncedQuery !== prevDebouncedQueryRef.current;
    if (queryChanged) {
      prevDebouncedQueryRef.current = debouncedQuery;
      loadedForFilterRef.current = false;
      listRequestRef.current += 1;
      pageCursorRef.current = undefined;
    }
    if (!enabled) {
      wasActiveRef.current = false;
      if (wasEnabledRef.current) {
        wasEnabledRef.current = false;
        loadedForFilterRef.current = false;
        listRequestRef.current += 1;
        pageCursorRef.current = undefined;
        setItems([]);
        setHasMore(false);
        setLoading(false);
        setLoadingMore(false);
        detailControllerRef.current?.abort();
        detailControllerRef.current = null;
        detailRequestRef.current += 1;
        detailCacheRef.current.clear();
        setSelectedItem(null);
        setDetailLoading(false);
        setDetailError("");
        itemErrorsRef.current = {};
        setItemErrors({});
        for (const controller of analysisControllersRef.current.values()) {
          controller.abort();
        }
        analysisControllersRef.current.clear();
        clearAllStreamingLearningAnalyses();
      }
      return;
    }
    wasEnabledRef.current = true;
    if (!active) {
      if (wasActiveRef.current) {
        wasActiveRef.current = false;
        detailControllerRef.current?.abort();
        detailControllerRef.current = null;
        detailRequestRef.current += 1;
        detailCacheRef.current.clear();
        setSelectedItem(null);
        setDetailLoading(false);
        setDetailError("");
        if (itemsRef.current.length > LEARNING_PAGE_SIZE) {
          const firstPage = itemsRef.current.slice(0, LEARNING_PAGE_SIZE);
          itemsRef.current = firstPage;
          pageCursorRef.current = firstPage.length
            ? Math.min(...firstPage.map((item) => item.id))
            : undefined;
          setItems(firstPage);
          setHasMore(true);
          setLoadingMore(false);
        }
      }
      return;
    }
    wasActiveRef.current = true;
    if (!loadedForFilterRef.current) {
      void loadItems(false, queryChanged);
    }
  }, [active, debouncedQuery, enabled, kindFilter, statusFilter]);

  useEffect(() => {
    detailControllerRef.current?.abort();
    detailControllerRef.current = null;
    const requestId = ++detailRequestRef.current;

    if (!enabled || !active || selectedId === null) {
      setSelectedItem(null);
      setDetailLoading(false);
      setDetailError("");
      return;
    }

    const cached = getCachedDetail(selectedId);
    if (cached) {
      setSelectedItem(cached);
      setDetailLoading(false);
      setDetailError("");
      return;
    }

    const controller = new AbortController();
    detailControllerRef.current = controller;
    setSelectedItem(null);
    setDetailLoading(true);
    setDetailError("");

    void (async () => {
      try {
        const detail = await learningApi.learningItem(selectedId, controller.signal);
        if (
          controller.signal.aborted
          || requestId !== detailRequestRef.current
          || selectedIdRef.current !== selectedId
        ) {
          return;
        }
        cacheDetail(detail);
        setSelectedItem(detail);
        setDetailLoading(false);
        setDetailError("");
        setItems((current) => {
          const summary = learningItemToSummary(detail);
          if (current.some((candidate) => candidate.id === detail.id)) {
            return mergeLearningItemPages(current, [summary]);
          }
          if (
            !learningItemMatchesStatus(detail, statusFilterRef.current)
            || (kindFilterRef.current !== "all" && detail.kind !== kindFilterRef.current)
          ) {
            return current;
          }
          return mergeLearningItemPages(current, [summary]);
        });
      } catch (reason) {
        if (
          controller.signal.aborted
          || requestId !== detailRequestRef.current
          || selectedIdRef.current !== selectedId
          || (reason as { name?: string } | null)?.name === "AbortError"
        ) {
          return;
        }
        setDetailLoading(false);
        setDetailError(localizedError(reason, t, "errors.learning.load"));
      }
    })();

    return () => {
      controller.abort();
      if (detailControllerRef.current === controller) {
        detailControllerRef.current = null;
      }
    };
  }, [active, cacheDetail, detailReloadToken, enabled, getCachedDetail, selectedId, t]);

  useEffect(() => {
    if (!active && items.length === 0) return;
    if (loading || (active && !loadedForFilterRef.current)) return;
    if (selectedId !== null) {
      if (items.some((item) => item.id === selectedId)) return;
      const cached = detailCacheRef.current.get(selectedId);
      if (!cached) return;
      if (
        learningItemMatchesStatus(cached, statusFilterRef.current)
        && (kindFilterRef.current === "all" || cached.kind === kindFilterRef.current)
      ) {
        return;
      }
    }
    setSelectedId(items[0]?.id ?? null);
  }, [active, items, loading, selectedId]);

  useEffect(() => () => {
    listRequestRef.current += 1;
    detailRequestRef.current += 1;
    detailControllerRef.current?.abort();
    detailControllerRef.current = null;
    for (const controller of analysisControllersRef.current.values()) {
      controller.abort();
    }
    analysisControllersRef.current.clear();
  }, []);

  const applyItem = useCallback((item: LearningItem, select = true) => {
    if (activeRef.current || select) {
      cacheDetail(item);
    }
    const summary = learningItemToSummary(item);
    setItems((current) => {
      if (
        !learningItemMatchesStatus(item, statusFilterRef.current)
        || (kindFilterRef.current !== "all" && item.kind !== kindFilterRef.current)
      ) {
        return current.filter((candidate) => candidate.id !== item.id);
      }
      return mergeLearningItemPages(current, [summary]);
    });
    if (select) {
      setSelectedId(item.id);
      if (activeRef.current) setSelectedItem(item);
      setDetailLoading(false);
      setDetailError("");
    } else if (activeRef.current && selectedIdRef.current === item.id) {
      setSelectedItem(item);
      setDetailLoading(false);
      setDetailError("");
    }
    itemErrorsRef.current = removeRecordKey(itemErrorsRef.current, item.id);
    setItemErrors((current) => removeRecordKey(current, item.id));
    return item;
  }, [cacheDetail]);

  const runItemAction = useCallback(async (
    itemId: number,
    action: LearningBusyAction,
    request: () => Promise<LearningItem>,
    fallbackKey: string,
  ): Promise<LearningItem | null> => {
    if (itemBusyRef.current.has(itemId)) return null;
    itemBusyRef.current.set(itemId, action);
    setBusyByItem((current) => ({ ...current, [itemId]: action }));
    itemErrorsRef.current = removeRecordKey(itemErrorsRef.current, itemId);
    setItemErrors((current) => removeRecordKey(current, itemId));
    try {
      return applyItem(await request(), false);
    } catch (reason) {
      if ((reason as { name?: string } | null)?.name === "AbortError") {
        return null;
      }
      const message = localizedError(reason, t, fallbackKey);
      itemErrorsRef.current = { ...itemErrorsRef.current, [itemId]: message };
      setItemErrors((current) => ({
        ...current,
        [itemId]: message,
      }));
      return null;
    } finally {
      itemBusyRef.current.delete(itemId);
      setBusyByItem((current) => removeRecordKey(current, itemId));
    }
  }, [applyItem, t]);

  const patchItem = useCallback((itemId: number, patch: LearningItemPatchInput) => runItemAction(
    itemId,
    "save",
    () => learningApi.updateLearningItem(itemId, patch),
    "errors.learning.save",
  ), [runItemAction]);

  const updateWorkingText = useCallback(
    (itemId: number, workingText: string) => patchItem(itemId, { working_text: workingText }),
    [patchItem],
  );

  const analyze = useCallback((itemId: number, input: LearningAnalysisInput) => {
    if (itemBusyRef.current.has(itemId)) {
      return Promise.resolve(null);
    }
    const controller = new AbortController();
    analysisControllersRef.current.set(itemId, controller);
    setStreamingLearningAnalysis(itemId, {
      stage: "generating",
      partial: {
        task_type: input.task_type,
        summary: "",
        segments: [],
        grammar_points: [],
        uncertainties: [],
        examples: [],
      },
    });
    return runItemAction(
      itemId,
      "analysis",
      () => learningApi.analyzeLearningItemStream(
        itemId,
        input,
        {
          onStage: (stage) => {
            if (controller.signal.aborted) return;
            updateStreamingLearningAnalysisStage(itemId, stage);
          },
          onPartial: (partial) => {
            if (controller.signal.aborted) return;
            updateStreamingLearningAnalysisPartial(itemId, partial);
          },
        },
        controller.signal,
      ),
      "errors.learning.analysis",
    ).finally(() => {
      if (analysisControllersRef.current.get(itemId) === controller) {
        analysisControllersRef.current.delete(itemId);
        clearStreamingLearningAnalysis(itemId);
      }
    });
  }, [runItemAction]);

  const cancelAnalysis = useCallback((itemId: number) => {
    const controller = analysisControllersRef.current.get(itemId);
    if (!controller) return;
    analysisControllersRef.current.delete(itemId);
    controller.abort();
    clearStreamingLearningAnalysis(itemId);
  }, []);

  const translateItem = useCallback((
    itemId: number,
    input: LearningTranslateInput,
  ) => runItemAction(
    itemId,
    "translate",
    () => learningApi.translateLearningItem(itemId, input),
    "errors.translation.failed",
  ), [runItemAction]);

  const generateDraft = useCallback((
    itemId: number,
    cardType: LearningCardType,
    options?: {
      templateId?: string | null;
      layout?: CardTemplateLayout;
      customCardBlocks?: readonly CustomCardBlock[];
      fillBlankSpans?: FillBlankSpan[];
      includeNativeOnFront?: boolean;
      fillBlankLabels?: FillBlankSectionLabels;
    },
  ) => runItemAction(
    itemId,
    "draft",
    () => learningApi.generateLearningDraft(itemId, {
      card_type: cardType,
      ...(options?.templateId ? { template_id: options.templateId } : {}),
      ...(options?.layout ? {
        layout: options.layout,
        block_labels: cardBlockLabels(t, options.customCardBlocks),
      } : {}),
      ...(options?.fillBlankSpans ? { fill_blank_spans: options.fillBlankSpans } : {}),
      ...(options?.includeNativeOnFront !== undefined
        ? { include_native_on_front: options.includeNativeOnFront }
        : {}),
      ...(options?.fillBlankLabels ? { fill_blank_labels: options.fillBlankLabels } : {}),
      ...(cardType === "word_for_word_breakdown" ? {
        section_labels: {
          sentence_and_translation: t("learning.card.sections.sentenceAndTranslation"),
          word_breakdown: t("learning.card.sections.wordBreakdown"),
          grammar_suffix_notes: t("learning.card.sections.grammarSuffixNotes"),
        },
      } : {}),
    }),
    "errors.learning.draft",
  ), [runItemAction, t]);

  const generateFillBlank = useCallback((
    itemId: number,
    input: FillBlankGenerateInput,
  ) => runItemAction(
    itemId,
    "draft",
    () => learningApi.generateFillBlankDraft(itemId, input),
    "errors.learning.draft",
  ), [runItemAction]);

  const saveDraft = useCallback((itemId: number, draft: LearningCardDraft) => runItemAction(
    itemId,
    "save",
    () => learningApi.updateLearningItem(itemId, { draft: normalizeLearningCardDraft(draft) }),
    "errors.learning.saveDraft",
  ), [runItemAction]);

  const exportItem = useCallback((itemId: number) => runItemAction(
    itemId,
    "export",
    () => learningApi.exportLearningItem(itemId, {
      labels: {
        definition: t("anki.card.definition"),
        context: t("anki.card.context"),
      },
    }),
    "errors.learning.export",
  ), [runItemAction, t]);

  const archiveItem = useCallback((itemId: number) => runItemAction(
    itemId,
    "status",
    () => learningApi.archiveLearningItem(itemId),
    "errors.learning.status",
  ), [runItemAction]);

  const restoreItem = useCallback((itemId: number) => runItemAction(
    itemId,
    "status",
    () => learningApi.restoreLearningItem(itemId),
    "errors.learning.status",
  ), [runItemAction]);

  const deleteItem = useCallback(async (itemId: number) => {
    if (itemBusyRef.current.has(itemId)) return { deleted: false, item: null };
    itemBusyRef.current.set(itemId, "delete");
    setBusyByItem((current) => ({ ...current, [itemId]: "delete" }));
    setItemErrors((current) => removeRecordKey(current, itemId));
    const item = detailCacheRef.current.get(itemId) ?? null;
    try {
      await learningApi.deleteLearningItem(itemId);
      detailCacheRef.current.delete(itemId);
      setItems((current) => current.filter((candidate) => candidate.id !== itemId));
      setSelectedId((current) => current === itemId ? null : current);
      if (selectedIdRef.current === itemId) {
        setSelectedItem(null);
        setDetailLoading(false);
        setDetailError("");
      }
      return { deleted: true, item };
    } catch (reason) {
      setItemErrors((current) => ({
        ...current,
        [itemId]: localizedError(reason, t, "errors.learning.delete"),
      }));
      return { deleted: false, item };
    } finally {
      itemBusyRef.current.delete(itemId);
      setBusyByItem((current) => removeRecordKey(current, itemId));
    }
  }, [t]);

  const reload = useCallback(() => {
    detailCacheRef.current.clear();
    setDetailReloadToken((token) => token + 1);
    return loadItems(false, true);
  }, [loadItems]);
  const retrySelectedItem = useCallback(() => {
    if (selectedIdRef.current !== null) {
      detailCacheRef.current.delete(selectedIdRef.current);
    }
    setDetailReloadToken((token) => token + 1);
  }, []);
  const loadMore = useCallback(() => loadItems(true), [loadItems]);
  const clearError = useCallback(() => setError(""), []);
  const getItemError = useCallback((itemId: number) => itemErrorsRef.current[itemId] ?? "", []);
  const isItemBusy = useCallback((itemId: number) => itemBusyRef.current.has(itemId), []);

  return useMemo(() => ({
    items,
    selectedItem,
    selectedId,
    setSelectedId,
    detailLoading,
    detailError,
    retrySelectedItem,
    statusFilter,
    setStatusFilter,
    kindFilter,
    setKindFilter,
    searchQuery,
    setSearchQuery,
    loading,
    loadingMore,
    hasMore,
    reload,
    loadMore,
    error,
    clearError,
    itemErrors,
    getItemError,
    busyByItem,
    isItemBusy,
    applyItem,
    patchItem,
    updateWorkingText,
    analyze,
    cancelAnalysis,
    translateItem,
    generateDraft,
    generateFillBlank,
    saveDraft,
    exportItem,
    archiveItem,
    restoreItem,
    deleteItem,
  }), [
    analyze,
    applyItem,
    archiveItem,
    busyByItem,
    cancelAnalysis,
    clearError,
    deleteItem,
    detailError,
    detailLoading,
    error,
    exportItem,
    generateDraft,
    generateFillBlank,
    getItemError,
    hasMore,
    isItemBusy,
    itemErrors,
    items,
    kindFilter,
    loadMore,
    loading,
    loadingMore,
    patchItem,
    reload,
    restoreItem,
    retrySelectedItem,
    saveDraft,
    searchQuery,
    selectedId,
    selectedItem,
    setKindFilter,
    setStatusFilter,
    statusFilter,
    translateItem,
    updateWorkingText,
  ]);
}

function removeRecordKey<T>(record: Record<number, T>, key: number): Record<number, T> {
  const next = { ...record };
  delete next[key];
  return next;
}
