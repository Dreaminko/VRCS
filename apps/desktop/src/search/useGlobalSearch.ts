import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import type { Page } from "../app/app-types";
import { matchingConversationTitles, type ConversationSummary } from "../conversations/conversations";
import { dictionaryApi } from "../dictionary/api";
import type { DictionaryEntry } from "../dictionary/types";
import { learningApi } from "../learning/api";
import type { LearningItem } from "../learning/types";
import type { FeatureSettings } from "../settings/types";
import { subtitlesApi } from "../subtitles/api";
import { mergeSubtitleSearchHits } from "../subtitles/subtitle-search";
import type {
  SubtitleSearchFacets,
  SubtitleSearchFilters,
  SubtitleSearchHit,
} from "../subtitles/types";
import { matchQuickActions, matchSettingsTargets } from "./settings-index";
import type {
  GlobalSearchDatePreset,
  GlobalSearchOpenOptions,
  GlobalSearchSubtitleFilters,
  GlobalSearchTab,
} from "./types";

const SEARCH_DELAY_MS = 200;
const SUBTITLE_PAGE_SIZE = 30;
const MAX_SUBTITLE_ITEMS = 300;
const LEARNING_PAGE_SIZE = 30;
const MAX_DICTIONARY_QUERY_CHARS = 40;

const DEFAULT_FILTERS: GlobalSearchSubtitleFilters = {
  currentConversationOnly: false,
  source: "",
  language: "",
  matchIn: "all",
  speakerId: "",
  datePreset: "all",
  sort: "relevance",
};

function datePresetToIso(preset: GlobalSearchDatePreset): string | undefined {
  if (preset === "all") return undefined;
  const now = new Date();
  if (preset === "today") {
    now.setHours(0, 0, 0, 0);
    return now.toISOString();
  }
  const days = preset === "week" ? 7 : 30;
  return new Date(now.getTime() - days * 86_400_000).toISOString();
}

export function countActiveFilters(
  filters: GlobalSearchSubtitleFilters,
  hasSelectedConversation: boolean,
): number {
  let count = 0;
  if (filters.currentConversationOnly && hasSelectedConversation) count += 1;
  if (filters.source) count += 1;
  if (filters.language) count += 1;
  if (filters.matchIn !== "all") count += 1;
  if (filters.speakerId) count += 1;
  if (filters.datePreset !== "all") count += 1;
  if (filters.sort !== "relevance") count += 1;
  return count;
}

export function buildApiSubtitleFilters(
  filters: GlobalSearchSubtitleFilters,
  selectedConversationId: string | undefined,
): SubtitleSearchFilters {
  return {
    conversationId: filters.currentConversationOnly ? selectedConversationId : undefined,
    sources: filters.source ? [filters.source] : undefined,
    language: filters.language || undefined,
    matchIn: filters.matchIn,
    speakerId: filters.speakerId || undefined,
    from: datePresetToIso(filters.datePreset),
    sort: filters.sort,
  };
}

export function useGlobalSearch({
  enabled,
  coreReady,
  page,
  learningAvailable,
  conversations,
  selectedConversationId,
  features,
}: {
  enabled: boolean;
  coreReady: boolean;
  page: Page;
  learningAvailable: boolean;
  conversations: ConversationSummary[];
  selectedConversationId?: string;
  features?: FeatureSettings;
}) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const [tab, setTab] = useState<GlobalSearchTab>("all");
  const [query, setQuery] = useState("");
  const [filters, setFilters] = useState<GlobalSearchSubtitleFilters>(DEFAULT_FILTERS);
  const [filtersOpen, setFiltersOpen] = useState(false);

  const [facets, setFacets] = useState<SubtitleSearchFacets>({ speakers: [], languages: [] });
  const [subtitleItems, setSubtitleItems] = useState<SubtitleSearchHit[]>([]);
  const [subtitleHasMore, setSubtitleHasMore] = useState(false);
  const [subtitleLoading, setSubtitleLoading] = useState(false);
  const [subtitleLoadingMore, setSubtitleLoadingMore] = useState(false);
  const [subtitleFailed, setSubtitleFailed] = useState(false);

  const [learningItems, setLearningItems] = useState<LearningItem[]>([]);
  const [learningLoading, setLearningLoading] = useState(false);
  const [learningFailed, setLearningFailed] = useState(false);

  const [dictionaryItems, setDictionaryItems] = useState<DictionaryEntry[]>([]);
  const [dictionaryLoading, setDictionaryLoading] = useState(false);
  const [dictionaryFailed, setDictionaryFailed] = useState(false);

  const requestVersionRef = useRef(0);
  const controllerRef = useRef<AbortController | null>(null);
  const inputRef = useRef<HTMLInputElement>(null);

  const effectiveTab: GlobalSearchTab = !learningAvailable && (tab === "learning" || tab === "dictionary")
    ? "all"
    : tab;

  const activeFilterCount = countActiveFilters(filters, Boolean(selectedConversationId));
  const hasQuery = query.trim().length > 0;
  const hasSubtitleFilter = useMemo(() => (
    (filters.currentConversationOnly && Boolean(selectedConversationId))
    || Boolean(filters.source)
    || Boolean(filters.language)
    || Boolean(filters.speakerId)
    || filters.datePreset !== "all"
  ), [filters, selectedConversationId]);

  const cancelRequests = useCallback(() => {
    controllerRef.current?.abort();
    controllerRef.current = null;
  }, []);

  const openSearch = useCallback((options?: GlobalSearchOpenOptions) => {
    if (options?.tab) {
      setTab(
        !learningAvailable && (options.tab === "learning" || options.tab === "dictionary")
          ? "all"
          : options.tab,
      );
    }
    if (options?.speakerId !== undefined) {
      setFilters({
        ...DEFAULT_FILTERS,
        currentConversationOnly: options.currentConversationOnly ?? false,
        speakerId: options.speakerId,
      });
    } else if (options?.currentConversationOnly !== undefined) {
      setFilters((current) => ({
        ...current,
        currentConversationOnly: options.currentConversationOnly!,
      }));
    }
    if (options?.filtersOpen !== undefined) setFiltersOpen(options.filtersOpen);
    if (options?.query !== undefined) setQuery(options.query);
    setOpen(true);
    window.requestAnimationFrame(() => {
      inputRef.current?.focus();
    });
  }, [learningAvailable]);

  const closeSearch = useCallback((blurInput = true) => {
    cancelRequests();
    setOpen(false);
    if (blurInput && document.activeElement === inputRef.current) {
      inputRef.current?.blur();
    }
  }, [cancelRequests]);

  const resetFilters = useCallback(() => {
    setFilters(DEFAULT_FILTERS);
  }, []);

  // Global keyboard shortcuts: Ctrl/Cmd+K for global search, Ctrl/Cmd+F for contextual tab.
  useEffect(() => {
    if (!enabled) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (!(event.ctrlKey || event.metaKey) || event.altKey) return;
      const key = event.key.toLocaleLowerCase();
      if (key === "k") {
        event.preventDefault();
        if (open) closeSearch(true);
        else openSearch({ tab: "all" });
        return;
      }
      if (key === "f") {
        event.preventDefault();
        if (page === "learning" && learningAvailable) {
          openSearch({ tab: "learning" });
        } else if (page === "settings") {
          openSearch({ tab: "settings" });
        } else {
          openSearch({
            tab: "subtitles",
            currentConversationOnly: Boolean(selectedConversationId),
          });
        }
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [closeSearch, enabled, learningAvailable, open, openSearch, page, selectedConversationId]);

  // Load speaker/language facets lazily when filter bar is opened or active.
  useEffect(() => {
    if (!open || !coreReady || (!filtersOpen && !hasSubtitleFilter)) return;
    const controller = new AbortController();
    const scopedId = filters.currentConversationOnly ? selectedConversationId : undefined;
    void subtitlesApi.searchFacets(scopedId, controller.signal)
      .then((data) => {
        if (!controller.signal.aborted) setFacets(data);
      })
      .catch(() => undefined);
    return () => controller.abort();
  }, [coreReady, filters.currentConversationOnly, filtersOpen, hasSubtitleFilter, open, selectedConversationId]);

  // Execute async domain searches when open & inputs change.
  useEffect(() => {
    cancelRequests();
    requestVersionRef.current += 1;
    const version = requestVersionRef.current;

    const trimmedQuery = query.trim();
    const wantSubtitles = open && coreReady
      && (Boolean(trimmedQuery) || hasSubtitleFilter);
    const wantLearning = open && coreReady && learningAvailable
      && Boolean(trimmedQuery);
    const wantDictionary = open && coreReady && learningAvailable
      && Boolean(trimmedQuery)
      && trimmedQuery.length <= MAX_DICTIONARY_QUERY_CHARS
      && !hasSubtitleFilter;

    if (!wantSubtitles) {
      setSubtitleItems([]);
      setSubtitleHasMore(false);
      setSubtitleLoading(false);
      setSubtitleLoadingMore(false);
      setSubtitleFailed(false);
    }
    if (!wantLearning) {
      setLearningItems([]);
      setLearningLoading(false);
      setLearningFailed(false);
    }
    if (!wantDictionary) {
      setDictionaryItems([]);
      setDictionaryLoading(false);
      setDictionaryFailed(false);
    }

    if (!wantSubtitles && !wantLearning && !wantDictionary) return;

    const timer = window.setTimeout(() => {
      const controller = new AbortController();
      controllerRef.current = controller;

      if (wantSubtitles) {
        setSubtitleLoading(true);
        setSubtitleFailed(false);
        const apiFilters = buildApiSubtitleFilters(filters, selectedConversationId);
        void subtitlesApi.search(trimmedQuery, { limit: SUBTITLE_PAGE_SIZE, filters: apiFilters, signal: controller.signal })
          .then((result) => {
            if (controller.signal.aborted || version !== requestVersionRef.current) return;
            setSubtitleItems(result.items);
            setSubtitleHasMore(result.has_more);
          })
          .catch(() => {
            if (controller.signal.aborted || version !== requestVersionRef.current) return;
            setSubtitleFailed(true);
          })
          .finally(() => {
            if (version === requestVersionRef.current) setSubtitleLoading(false);
          });
      }

      if (wantLearning) {
        setLearningLoading(true);
        setLearningFailed(false);
        void learningApi.learningItems({ q: trimmedQuery, limit: LEARNING_PAGE_SIZE })
          .then((items) => {
            if (controller.signal.aborted || version !== requestVersionRef.current) return;
            setLearningItems(items);
          })
          .catch(() => {
            if (controller.signal.aborted || version !== requestVersionRef.current) return;
            setLearningFailed(true);
          })
          .finally(() => {
            if (version === requestVersionRef.current) setLearningLoading(false);
          });
      }

      if (wantDictionary) {
        setDictionaryLoading(true);
        setDictionaryFailed(false);
        void dictionaryApi.lookup(trimmedQuery, controller.signal)
          .then((entries) => {
            if (controller.signal.aborted || version !== requestVersionRef.current) return;
            setDictionaryItems(entries);
          })
          .catch(() => {
            if (controller.signal.aborted || version !== requestVersionRef.current) return;
            setDictionaryFailed(true);
          })
          .finally(() => {
            if (version === requestVersionRef.current) setDictionaryLoading(false);
          });
      }
    }, SEARCH_DELAY_MS);

    return () => window.clearTimeout(timer);
  }, [
    cancelRequests,
    coreReady,
    filters,
    hasSubtitleFilter,
    learningAvailable,
    open,
    query,
    selectedConversationId,
  ]);

  const loadMoreSubtitles = useCallback(async () => {
    const trimmedQuery = query.trim();
    if (!open || !coreReady || subtitleLoading || subtitleLoadingMore || !subtitleHasMore) return;
    if (!trimmedQuery && !hasSubtitleFilter) return;
    const version = requestVersionRef.current;
    const controller = new AbortController();
    controllerRef.current = controller;
    setSubtitleLoadingMore(true);
    try {
      const apiFilters = buildApiSubtitleFilters(filters, selectedConversationId);
      const result = await subtitlesApi.search(trimmedQuery, {
        limit: SUBTITLE_PAGE_SIZE,
        offset: subtitleItems.length,
        filters: apiFilters,
        signal: controller.signal,
      });
      if (controller.signal.aborted || version !== requestVersionRef.current) return;
      setSubtitleItems((current) => {
        const merged = mergeSubtitleSearchHits(current, result.items);
        return merged.length > MAX_SUBTITLE_ITEMS ? merged.slice(0, MAX_SUBTITLE_ITEMS) : merged;
      });
      setSubtitleHasMore(
        result.has_more && subtitleItems.length + result.items.length < MAX_SUBTITLE_ITEMS,
      );
      setSubtitleFailed(false);
    } catch {
      if (!controller.signal.aborted && version === requestVersionRef.current) {
        setSubtitleFailed(true);
      }
    } finally {
      if (version === requestVersionRef.current) setSubtitleLoadingMore(false);
    }
  }, [
    coreReady,
    filters,
    hasSubtitleFilter,
    open,
    query,
    selectedConversationId,
    subtitleHasMore,
    subtitleItems.length,
    subtitleLoading,
    subtitleLoadingMore,
  ]);

  useEffect(() => cancelRequests, [cancelRequests]);

  const conversationResults = useMemo(
    () => (hasQuery ? matchingConversationTitles(conversations, query) : []),
    [conversations, hasQuery, query],
  );
  const settingsResults = useMemo(
    () => matchSettingsTargets(query, features, t),
    [features, query, t],
  );
  const quickActionResults = useMemo(
    () => matchQuickActions(query, t),
    [query, t],
  );

  return {
    open,
    inputRef,
    openSearch,
    closeSearch,
    tab: effectiveTab,
    setTab,
    query,
    setQuery,
    hasQuery,
    filters,
    setFilters,
    filtersOpen,
    setFiltersOpen,
    activeFilterCount,
    hasSubtitleFilter,
    resetFilters,
    facets,
    subtitleItems,
    subtitleHasMore,
    subtitleLoading,
    subtitleLoadingMore,
    subtitleFailed,
    loadMoreSubtitles,
    conversationResults,
    learningItems,
    learningLoading,
    learningFailed,
    dictionaryItems,
    dictionaryLoading,
    dictionaryFailed,
    settingsResults,
    quickActionResults,
  };
}

export type GlobalSearchController = ReturnType<typeof useGlobalSearch>;
