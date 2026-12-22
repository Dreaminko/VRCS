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

const SEARCH_DELAY_MS = 200;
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
  const [subtitleItems, setSubtitleItems] = useState<SubtitleSearchHit[]>([]);
  const [subtitleHasMore, setSubtitleHasMore] = useState(false);
  const [subtitleSettledKey, setSubtitleSettledKey] = useState<string | null>(null);
  const [subtitleLoading, setSubtitleLoading] = useState(false);
  const [subtitleLoadingMore, setSubtitleLoadingMore] = useState(false);
  const [subtitleFailed, setSubtitleFailed] = useState(false);
  const [subtitleLoadMoreFailed, setSubtitleLoadMoreFailed] = useState(false);

  const [learningItems, setLearningItems] = useState<LearningItemSummary[]>([]);
  const [learningSettledKey, setLearningSettledKey] = useState<string | null>(null);
  const [learningLoading, setLearningLoading] = useState(false);
  const [learningFailed, setLearningFailed] = useState(false);

  const [dictionaryItems, setDictionaryItems] = useState<DictionaryEntry[]>([]);
  const [dictionarySettledKey, setDictionarySettledKey] = useState<string | null>(null);
  const [dictionaryLoading, setDictionaryLoading] = useState(false);
  const [dictionaryFailed, setDictionaryFailed] = useState(false);

  const requestVersionRef = useRef(0);
  const domainVersionRef = useRef<Record<GlobalSearchAsyncDomain, number>>({
    subtitles: 0,
    learning: 0,
    dictionary: 0,
  });
  const domainControllersRef = useRef<Record<GlobalSearchAsyncDomain, AbortController | null>>({
    subtitles: null,
    learning: null,
    dictionary: null,
  });
  const inputRef = useRef<HTMLInputElement>(null);
  const subtitleFetchKeyRef = useRef<string | null>(null);
  const learningFetchKeyRef = useRef<string | null>(null);
  const dictionaryFetchKeyRef = useRef<string | null>(null);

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

  const subtitlePending = canSubtitles
    && (effectiveTab === "all" || effectiveTab === "subtitles")
    && subtitleSettledKey !== subtitleScopeKey;
  const learningPending = canLearning
    && (effectiveTab === "all" || effectiveTab === "learning")
    && learningSettledKey !== learningScopeKey;
  const dictionaryPending = canDictionary
    && (effectiveTab === "all" || effectiveTab === "dictionary")
    && dictionarySettledKey !== dictionaryScopeKey;

  const cancelDomainRequest = useCallback((domain: GlobalSearchAsyncDomain) => {
    domainControllersRef.current[domain]?.abort();
    domainControllersRef.current[domain] = null;
  }, []);

  const cancelRequests = useCallback(() => {
    cancelDomainRequest("subtitles");
    cancelDomainRequest("learning");
    cancelDomainRequest("dictionary");
  }, [cancelDomainRequest]);

  const runSubtitlesSearch = useCallback((version: number, scopeKey: string) => {
    cancelDomainRequest("subtitles");
    const controller = new AbortController();
    domainControllersRef.current.subtitles = controller;
    const domainVersion = ++domainVersionRef.current.subtitles;
    setSubtitleLoading(true);
    setSubtitleFailed(false);
    setSubtitleLoadMoreFailed(false);
    const apiFilters = buildApiSubtitleFilters(filters, selectedConversationId);
    void subtitlesApi.search(trimmedQuery, { limit: SUBTITLE_PAGE_SIZE, filters: apiFilters, signal: controller.signal })
      .then((result) => {
        if (
          controller.signal.aborted
          || version !== requestVersionRef.current
          || domainVersion !== domainVersionRef.current.subtitles
        ) return;
        subtitleFetchKeyRef.current = scopeKey;
        setSubtitleItems(result.items);
        setSubtitleHasMore(result.has_more);
      })
      .catch(() => {
        if (
          controller.signal.aborted
          || version !== requestVersionRef.current
          || domainVersion !== domainVersionRef.current.subtitles
        ) return;
        setSubtitleFailed(true);
      })
      .finally(() => {
        if (
          version === requestVersionRef.current
          && domainVersion === domainVersionRef.current.subtitles
        ) {
          if (domainControllersRef.current.subtitles === controller) {
            domainControllersRef.current.subtitles = null;
          }
          setSubtitleSettledKey(scopeKey);
          setSubtitleLoading(false);
        }
      });
  }, [cancelDomainRequest, filters, selectedConversationId, trimmedQuery]);

  const runLearningSearch = useCallback((version: number, scopeKey: string) => {
    cancelDomainRequest("learning");
    const controller = new AbortController();
    domainControllersRef.current.learning = controller;
    const domainVersion = ++domainVersionRef.current.learning;
    setLearningLoading(true);
    setLearningFailed(false);
    void learningApi.learningItems({ q: trimmedQuery, limit: LEARNING_PAGE_SIZE, signal: controller.signal })
      .then((items) => {
        if (
          controller.signal.aborted
          || version !== requestVersionRef.current
          || domainVersion !== domainVersionRef.current.learning
        ) return;
        learningFetchKeyRef.current = scopeKey;
        setLearningItems(items);
      })
      .catch(() => {
        if (
          controller.signal.aborted
          || version !== requestVersionRef.current
          || domainVersion !== domainVersionRef.current.learning
        ) return;
        setLearningFailed(true);
      })
      .finally(() => {
        if (
          version === requestVersionRef.current
          && domainVersion === domainVersionRef.current.learning
        ) {
          if (domainControllersRef.current.learning === controller) {
            domainControllersRef.current.learning = null;
          }
          setLearningSettledKey(scopeKey);
          setLearningLoading(false);
        }
      });
  }, [cancelDomainRequest, trimmedQuery]);

  const runDictionarySearch = useCallback((version: number, scopeKey: string) => {
    cancelDomainRequest("dictionary");
    const controller = new AbortController();
    domainControllersRef.current.dictionary = controller;
    const domainVersion = ++domainVersionRef.current.dictionary;
    setDictionaryLoading(true);
    setDictionaryFailed(false);
    void dictionaryApi.lookup(trimmedQuery, controller.signal)
      .then((entries) => {
        if (
          controller.signal.aborted
          || version !== requestVersionRef.current
          || domainVersion !== domainVersionRef.current.dictionary
        ) return;
        dictionaryFetchKeyRef.current = scopeKey;
        setDictionaryItems(entries);
      })
      .catch(() => {
        if (
          controller.signal.aborted
          || version !== requestVersionRef.current
          || domainVersion !== domainVersionRef.current.dictionary
        ) return;
        setDictionaryFailed(true);
      })
      .finally(() => {
        if (
          version === requestVersionRef.current
          && domainVersion === domainVersionRef.current.dictionary
        ) {
          if (domainControllersRef.current.dictionary === controller) {
            domainControllersRef.current.dictionary = null;
          }
          setDictionarySettledKey(scopeKey);
          setDictionaryLoading(false);
        }
      });
  }, [cancelDomainRequest, trimmedQuery]);

  const retryDomain = useCallback((domain: GlobalSearchAsyncDomain) => {
    const version = requestVersionRef.current;
    if (domain === "subtitles") {
      if (!canSubtitles || subtitleScopeKey === null) return;
      subtitleFetchKeyRef.current = null;
      setSubtitleSettledKey(null);
      runSubtitlesSearch(version, subtitleScopeKey);
      return;
    }
    if (domain === "learning") {
      if (!canLearning || learningScopeKey === null) return;
      learningFetchKeyRef.current = null;
      setLearningSettledKey(null);
      runLearningSearch(version, learningScopeKey);
      return;
    }
    if (!canDictionary || dictionaryScopeKey === null) return;
    dictionaryFetchKeyRef.current = null;
    setDictionarySettledKey(null);
    runDictionarySearch(version, dictionaryScopeKey);
  }, [
    canDictionary,
    canLearning,
    canSubtitles,
    dictionaryScopeKey,
    learningScopeKey,
    runDictionarySearch,
    runLearningSearch,
    runSubtitlesSearch,
    subtitleScopeKey,
  ]);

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

    if (!canSubtitles) {
      subtitleFetchKeyRef.current = null;
      setSubtitleSettledKey(null);
      setSubtitleItems((cur) => (cur.length ? EMPTY_SUBTITLE_HITS : cur));
      setSubtitleHasMore(false);
      setSubtitleLoading(false);
      setSubtitleLoadingMore(false);
      setSubtitleFailed(false);
      setSubtitleLoadMoreFailed(false);
    } else if (subtitleFetchKeyRef.current !== subtitleScopeKey) {
      subtitleFetchKeyRef.current = null;
      setSubtitleLoadMoreFailed(false);
    }

    if (!canLearning) {
      learningFetchKeyRef.current = null;
      setLearningSettledKey(null);
      setLearningItems((cur) => (cur.length ? EMPTY_LEARNING_ITEMS : cur));
      setLearningLoading(false);
      setLearningFailed(false);
    } else if (learningFetchKeyRef.current !== learningScopeKey) {
      learningFetchKeyRef.current = null;
    }

    if (!canDictionary) {
      dictionaryFetchKeyRef.current = null;
      setDictionarySettledKey(null);
      setDictionaryItems((cur) => (cur.length ? EMPTY_DICTIONARY_ENTRIES : cur));
      setDictionaryLoading(false);
      setDictionaryFailed(false);
    } else if (dictionaryFetchKeyRef.current !== dictionaryScopeKey) {
      dictionaryFetchKeyRef.current = null;
    }

    const wantSubtitles = canSubtitles
      && (effectiveTab === "all" || effectiveTab === "subtitles")
      && subtitleFetchKeyRef.current !== subtitleScopeKey;
    const wantLearning = canLearning
      && (effectiveTab === "all" || effectiveTab === "learning")
      && learningFetchKeyRef.current !== learningScopeKey;
    const wantDictionary = canDictionary
      && (effectiveTab === "all" || effectiveTab === "dictionary")
      && dictionaryFetchKeyRef.current !== dictionaryScopeKey;

    setSubtitleLoading(false);
    setLearningLoading(false);
    setDictionaryLoading(false);

    if (!wantSubtitles && !wantLearning && !wantDictionary) return;

    const timer = window.setTimeout(() => {
      if (wantSubtitles && subtitleScopeKey !== null) {
        runSubtitlesSearch(version, subtitleScopeKey);
      }
      if (wantLearning && learningScopeKey !== null) {
        runLearningSearch(version, learningScopeKey);
      }
      if (wantDictionary && dictionaryScopeKey !== null) {
        runDictionarySearch(version, dictionaryScopeKey);
      }
    }, SEARCH_DELAY_MS);

    return () => window.clearTimeout(timer);
  }, [
    canDictionary,
    canLearning,
    canSubtitles,
    cancelRequests,
    dictionaryScopeKey,
    effectiveTab,
    learningScopeKey,
    runDictionarySearch,
    runLearningSearch,
    runSubtitlesSearch,
    subtitleScopeKey,
  ]);

  const loadMoreSubtitles = useCallback(async () => {
    const trimmedQuery = query.trim();
    if (!open || !coreReady || subtitleLoading || subtitleLoadingMore || !subtitleHasMore) return;
    if (!trimmedQuery && !hasSubtitleFilter) return;
    const version = requestVersionRef.current;
    cancelDomainRequest("subtitles");
    const controller = new AbortController();
    domainControllersRef.current.subtitles = controller;
    const domainVersion = ++domainVersionRef.current.subtitles;
    setSubtitleLoadingMore(true);
    setSubtitleLoadMoreFailed(false);
    try {
      const apiFilters = buildApiSubtitleFilters(filters, selectedConversationId);
      const result = await subtitlesApi.search(trimmedQuery, {
        limit: SUBTITLE_PAGE_SIZE,
        offset: subtitleItems.length,
        filters: apiFilters,
        signal: controller.signal,
      });
      if (
        controller.signal.aborted
        || version !== requestVersionRef.current
        || domainVersion !== domainVersionRef.current.subtitles
      ) return;
      setSubtitleItems((current) => {
        const merged = mergeSubtitleSearchHits(current, result.items);
        return merged.length > MAX_SUBTITLE_ITEMS ? merged.slice(0, MAX_SUBTITLE_ITEMS) : merged;
      });
      setSubtitleHasMore(
        result.has_more && subtitleItems.length + result.items.length < MAX_SUBTITLE_ITEMS,
      );
      setSubtitleLoadMoreFailed(false);
    } catch {
      if (
        !controller.signal.aborted
        && version === requestVersionRef.current
        && domainVersion === domainVersionRef.current.subtitles
      ) {
        setSubtitleLoadMoreFailed(true);
      }
    } finally {
      if (
        version === requestVersionRef.current
        && domainVersion === domainVersionRef.current.subtitles
      ) {
        if (domainControllersRef.current.subtitles === controller) {
          domainControllersRef.current.subtitles = null;
        }
        setSubtitleLoadingMore(false);
      }
    }
  }, [
    cancelDomainRequest,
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
    () => (open && hasQuery ? matchingConversationTitles(conversations, query) : EMPTY_CONVERSATIONS),
    [conversations, hasQuery, open, query],
  );
  const settingsResults = useMemo(
    () => (open ? matchSettingsTargets(query, features, t) : EMPTY_SETTINGS_TARGETS),
    [features, open, query, t],
  );
  const quickActionResults = useMemo(
    () => (open ? matchQuickActions(query, t) : EMPTY_QUICK_ACTIONS),
    [open, query, t],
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
    subtitlePending,
    subtitleLoading,
    subtitleLoadingMore,
    subtitleFailed,
    subtitleLoadMoreFailed,
    loadMoreSubtitles,
    retryDomain,
    conversationResults,
    learningItems,
    learningPending,
    learningLoading,
    learningFailed,
    dictionaryItems,
    dictionaryPending,
    dictionaryLoading,
    dictionaryFailed,
    settingsResults,
    quickActionResults,
  };
}

export type GlobalSearchController = ReturnType<typeof useGlobalSearch>;
