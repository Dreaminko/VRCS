import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import type { Page } from "../shared/protocol/lookup";
import { matchingConversationTitles, type ConversationSummary } from "../conversations/conversations";
import { dictionaryApi } from "../dictionary/api";
import type { DictionaryEntry } from "../dictionary/types";
import { learningApi } from "../learning/api";
import type { LearningItemSummary } from "../learning/types";
import type { FeatureSettings } from "../settings/types";
import { subtitlesApi } from "../subtitles/api";
import { mergeSubtitleSearchHits } from "../subtitles/subtitle-search";
import type {
  SubtitleSearchFacets,
  SubtitleSearchFilters,
  SubtitleSearchHit,
  SubtitleSearchPage,
} from "../subtitles/types";
import { matchQuickActions, matchSettingsTargets } from "./settings-index";
import type {
  GlobalSearchAsyncDomain,
  GlobalSearchDatePreset,
  GlobalSearchOpenOptions,
  GlobalSearchSubtitleFilters,
  GlobalSearchTab,
  QuickActionItem,
  SettingsSearchTarget,
} from "./types";
import {
  DEFAULT_SEARCH_DELAY_MS,
  useAsyncSearchDomain,
  type UseAsyncSearchDomainResult,
} from "./useAsyncSearchDomain";
import { useGlobalSearchShortcuts } from "./useGlobalSearchShortcuts";

const SUBTITLE_PAGE_SIZE = 30;
const MAX_SUBTITLE_ITEMS = 300;
const LEARNING_PAGE_SIZE = 30;
const MAX_DICTIONARY_QUERY_CHARS = 40;

const EMPTY_SUBTITLE_HITS: SubtitleSearchHit[] = [];
const EMPTY_LEARNING_ITEMS: LearningItemSummary[] = [];
const EMPTY_DICTIONARY_ENTRIES: DictionaryEntry[] = [];
const EMPTY_CONVERSATIONS: ConversationSummary[] = [];
const EMPTY_SETTINGS_TARGETS: SettingsSearchTarget[] = [];
const EMPTY_QUICK_ACTIONS: QuickActionItem[] = [];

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

function useSubtitleSearchPagination({
  open,
  coreReady,
  query,
  filters,
  hasSubtitleFilter,
  selectedConversationId,
  domain,
}: {
  open: boolean;
  coreReady: boolean;
  query: string;
  filters: GlobalSearchSubtitleFilters;
  hasSubtitleFilter: boolean;
  selectedConversationId: string | undefined;
  domain: Pick<UseAsyncSearchDomainResult<SubtitleSearchHit>, "items" | "loading" | "setItems" | "beginExternalRequest">;
}) {
  const [hasMore, setHasMore] = useState(false);
  const [loadingMore, setLoadingMore] = useState(false);
  const [loadMoreFailed, setLoadMoreFailed] = useState(false);

  const resetPagination = useCallback(() => {
    setHasMore(false);
    setLoadingMore(false);
    setLoadMoreFailed(false);
  }, []);

  const clearLoadMoreState = useCallback(() => {
    setLoadingMore(false);
    setLoadMoreFailed(false);
  }, []);

  const loadMoreSubtitles = useCallback(async () => {
    const trimmedQuery = query.trim();
    if (!open || !coreReady || domain.loading || loadingMore || !hasMore) return;
    if (!trimmedQuery && !hasSubtitleFilter) return;

    const request = domain.beginExternalRequest();
    setLoadingMore(true);
    setLoadMoreFailed(false);

    try {
      const apiFilters = buildApiSubtitleFilters(filters, selectedConversationId);
      const result = await subtitlesApi.search(trimmedQuery, {
        limit: SUBTITLE_PAGE_SIZE,
        offset: domain.items.length,
        filters: apiFilters,
        signal: request.signal,
      });
      if (!request.isCurrent()) return;
      domain.setItems((current) => {
        const merged = mergeSubtitleSearchHits(current, result.items);
        return merged.length > MAX_SUBTITLE_ITEMS ? merged.slice(0, MAX_SUBTITLE_ITEMS) : merged;
      });
      setHasMore(
        result.has_more && domain.items.length + result.items.length < MAX_SUBTITLE_ITEMS,
      );
      setLoadMoreFailed(false);
    } catch {
      if (request.isCurrent()) {
        setLoadMoreFailed(true);
      }
    } finally {
      if (request.isCurrent()) {
        request.release();
        setLoadingMore(false);
      }
    }
  }, [
    coreReady,
    domain,
    filters,
    hasMore,
    hasSubtitleFilter,
    loadingMore,
    open,
    query,
    selectedConversationId,
  ]);

  return {
    hasMore,
    setHasMore,
    loadingMore,
    loadMoreFailed,
    resetPagination,
    clearLoadMoreState,
    loadMoreSubtitles,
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
  initialOpenOptions,
}: {
  enabled: boolean;
  coreReady: boolean;
  page: Page;
  learningAvailable: boolean;
  conversations: ConversationSummary[];
  selectedConversationId?: string;
  features?: FeatureSettings;
  initialOpenOptions?: GlobalSearchOpenOptions | null;
}) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(() => Boolean(initialOpenOptions));
  const [tab, setTab] = useState<GlobalSearchTab>(() => {
    const requested = initialOpenOptions?.tab;
    if (!requested) return "all";
    return !learningAvailable && (requested === "learning" || requested === "dictionary")
      ? "all"
      : requested;
  });
  const [query, setQuery] = useState(() => initialOpenOptions?.query ?? "");
  const [filters, setFilters] = useState<GlobalSearchSubtitleFilters>(() => {
    if (initialOpenOptions?.speakerId !== undefined) {
      return {
        ...DEFAULT_FILTERS,
        currentConversationOnly: initialOpenOptions.currentConversationOnly ?? false,
        speakerId: initialOpenOptions.speakerId,
      };
    }
    if (initialOpenOptions?.currentConversationOnly !== undefined) {
      return {
        ...DEFAULT_FILTERS,
        currentConversationOnly: initialOpenOptions.currentConversationOnly,
      };
    }
    return DEFAULT_FILTERS;
  });
  const [filtersOpen, setFiltersOpen] = useState(() => Boolean(initialOpenOptions?.filtersOpen));
  const [facets, setFacets] = useState<SubtitleSearchFacets>({ speakers: [], languages: [] });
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

  const trimmedQuery = query.trim();
  const canSubtitles = open && coreReady
    && (Boolean(trimmedQuery) || hasSubtitleFilter);
  const canLearning = open && coreReady && learningAvailable
    && Boolean(trimmedQuery);
  const canDictionary = open && coreReady && learningAvailable
    && Boolean(trimmedQuery)
    && trimmedQuery.length <= MAX_DICTIONARY_QUERY_CHARS
    && (effectiveTab === "dictionary" || !hasSubtitleFilter);

  const subtitleScopeKey = useMemo(() => (
    canSubtitles
      ? JSON.stringify([trimmedQuery, filters, filters.currentConversationOnly ? selectedConversationId : undefined])
      : null
  ), [canSubtitles, filters, selectedConversationId, trimmedQuery]);
  const learningScopeKey = canLearning ? trimmedQuery : null;
  const dictionaryScopeKey = canDictionary ? trimmedQuery : null;

  const paginationHandlersRef = useRef<{
    onSuccess: (result: SubtitleSearchPage) => void;
    onReset: () => void;
    onClearLoadMore: () => void;
  }>({
    onSuccess: () => undefined,
    onReset: () => undefined,
    onClearLoadMore: () => undefined,
  });

  const subtitlesDomain = useAsyncSearchDomain<SubtitleSearchHit, SubtitleSearchPage>({
    enabled: canSubtitles,
    active: effectiveTab === "all" || effectiveTab === "subtitles",
    scopeKey: subtitleScopeKey,
    emptyItems: EMPTY_SUBTITLE_HITS,
    delayMs: DEFAULT_SEARCH_DELAY_MS,
    fetcher: (signal) => {
      const apiFilters = buildApiSubtitleFilters(filters, selectedConversationId);
      return subtitlesApi.search(trimmedQuery, {
        limit: SUBTITLE_PAGE_SIZE,
        filters: apiFilters,
        signal,
      });
    },
    selectItems: (result) => result.items,
    onSuccess: (result) => paginationHandlersRef.current.onSuccess(result),
    onReset: () => paginationHandlersRef.current.onReset(),
    onScopeChange: () => paginationHandlersRef.current.onClearLoadMore(),
    onBeforeFetch: () => paginationHandlersRef.current.onClearLoadMore(),
  });

  const subtitlePagination = useSubtitleSearchPagination({
    open,
    coreReady,
    query,
    filters,
    hasSubtitleFilter,
    selectedConversationId,
    domain: subtitlesDomain,
  });

  paginationHandlersRef.current = {
    onSuccess: (result) => subtitlePagination.setHasMore(result.has_more),
    onReset: subtitlePagination.resetPagination,
    onClearLoadMore: subtitlePagination.clearLoadMoreState,
  };

  const learningDomain = useAsyncSearchDomain<LearningItemSummary>({
    enabled: canLearning,
    active: effectiveTab === "all" || effectiveTab === "learning",
    scopeKey: learningScopeKey,
    emptyItems: EMPTY_LEARNING_ITEMS,
    delayMs: DEFAULT_SEARCH_DELAY_MS,
    fetcher: (signal) => learningApi.learningItems({
      q: trimmedQuery,
      limit: LEARNING_PAGE_SIZE,
      signal,
    }),
  });

  const dictionaryDomain = useAsyncSearchDomain<DictionaryEntry>({
    enabled: canDictionary,
    active: effectiveTab === "all" || effectiveTab === "dictionary",
    scopeKey: dictionaryScopeKey,
    emptyItems: EMPTY_DICTIONARY_ENTRIES,
    delayMs: DEFAULT_SEARCH_DELAY_MS,
    fetcher: (signal) => dictionaryApi.lookup(trimmedQuery, signal),
  });

  const cancelRequests = useCallback(() => {
    subtitlesDomain.cancel();
    learningDomain.cancel();
    dictionaryDomain.cancel();
  }, [dictionaryDomain.cancel, learningDomain.cancel, subtitlesDomain.cancel]);

  const retryDomain = useCallback((domain: GlobalSearchAsyncDomain) => {
    if (domain === "subtitles") {
      subtitlesDomain.retry();
      return;
    }
    if (domain === "learning") {
      learningDomain.retry();
      return;
    }
    dictionaryDomain.retry();
  }, [dictionaryDomain.retry, learningDomain.retry, subtitlesDomain.retry]);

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

  useGlobalSearchShortcuts({
    enabled,
    open,
    page,
    learningAvailable,
    selectedConversationId,
    openSearch,
    closeSearch,
  });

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

  const conversationResults = useMemo(
    () => (open && hasQuery ? matchingConversationTitles(conversations, query) : EMPTY_CONVERSATIONS),
    [conversations, hasQuery, open, query],
  );
  const needSettingsMatch = open && (hasQuery || effectiveTab === "settings");
  const settingsResults = useMemo(
    () => (needSettingsMatch ? matchSettingsTargets(query, features, t) : EMPTY_SETTINGS_TARGETS),
    [features, needSettingsMatch, query, t],
  );
  const quickActionResults = useMemo(
    () => (needSettingsMatch ? matchQuickActions(query, t) : EMPTY_QUICK_ACTIONS),
    [needSettingsMatch, query, t],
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
    subtitleItems: subtitlesDomain.items,
    subtitleHasMore: subtitlePagination.hasMore,
    subtitlePending: subtitlesDomain.pending,
    subtitleLoading: subtitlesDomain.loading,
    subtitleLoadingMore: subtitlePagination.loadingMore,
    subtitleFailed: subtitlesDomain.failed,
    subtitleLoadMoreFailed: subtitlePagination.loadMoreFailed,
    loadMoreSubtitles: subtitlePagination.loadMoreSubtitles,
    retryDomain,
    conversationResults,
    learningItems: learningDomain.items,
    learningPending: learningDomain.pending,
    learningLoading: learningDomain.loading,
    learningFailed: learningDomain.failed,
    dictionaryItems: dictionaryDomain.items,
    dictionaryPending: dictionaryDomain.pending,
    dictionaryLoading: dictionaryDomain.loading,
    dictionaryFailed: dictionaryDomain.failed,
    settingsResults,
    quickActionResults,
  };
}

export type GlobalSearchController = ReturnType<typeof useGlobalSearch>;
