import { useCallback, useEffect, useMemo, useRef, useState, type ComponentType, type KeyboardEvent, type RefObject } from "react";
import { createPortal } from "react-dom";
import { useTranslation } from "react-i18next";
import {
  ArrowLeft,
  ArrowUp,
  BookOpen,
  Bot,
  GraduationCap,
  LoaderCircle,
  MessageSquare,
  RotateCcw,
  Search,
  Settings as SettingsIcon,
  SlidersHorizontal,
  Subtitles,
  X,
} from "lucide-react";

import type { Page } from "../shared/protocol/lookup";
import { isImeComposingEvent } from "../shared/lib/ime";
import { useTimeFormat } from "../shared/useTimeFormat";
import type { ConversationSummary } from "../conversations/conversations";
import { useConversationSummaries } from "../conversations/conversation-store";
import type { DictionaryEntry } from "../dictionary/types";
import type { LearningItemSummary } from "../learning/types";
import type { SettingsCategory } from "../settings/settings-types";
import type { ApiSettingsTab } from "../settings/sections/ApiSettingsSection";
import type { FeatureSettings } from "../settings/types";
import { useDropdownMenuMotion } from "../shared/hooks/use-dropdown-menu-motion";
import { createLazyModuleLoader } from "../shared/lazy-module";
import type { SubtitleSearchHit } from "../subtitles/types";
import type { GlobalSearchAiPanelProps } from "./GlobalSearchAiPanel";
import { GlobalSearchFilters } from "./GlobalSearchFilters";
import { GlobalSearchHomeView, type DiscoverEntry } from "./GlobalSearchHomeView";
import { GlobalSearchResults } from "./GlobalSearchResults";
import type { RecentSearchItem } from "./recent-items";
import { isAsyncDomainBusy, isEmptyAsyncDomainLoading } from "./useAsyncSearchDomain";
import { useGlobalSearch } from "./useGlobalSearch";
import { useGlobalSearchAi } from "./useGlobalSearchAi";
import { useGlobalSearchBodyMotion } from "./useGlobalSearchBodyMotion";
import { dictEntryKey, useGlobalSearchNavigation, type FlatResultAction } from "./useGlobalSearchNavigation";
import { useGlobalSearchRecents } from "./useGlobalSearchRecents";
import type {
  GlobalSearchOpenOptions,
  GlobalSearchTab,
  QuickActionId,
  SettingsSearchTarget,
} from "./types";

const loadGlobalSearchAiPanel = createLazyModuleLoader(() => import("./GlobalSearchAiPanel"));

export interface GlobalSearchProps {
  enabled: boolean;
  coreReady: boolean;
  page: Page;
  features?: FeatureSettings;
  selectedConversationId?: string;
  learningAvailable: boolean;
  openSearchRef?: RefObject<((options?: GlobalSearchOpenOptions) => void) | null>;
  onSelectConversation: (conversationId: string) => void;
  onSelectSubtitle: (conversationId: string, subtitleId: number) => void;
  onSelectLearningItem: (itemId: number) => void;
  onSelectPage?: (page: Page) => void;
  onSelectSettings: (category: SettingsCategory, apiTab?: ApiSettingsTab, highlightText?: string) => void;
  onQuickAction: (action: QuickActionId) => void;
  onCollectDictionaryEntry?: (entry: DictionaryEntry) => Promise<void>;
}

export type GlobalSearchPopoverProps = GlobalSearchProps & {
  initialOpenOptions?: GlobalSearchOpenOptions | null;
};

export function GlobalSearchPopover({
  enabled,
  coreReady,
  page,
  features,
  selectedConversationId,
  learningAvailable,
  openSearchRef,
  onSelectConversation,
  onSelectSubtitle,
  onSelectLearningItem,
  onSelectPage,
  onSelectSettings,
  onQuickAction,
  onCollectDictionaryEntry,
  initialOpenOptions,
}: GlobalSearchPopoverProps) {
  const conversations = useConversationSummaries();
  const search = useGlobalSearch({
    enabled,
    coreReady,
    page,
    learningAvailable,
    conversations,
    selectedConversationId,
    features,
    initialOpenOptions,
  });

  useEffect(() => {
    if (!openSearchRef) return;
    openSearchRef.current = search.openSearch;
    return () => {
      openSearchRef.current = null;
    };
  }, [openSearchRef, search.openSearch]);

  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? "en-US";
  const { timeFormatPreference } = useTimeFormat();
  const { menuRef, mounted } = useDropdownMenuMotion(search.open);
  const barRef = useRef<HTMLDivElement>(null);
  const popoverRef = useRef<HTMLDivElement | null>(null);
  const setPopoverNode = useCallback((node: HTMLDivElement | null) => {
    popoverRef.current = node;
    menuRef.current = node;
  }, [menuRef]);

  const [expandedDictKey, setExpandedDictKey] = useState<string | null>(null);
  const [LoadedAiPanel, setLoadedAiPanel] = useState<ComponentType<GlobalSearchAiPanelProps> | null>(null);
  const mountedRef = useRef(true);
  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);
  const preloadAiPanel = useCallback(() => {
    if (LoadedAiPanel) return;
    void loadGlobalSearchAiPanel()
      .then(({ GlobalSearchAiPanel }) => {
        if (!mountedRef.current) return;
        setLoadedAiPanel(() => GlobalSearchAiPanel);
      })
      .catch(() => {
        // Loader clears cached promise so subsequent activation retries cleanly.
      });
  }, [LoadedAiPanel]);
  const { recentItems, clearingRecents, pushRecent, clearRecents } = useGlobalSearchRecents(search.open);

  const isMac = typeof navigator !== "undefined" && /Mac|iPhone|iPad/.test(navigator.platform);
  const shortcutLabel = isMac ? "⌘K" : "Ctrl K";
  const aiShortcutLabel = isMac ? "⌘↵" : "Ctrl+↵";

  const handleSelectPage = useCallback((targetPage: Page) => {
    onSelectPage?.(targetPage);
  }, [onSelectPage]);

  const ai = useGlobalSearchAi({
    open: search.open,
    coreReady,
    page,
    locale,
    selectedConversationId,
    onSelectConversation,
    onSelectSubtitle,
    onSelectLearningItem,
    onSelectPage: handleSelectPage,
    onSelectSettings,
    onQuickAction,
    onCloseSearch: search.closeSearch,
  });

  useEffect(() => {
    if (ai.active) {
      preloadAiPanel();
    }
  }, [ai.active, preloadAiPanel]);

  const focusSearchInput = useCallback(() => {
    window.requestAnimationFrame(() => {
      search.inputRef.current?.focus();
    });
  }, [search.inputRef]);

  const handleAskAi = useCallback(() => {
    if (!coreReady) return;
    if (!search.open) search.openSearch();
    if (ai.active) {
      if (ai.state.draft.trim() && !ai.state.planning) {
        void ai.submit(ai.state.draft);
        focusSearchInput();
      }
      return;
    }
    const queryToSend = search.query.trim();
    if (queryToSend) {
      void ai.submit(queryToSend);
    } else {
      ai.enter();
    }
    focusSearchInput();
  }, [ai, coreReady, focusSearchInput, search]);

  const handleExitAiMode = useCallback(() => {
    ai.exit();
    focusSearchInput();
  }, [ai, focusSearchInput]);

  const handleClearAiConversation = useCallback(() => {
    ai.clearConversation();
    focusSearchInput();
  }, [ai, focusSearchInput]);

  const handleSubmitAiPrompt = useCallback((prompt: string) => {
    if (!coreReady || !prompt.trim()) return;
    void ai.submit(prompt);
    focusSearchInput();
  }, [ai, coreReady, focusSearchInput]);

  const handleOpenModelAssignments = useCallback(() => {
    onSelectSettings("api", "models");
    search.closeSearch(true);
  }, [onSelectSettings, search]);

  // Dismiss popover when clicking outside the search bar, popover, and floating dropdown menus.
  useEffect(() => {
    if (!search.open) return;
    const onPointerDown = (event: PointerEvent) => {
      const target = event.target as HTMLElement | null;
      if (!target) return;
      if (barRef.current?.contains(target)) return;
      if (popoverRef.current?.contains(target)) return;
      if (target.closest(".dropdown-menu-floating-dialog")) return;
      search.closeSearch(false);
    };
    document.addEventListener("pointerdown", onPointerDown, true);
    return () => document.removeEventListener("pointerdown", onPointerDown, true);
  }, [search.closeSearch, search.open]);

  const showAll = search.tab === "all";
  const canFilterSubtitles = search.tab === "all" || search.tab === "subtitles";
  const hasTabSearchInput = search.hasQuery || (canFilterSubtitles && search.hasSubtitleFilter);
  const showHomeView = showAll && !hasTabSearchInput;
  const showSubtitles = (showAll && !showHomeView) || search.tab === "subtitles";
  const showConversations = (showAll && !showHomeView) || search.tab === "conversations";
  const showLearning = learningAvailable && ((showAll && !showHomeView) || search.tab === "learning");
  const showDictionary = learningAvailable && ((showAll && !showHomeView) || search.tab === "dictionary");
  const showSettings = (showAll && !showHomeView) || search.tab === "settings";

  const conversationMap = useMemo(
    () => new Map(conversations.map((item) => [item.id, item])),
    [conversations],
  );

  const activateConversation = useCallback((conversation: Pick<ConversationSummary, "id" | "title">) => {
    pushRecent({
      key: `conv:${conversation.id}`,
      kind: "conversation",
      conversationId: conversation.id,
      title: conversation.title || t("conversations.untitled"),
    });
    onSelectConversation(conversation.id);
    search.closeSearch(true);
  }, [onSelectConversation, pushRecent, search.closeSearch, t]);

  const activateSubtitle = useCallback((hit: SubtitleSearchHit) => {
    const sid = hit.subtitle.id;
    const cid = hit.subtitle.conversation_id;
    if (sid === null || !cid) return;
    const conversation = conversationMap.get(cid);
    pushRecent({
      key: `sub:${cid}:${sid}`,
      kind: "subtitle",
      conversationId: cid,
      subtitleId: sid,
      title: conversation?.title || t("conversations.untitled"),
      subtitle: hit.matched_text,
    });
    onSelectSubtitle(cid, sid);
    search.closeSearch(true);
  }, [conversationMap, onSelectSubtitle, pushRecent, search.closeSearch, t]);

  const activateLearning = useCallback((item: LearningItemSummary) => {
    pushRecent({
      key: `learn:${item.id}`,
      kind: "learning",
      learningId: item.id,
      title: item.selected_text || item.working_text,
    });
    onSelectLearningItem(item.id);
    search.closeSearch(true);
  }, [onSelectLearningItem, pushRecent, search.closeSearch]);

  const activateSetting = useCallback((setting: SettingsSearchTarget) => {
    pushRecent({
      key: `set:${setting.id}`,
      kind: "setting",
      category: setting.category,
      apiTab: setting.apiTab,
      titleKey: setting.titleKey,
      pathKeys: setting.pathKeys,
      detail: setting.detail,
    });
    onSelectSettings(
      setting.category,
      setting.apiTab,
      setting.detail ? t(setting.titleKey) : undefined,
    );
    search.closeSearch(true);
  }, [onSelectSettings, pushRecent, search.closeSearch, t]);

  const activateRecent = useCallback((item: RecentSearchItem) => {
    pushRecent(item);
    switch (item.kind) {
      case "conversation":
        onSelectConversation(item.conversationId);
        break;
      case "subtitle":
        onSelectSubtitle(item.conversationId, item.subtitleId);
        break;
      case "learning":
        onSelectLearningItem(item.learningId);
        break;
      case "setting":
        onSelectSettings(item.category, item.apiTab, item.detail ? t(item.titleKey) : undefined);
        break;
    }
    search.closeSearch(true);
  }, [onSelectConversation, onSelectLearningItem, onSelectSettings, onSelectSubtitle, pushRecent, search.closeSearch, t]);

  const visibleRecents = useMemo(() => {
    if (!showHomeView) return [];
    return recentItems
      .filter((item) => {
        if ((item.kind === "conversation" || item.kind === "subtitle") && !conversationMap.has(item.conversationId)) {
          return false;
        }
        if (item.kind === "learning" && !learningAvailable) return false;
        return true;
      })
      .slice(0, 4);
  }, [conversationMap, learningAvailable, recentItems, showHomeView]);

  const discoverEntries = useMemo<DiscoverEntry[]>(() => {
    if (!showHomeView) return [];
    const entries: DiscoverEntry[] = [
      { tab: "subtitles", icon: Subtitles, titleKey: "globalSearch.tabs.subtitles", hintKey: "globalSearch.discoverHints.subtitles" },
      { tab: "conversations", icon: MessageSquare, titleKey: "globalSearch.tabs.conversations", hintKey: "globalSearch.discoverHints.conversations" },
    ];
    if (learningAvailable) {
      entries.push(
        { tab: "learning", icon: GraduationCap, titleKey: "globalSearch.tabs.learning", hintKey: "globalSearch.discoverHints.learning" },
        { tab: "dictionary", icon: BookOpen, titleKey: "globalSearch.tabs.dictionary", hintKey: "globalSearch.discoverHints.dictionary" },
      );
    }
    entries.push({ tab: "settings", icon: SettingsIcon, titleKey: "globalSearch.tabs.settings", hintKey: "globalSearch.discoverHints.settings" });
    return entries;
  }, [learningAvailable, showHomeView]);

  const visibleSubtitles = useMemo(
    () => (showAll ? search.subtitleItems.slice(0, 8) : search.subtitleItems),
    [search.subtitleItems, showAll],
  );
  const visibleConversations = useMemo(
    () => (showAll ? search.conversationResults.slice(0, 5) : search.conversationResults),
    [search.conversationResults, showAll],
  );
  const visibleLearning = useMemo(
    () => (showAll ? search.learningItems.slice(0, 6) : search.learningItems),
    [search.learningItems, showAll],
  );
  const visibleSettings = useMemo(
    () => (showAll ? search.settingsResults.slice(0, 6) : search.settingsResults),
    [search.settingsResults, showAll],
  );
  const visibleQuickActions = useMemo(
    () => (showAll || search.tab === "settings" ? search.quickActionResults : []),
    [search.quickActionResults, search.tab, showAll],
  );
  const visibleDictionary = useMemo(
    () => (showAll ? search.dictionaryItems.slice(0, 5) : search.dictionaryItems),
    [search.dictionaryItems, showAll],
  );

  const handleSelectDiscoverTab = useCallback((tab: GlobalSearchTab) => {
    search.setTab(tab);
    search.inputRef.current?.focus();
  }, [search]);

  const handleActivateQuickAction = useCallback((actionId: QuickActionId) => {
    search.closeSearch(true);
    onQuickAction(actionId);
  }, [onQuickAction, search]);

  useEffect(() => {
    setExpandedDictKey(null);
  }, [search.query, search.tab, search.filters]);

  const flatActions = useMemo<FlatResultAction[]>(() => {
    const actions: FlatResultAction[] = [];
    if (showHomeView) {
      if (!clearingRecents) {
        for (const item of visibleRecents) {
          actions.push({
            id: `rec:${item.key}`,
            activate: () => activateRecent(item),
          });
        }
      }
      for (const entry of discoverEntries) {
        actions.push({
          id: `disc:${entry.tab}`,
          activate: () => handleSelectDiscoverTab(entry.tab),
        });
      }
      return actions;
    }
    if (showSubtitles) {
      for (const hit of visibleSubtitles) {
        const sid = hit.subtitle.id;
        const cid = hit.subtitle.conversation_id;
        if (sid !== null && cid) {
          actions.push({
            id: `sub:${cid}:${sid}`,
            activate: () => activateSubtitle(hit),
          });
        }
      }
    }
    if (showConversations) {
      for (const conv of visibleConversations) {
        actions.push({
          id: `conv:${conv.id}`,
          activate: () => activateConversation(conv),
        });
      }
    }
    if (showLearning) {
      for (const item of visibleLearning) {
        actions.push({
          id: `learn:${item.id}`,
          activate: () => activateLearning(item),
        });
      }
    }
    if (showDictionary) {
      visibleDictionary.forEach((entry, index) => {
        const key = dictEntryKey(entry, index);
        actions.push({
          id: `dict:${key}`,
          activate: () => setExpandedDictKey((current) => (current === key ? null : key)),
        });
      });
    }
    if (showSettings) {
      for (const setting of visibleSettings) {
        actions.push({
          id: `set:${setting.id}`,
          activate: () => activateSetting(setting),
        });
      }
      for (const action of visibleQuickActions) {
        actions.push({
          id: `act:${action.id}`,
          activate: () => handleActivateQuickAction(action.id),
        });
      }
    }
    return actions;
  }, [
    activateConversation,
    activateLearning,
    activateRecent,
    activateSetting,
    activateSubtitle,
    clearingRecents,
    discoverEntries,
    handleActivateQuickAction,
    handleSelectDiscoverTab,
    showConversations,
    showDictionary,
    showHomeView,
    showLearning,
    showSettings,
    showSubtitles,
    visibleConversations,
    visibleDictionary,
    visibleLearning,
    visibleQuickActions,
    visibleRecents,
    visibleSettings,
    visibleSubtitles,
  ]);

  const navigation = useGlobalSearchNavigation({
    search,
    mounted,
    tabsHidden: ai.active,
    learningAvailable,
    showHomeView,
    flatActions,
  });

  const trimmedQuery = search.query.trim();
  const subtitleDomainView = useMemo(() => ({
    visibleItems: visibleSubtitles,
    totalCount: search.subtitleItems.length,
    pending: search.subtitlePending,
    loading: search.subtitleLoading,
    failed: search.subtitleFailed,
    hasMore: search.subtitleHasMore,
    loadingMore: search.subtitleLoadingMore,
    loadMoreFailed: search.subtitleLoadMoreFailed,
  }), [
    search.subtitleFailed,
    search.subtitleHasMore,
    search.subtitleItems.length,
    search.subtitleLoadMoreFailed,
    search.subtitleLoading,
    search.subtitleLoadingMore,
    search.subtitlePending,
    visibleSubtitles,
  ]);
  const learningDomainView = useMemo(() => ({
    visibleItems: visibleLearning,
    totalCount: search.learningItems.length,
    pending: search.learningPending,
    loading: search.learningLoading,
    failed: search.learningFailed,
  }), [
    search.learningFailed,
    search.learningItems.length,
    search.learningLoading,
    search.learningPending,
    visibleLearning,
  ]);
  const dictionaryDomainView = useMemo(() => ({
    visibleItems: visibleDictionary,
    totalCount: search.dictionaryItems.length,
    pending: search.dictionaryPending,
    loading: search.dictionaryLoading,
    failed: search.dictionaryFailed,
  }), [
    search.dictionaryFailed,
    search.dictionaryItems.length,
    search.dictionaryLoading,
    search.dictionaryPending,
    visibleDictionary,
  ]);

  const asyncDomainStates = [
    { visible: showSubtitles, domain: subtitleDomainView },
    { visible: showLearning, domain: learningDomainView },
    { visible: showDictionary, domain: dictionaryDomainView },
  ];
  const hasAnyAsyncPending = asyncDomainStates.some(
    ({ visible, domain }) => visible && isAsyncDomainBusy(domain),
  );
  const hasAnyResults = navigation.flatActions.length > 0;

  const [emptySubtitleLoading, emptyLearningLoading, emptyDictionaryLoading] = asyncDomainStates.map(
    ({ visible, domain }) => isEmptyAsyncDomainLoading(visible, domain.visibleItems.length, domain),
  );

  const resultsViewContext = useMemo(() => ({
    tab: search.tab,
    showAll,
    hasTabSearchInput,
    trimmedQuery,
    locale,
    timeFormatPreference,
    conversationMap,
    activeActionId: navigation.activeActionId,
    hasAnyAsyncPending,
    hasAnyResults,
    aiShortcutLabel,
    aiActive: ai.active,
  }), [
    ai.active,
    aiShortcutLabel,
    conversationMap,
    hasAnyAsyncPending,
    hasAnyResults,
    hasTabSearchInput,
    locale,
    navigation.activeActionId,
    search.tab,
    showAll,
    timeFormatPreference,
    trimmedQuery,
  ]);

  const resultsVisibility = useMemo(() => ({
    subtitles: showSubtitles,
    conversations: showConversations,
    learning: showLearning,
    dictionary: showDictionary,
    settings: showSettings,
  }), [showConversations, showDictionary, showLearning, showSettings, showSubtitles]);

  const resultsDomains = useMemo(() => ({
    subtitles: subtitleDomainView,
    conversations: {
      visibleItems: visibleConversations,
      totalCount: search.conversationResults.length,
    },
    learning: learningDomainView,
    dictionary: dictionaryDomainView,
    settings: {
      visibleItems: visibleSettings,
      quickActions: visibleQuickActions,
    },
  }), [
    dictionaryDomainView,
    learningDomainView,
    search.conversationResults.length,
    subtitleDomainView,
    visibleConversations,
    visibleQuickActions,
    visibleSettings,
  ]);

  const resultsDictionaryUi = useMemo(() => ({
    expandedKey: expandedDictKey,
    setExpandedKey: setExpandedDictKey,
  }), [expandedDictKey]);

  const resultsActions = useMemo(() => ({
    onSelectTab: search.setTab,
    onRetryDomain: search.retryDomain,
    onLoadMoreSubtitles: search.loadMoreSubtitles,
    onActivateSubtitle: activateSubtitle,
    onActivateConversation: activateConversation,
    onActivateLearning: activateLearning,
    onActivateSetting: activateSetting,
    onActivateQuickAction: handleActivateQuickAction,
    onCollectDictionaryEntry,
    onAskAi: coreReady ? handleAskAi : undefined,
  }), [
    activateConversation,
    activateLearning,
    activateSetting,
    activateSubtitle,
    coreReady,
    handleActivateQuickAction,
    handleAskAi,
    onCollectDictionaryEntry,
    search.loadMoreSubtitles,
    search.retryDomain,
    search.setTab,
  ]);

  const handleSearchKeyDown = useCallback((event: KeyboardEvent) => {
    if (event.defaultPrevented || isImeComposingEvent(event)) return;
    if (ai.active) {
      if (event.key === "Escape") {
        event.preventDefault();
        handleExitAiMode();
        return;
      }
      if (event.key === "Enter" && !event.shiftKey && !event.altKey) {
        const target = event.target as HTMLElement | null;
        if (target && target !== search.inputRef.current && target.closest("button, a")) {
          return;
        }
        event.preventDefault();
        if (ai.state.draft.trim() && !ai.state.planning) {
          void ai.submit(ai.state.draft);
          focusSearchInput();
        }
      }
      return;
    }
    if ((event.metaKey || event.ctrlKey) && !event.altKey && event.key === "Enter" && coreReady && search.hasQuery) {
      event.preventDefault();
      handleAskAi();
      return;
    }
    navigation.handleKeyDown(event);
  }, [ai, coreReady, focusSearchInput, handleAskAi, handleExitAiMode, navigation, search.hasQuery, search.inputRef]);

  const bodyContentSignature = useMemo(() => {
    const visibleIds = showHomeView
      ? [
          visibleRecents.map((item) => item.key).join(","),
          discoverEntries.map((entry) => entry.tab).join(","),
        ].join("/")
      : navigation.flatActions.map((action) => action.id).join(",");
    return [
      search.tab,
      showHomeView ? "home" : "results",
      hasTabSearchInput ? "input" : "empty",
      search.subtitleFailed ? "sub-err" : "",
      search.subtitleLoadMoreFailed ? "sub-more-err" : "",
      search.learningFailed ? "learn-err" : "",
      search.dictionaryFailed ? "dict-err" : "",
      search.subtitleHasMore ? "sub-more" : "",
      hasAnyAsyncPending ? "pending" : "settled",
      emptySubtitleLoading ? "sub-load" : "",
      emptyLearningLoading ? "learn-load" : "",
      emptyDictionaryLoading ? "dict-load" : "",
      ai.active ? "ai" : "search",
      ai.state.planning ? "ai-plan" : "",
      ai.state.liveTools.length,
      ai.state.streamingReply ? "ai-stream" : "",
      ai.state.turns.length,
      ai.state.error ? "ai-err" : "",
      visibleIds,
    ].join("|");
  }, [
    ai.active,
    ai.state.error,
    ai.state.liveTools.length,
    ai.state.planning,
    Boolean(ai.state.streamingReply),
    ai.state.turns.length,
    discoverEntries,
    emptyDictionaryLoading,
    emptyLearningLoading,
    emptySubtitleLoading,
    hasAnyAsyncPending,
    hasTabSearchInput,
    navigation.flatActions,
    search.dictionaryFailed,
    search.learningFailed,
    search.subtitleFailed,
    search.subtitleHasMore,
    search.subtitleLoadMoreFailed,
    search.tab,
    showHomeView,
    visibleRecents,
  ]);

  useGlobalSearchBodyMotion(navigation.listRef, mounted && search.open, bodyContentSignature);

  const inputValue = ai.active ? ai.state.draft : search.query;
  const inputPlaceholder = ai.active
    ? t(ai.state.turns.length > 0
      ? "globalSearch.ai.followUpPlaceholder"
      : "globalSearch.ai.askPlaceholder")
    : (search.open
      ? t("globalSearch.inputPlaceholder", { shortcut: aiShortcutLabel })
      : t("globalSearch.triggerPlaceholder"));

  return (
    <>
      <div
        ref={barRef}
        className={`global-search-bar${search.open ? " is-open" : ""}${ai.active ? " is-ai-mode" : ""}${search.hasQuery || search.activeFilterCount > 0 || ai.active || ai.hasThread ? " has-state" : ""}`}
        onKeyDown={handleSearchKeyDown}
      >
        {ai.active ? (
          <button
            type="button"
            className="global-search-ai-mode-chip"
            aria-label={t("globalSearch.ai.exitMode")}
            title={t("globalSearch.ai.exitMode")}
            onClick={handleExitAiMode}
          >
            <Bot size={13} aria-hidden="true" />
            <span>{t("globalSearch.ai.triggerLabel")}</span>
            <X size={11} aria-hidden="true" />
          </button>
        ) : (
          <Search className="global-search-bar-icon" size={14} aria-hidden="true" />
        )}
        <input
          ref={search.inputRef}
          type="search"
          value={inputValue}
          aria-label={ai.active
            ? t("globalSearch.ai.followUpLabel")
            : t("globalSearch.openLabel", { shortcut: shortcutLabel })}
          aria-expanded={search.open}
          aria-controls={mounted ? "global-search-popover" : undefined}
          placeholder={inputPlaceholder}
          onFocus={() => {
            if (!search.open) search.openSearch();
          }}
          onPointerDown={() => {
            if (!search.open) search.openSearch();
          }}
          onChange={(event) => {
            if (!search.open) search.openSearch();
            if (ai.active) {
              ai.setDraft(event.target.value);
            } else {
              search.setQuery(event.target.value);
            }
          }}
        />
        {inputValue && (
          <button
            type="button"
            className="global-search-bar-clear"
            aria-label={t("conversations.clearSearch")}
            onClick={() => {
              if (ai.active) {
                ai.setDraft("");
              } else {
                search.setQuery("");
              }
              search.inputRef.current?.focus();
            }}
          >
            <X size={13} />
          </button>
        )}
        {ai.active ? (
          <button
            type="button"
            className="global-search-ai-send-btn"
            aria-label={t("globalSearch.ai.sendFollowUp")}
            title={t("globalSearch.ai.sendFollowUp")}
            aria-busy={ai.state.planning || undefined}
            disabled={ai.state.planning || !ai.state.draft.trim()}
            onClick={handleAskAi}
          >
            {ai.state.planning ? (
              <LoaderCircle size={13} className="spinning" aria-hidden="true" />
            ) : (
              <ArrowUp size={14} aria-hidden="true" />
            )}
          </button>
        ) : (
          coreReady && (search.open || search.hasQuery || ai.hasThread) && (
            <button
              type="button"
              className={`global-search-ai-trigger${ai.hasThread ? " has-thread" : ""}`}
              aria-label={search.hasQuery
                ? t("globalSearch.ai.triggerTooltip", { shortcut: aiShortcutLabel })
                : t("globalSearch.ai.openModeTooltip")}
              title={search.hasQuery
                ? t("globalSearch.ai.triggerTooltip", { shortcut: aiShortcutLabel })
                : t("globalSearch.ai.openModeTooltip")}
              onPointerEnter={preloadAiPanel}
              onClick={handleAskAi}
            >
              <Bot size={13} aria-hidden="true" />
              <span>{t("globalSearch.ai.triggerLabel")}</span>
              {ai.hasThread && (
                <span className="global-search-ai-thread-dot" aria-hidden="true" />
              )}
            </button>
          )
        )}
        {!ai.active && (search.open || search.activeFilterCount > 0) && (
          <button
            type="button"
            className={`global-search-filter-btn${(canFilterSubtitles && search.filtersOpen) || search.activeFilterCount > 0 ? " is-active" : ""}`}
            aria-expanded={canFilterSubtitles && search.filtersOpen}
            aria-label={t("globalSearch.filters.toggle")}
            title={t("globalSearch.filters.label")}
            onClick={() => {
              if (!search.open) {
                search.openSearch({ tab: canFilterSubtitles ? search.tab : "subtitles" });
                search.setFiltersOpen(true);
                return;
              }
              if (!canFilterSubtitles) {
                search.setTab("subtitles");
                search.setFiltersOpen(true);
                return;
              }
              search.setFiltersOpen((current) => !current);
            }}
          >
            <SlidersHorizontal size={14} aria-hidden="true" />
            {search.activeFilterCount > 0 && (
              <span className="global-search-filter-count">{search.activeFilterCount}</span>
            )}
          </button>
        )}
        {!ai.active && !ai.hasThread && !search.open && !search.query && search.activeFilterCount === 0 && (
          <kbd className="global-search-trigger-kbd" aria-hidden="true">{shortcutLabel}</kbd>
        )}
      </div>

      {mounted && createPortal(
        <div className="global-search-popover-anchor">
          <div
            id="global-search-popover"
            ref={setPopoverNode}
            role="dialog"
            aria-label={t("globalSearch.title")}
            aria-hidden={!search.open}
            inert={!search.open}
            className={`global-search-popover${ai.active ? " is-ai-mode" : ""}`}
            onKeyDown={handleSearchKeyDown}
          >
            {ai.active ? (
              <div className="global-search-ai-bar">
                <div className="global-search-ai-bar-left">
                  <button
                    type="button"
                    className="global-search-ai-back-btn"
                    onClick={handleExitAiMode}
                  >
                    <ArrowLeft size={13} aria-hidden="true" />
                    <span>{t("globalSearch.ai.backToSearch")}</span>
                  </button>
                  {ai.state.activeModel && (
                    <span className="global-search-ai-model" title={ai.state.activeModel}>
                      {ai.state.activeModel}
                    </span>
                  )}
                </div>
                {(ai.state.turns.length > 0 || ai.state.error) && (
                  <button
                    type="button"
                    className="global-search-ai-reset-btn"
                    onClick={handleClearAiConversation}
                  >
                    <RotateCcw size={12} aria-hidden="true" />
                    <span>{t("globalSearch.ai.newThread")}</span>
                  </button>
                )}
              </div>
            ) : (
              <>
                <div
                  ref={navigation.tabsRef}
                  className={`global-search-tabs${navigation.indicator ? " has-indicator" : ""}`}
                  role="tablist"
                  aria-label={t("globalSearch.tabsLabel")}
                >
                  {navigation.indicator && (
                    <span
                      className={`global-search-tab-indicator${navigation.indicator.animated ? " is-animated" : ""}`}
                      aria-hidden="true"
                      style={{
                        width: `${navigation.indicator.width}px`,
                        transform: `translateX(${navigation.indicator.left}px)`,
                      }}
                    />
                  )}
                  {navigation.tabs.map((tabId, index) => {
                    const countLabel = navigation.tabCountLabels[index];
                    const active = search.tab === tabId;
                    return (
                      <button
                        key={tabId}
                        ref={(node) => { navigation.tabButtonRefs.current[tabId] = node; }}
                        type="button"
                        role="tab"
                        aria-selected={active}
                        className={`global-search-tab${active ? " is-active" : ""}`}
                        onClick={() => search.setTab(tabId)}
                      >
                        <span>{t(`globalSearch.tabs.${tabId}`)}</span>
                        {countLabel && <small>{countLabel}</small>}
                      </button>
                    );
                  })}
                </div>

                {(canFilterSubtitles || search.activeFilterCount > 0) && (
                  <GlobalSearchFilters
                    filters={search.filters}
                    facets={search.facets}
                    visible={canFilterSubtitles}
                    expanded={canFilterSubtitles && search.filtersOpen}
                    hasSelectedConversation={Boolean(selectedConversationId)}
                    activeFilterCount={search.activeFilterCount}
                    onChange={search.setFilters}
                    onReset={search.resetFilters}
                  />
                )}
              </>
            )}

            <div className="global-search-body" ref={navigation.listRef}>
              {ai.active ? (
                LoadedAiPanel ? (
                  <LoadedAiPanel
                    state={ai.state}
                    scrollContainerRef={navigation.listRef}
                    onConfirmAction={(turnId) => void ai.confirmAction(turnId)}
                    onDismissAction={ai.dismissAction}
                    onCancelPlanning={ai.cancelPlanning}
                    onDismissError={ai.dismissError}
                    onRetry={handleSubmitAiPrompt}
                    onSubmitPrompt={handleSubmitAiPrompt}
                    onOpenModelAssignments={handleOpenModelAssignments}
                    onActivateReference={ai.activateReference}
                  />
                ) : (
                  <section className="global-search-ai-card is-loading" aria-live="polite">
                    <div className="global-search-ai-head">
                      <span className="global-search-ai-title">
                        <LoaderCircle size={14} className="spinning" aria-hidden="true" />
                        <strong>{t("globalSearch.ai.planning")}</strong>
                      </span>
                    </div>
                  </section>
                )
              ) : (
                <div key={`${search.tab}:${showHomeView ? "home" : "results"}`} className="global-search-stage" data-direction={navigation.tabDirection}>
                  {showHomeView ? (
                    <GlobalSearchHomeView
                      visibleRecents={visibleRecents}
                      clearingRecents={clearingRecents}
                      conversationMap={conversationMap}
                      discoverEntries={discoverEntries}
                      activeActionId={navigation.activeActionId}
                      onClearRecents={clearRecents}
                      onActivateRecent={activateRecent}
                      onSelectDiscoverTab={handleSelectDiscoverTab}
                    />
                  ) : (
                    <GlobalSearchResults
                      viewContext={resultsViewContext}
                      visibility={resultsVisibility}
                      domains={resultsDomains}
                      dictionaryUi={resultsDictionaryUi}
                      actions={resultsActions}
                    />
                  )}
                </div>
              )}
            </div>
          </div>
        </div>,
        document.body,
      )}
    </>
  );
}
