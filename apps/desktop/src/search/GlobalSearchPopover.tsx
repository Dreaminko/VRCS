import { Fragment, memo, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type RefObject } from "react";
import { createPortal } from "react-dom";
import { useTranslation } from "react-i18next";
import {
  AudioLines,
  BookOpen,
  BookOpenText,
  Check,
  Clock,
  Compass,
  Copy,
  GraduationCap,
  Info,
  KeyRound,
  Languages,
  Layers3,
  Link,
  LoaderCircle,
  MessageSquare,
  MessageSquarePlus,
  Plus,
  ScanEye,
  Search,
  SearchX,
  Send,
  Settings as SettingsIcon,
  Shrink,
  SlidersHorizontal,
  Subtitles,
  Trash2,
  Volume2,
  X,
  type LucideIcon,
} from "lucide-react";

import type { Page } from "../app/app-types";
import { prefersReducedMotion } from "../app/app-motion";
import { conversationTime, timestamp } from "../app/app-utils";
import { contentLanguageTag } from "../app/ui-language";
import { useTimeFormat } from "../app/useTimeFormat";
import type { ConversationSummary } from "../conversations/conversations";
import type { DictionaryEntry } from "../dictionary/types";
import type { LearningItemSummary } from "../learning/types";
import type { SettingsCategory } from "../settings/settings-types";
import type { ApiSettingsTab } from "../settings/sections/ApiSettingsSection";
import type { FeatureSettings } from "../settings/types";
import { useDropdownMenuMotion } from "../shared/hooks/use-dropdown-menu-motion";
import { InlineAlert } from "../shared/ui/InlineAlert";
import { subtitleSearchMatchRanges } from "../subtitles/subtitle-search";
import type { SubtitleSearchHit } from "../subtitles/types";
import { GlobalSearchFilters } from "./GlobalSearchFilters";
import {
  clearRecentSearchItems,
  loadRecentSearchItems,
  recordRecentSearchItem,
  type RecentSearchItem,
} from "./recent-items";
import { useGlobalSearch, type GlobalSearchController } from "./useGlobalSearch";
import type {
  GlobalSearchOpenOptions,
  GlobalSearchTab,
  QuickActionId,
  SettingsSearchTarget,
} from "./types";

type FlatResultAction = {
  id: string;
  activate: () => void;
};

const SETTINGS_CATEGORY_ICONS: Record<SettingsCategory, LucideIcon> = {
  system: SlidersHorizontal,
  audio: Volume2,
  recognition: AudioLines,
  translation: Languages,
  vr_overlay: Layers3,
  vision: ScanEye,
  ocr: ScanEye,
  glossary: BookOpenText,
  api: KeyRound,
  learning: GraduationCap,
  connections: Link,
  about: Info,
  debug: SettingsIcon,
};

const QUICK_ACTION_ICONS: Record<QuickActionId, LucideIcon> = {
  newConversation: MessageSquarePlus,
  toggleChatbox: Send,
  enterCompact: Shrink,
};

export function GlobalSearchPopover({
  enabled,
  coreReady,
  page,
  features,
  conversations,
  selectedConversationId,
  learningAvailable,
  openSearchRef,
  onSelectConversation,
  onSelectSubtitle,
  onSelectLearningItem,
  onSelectSettings,
  onQuickAction,
  onCollectDictionaryEntry,
  initialOpenOptions,
}: {
  enabled: boolean;
  coreReady: boolean;
  page: Page;
  features?: FeatureSettings;
  conversations: ConversationSummary[];
  selectedConversationId?: string;
  learningAvailable: boolean;
  openSearchRef?: RefObject<((options?: GlobalSearchOpenOptions) => void) | null>;
  onSelectConversation: (conversationId: string) => void;
  onSelectSubtitle: (conversationId: string, subtitleId: number) => void;
  onSelectLearningItem: (itemId: number) => void;
  onSelectSettings: (category: SettingsCategory, apiTab?: ApiSettingsTab, highlightText?: string) => void;
  onQuickAction: (action: QuickActionId) => void;
  onCollectDictionaryEntry?: (entry: DictionaryEntry) => Promise<void>;
  initialOpenOptions?: GlobalSearchOpenOptions | null;
}) {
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

  useLayoutEffect(() => {
    if (!initialOpenOptions) return;
    const input = search.inputRef.current;
    if (!input) return;
    input.focus();
    const length = input.value.length;
    if (length > 0) {
      try {
        input.setSelectionRange(length, length);
      } catch {
        // Ignore input types/environments that do not support selection ranges.
      }
    }
    // Only run on initial mount handoff from the eager trigger shell.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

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
  const listRef = useRef<HTMLDivElement>(null);
  const tabsRef = useRef<HTMLDivElement>(null);
  const tabButtonRefs = useRef<Partial<Record<GlobalSearchTab, HTMLButtonElement | null>>>({});
  const hadIndicatorMeasurementRef = useRef(false);
  const keyboardNavRef = useRef(false);
  const clearRecentsTimerRef = useRef<number | null>(null);
  const [indicator, setIndicator] = useState<{ left: number; width: number; animated: boolean } | null>(null);
  const [activeIndex, setActiveIndex] = useState(0);
  const [recentItems, setRecentItems] = useState<RecentSearchItem[]>(() => loadRecentSearchItems());
  const [clearingRecents, setClearingRecents] = useState(false);
  const [expandedDictKey, setExpandedDictKey] = useState<string | null>(null);
  const [copiedDictKey, setCopiedDictKey] = useState<string | null>(null);
  const [addedDictKeys, setAddedDictKeys] = useState<Record<string, boolean>>({});
  const [addingDictKey, setAddingDictKey] = useState<string | null>(null);

  const isMac = typeof navigator !== "undefined" && /Mac|iPhone|iPad/.test(navigator.platform);
  const shortcutLabel = isMac ? "⌘K" : "Ctrl K";

  const tabs = useMemo<GlobalSearchTab[]>(() => {
    const base: GlobalSearchTab[] = ["all", "subtitles", "conversations"];
    if (learningAvailable) base.push("learning", "dictionary");
    base.push("settings");
    return base;
  }, [learningAvailable]);

  const [trackedTab, setTrackedTab] = useState(search.tab);
  const [trackedOpen, setTrackedOpen] = useState(search.open);
  const [tabDirection, setTabDirection] = useState<"none" | "forward" | "backward">("none");

  if (search.open !== trackedOpen || search.tab !== trackedTab) {
    if (!search.open || !trackedOpen) {
      if (tabDirection !== "none") setTabDirection("none");
    } else if (search.tab !== trackedTab) {
      const prevIndex = tabs.indexOf(trackedTab);
      const nextIndex = tabs.indexOf(search.tab);
      setTabDirection(nextIndex >= prevIndex ? "forward" : "backward");
    }
    if (search.open !== trackedOpen) setTrackedOpen(search.open);
    if (search.tab !== trackedTab) setTrackedTab(search.tab);
  }

  const tabCountLabels = useMemo(
    () => tabs.map((tabId) => tabCountLabel(tabId, search)),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [
      search.conversationResults.length,
      search.dictionaryItems.length,
      search.hasQuery,
      search.learningItems.length,
      search.quickActionResults.length,
      search.settingsResults.length,
      search.subtitleHasMore,
      search.subtitleItems.length,
      tabs,
    ],
  );
  const countSignature = tabCountLabels.join("|");

  useLayoutEffect(() => {
    if (listRef.current) {
      listRef.current.scrollTop = 0;
      listRef.current.scrollLeft = 0;
    }
  }, [search.tab]);

  useLayoutEffect(() => {
    if (!mounted || !search.open) {
      hadIndicatorMeasurementRef.current = false;
      return;
    }
    const measure = () => {
      const activeEl = tabButtonRefs.current[search.tab];
      if (!activeEl) return;
      if (tabsRef.current && tabsRef.current.scrollWidth > tabsRef.current.clientWidth) {
        activeEl.scrollIntoView({ inline: "nearest", block: "nearest" });
      }
      const nextLeft = activeEl.offsetLeft;
      const nextWidth = activeEl.offsetWidth;
      const animated = hadIndicatorMeasurementRef.current;
      hadIndicatorMeasurementRef.current = true;
      setIndicator((current) => (
        current
        && current.left === nextLeft
        && current.width === nextWidth
        && current.animated === animated
          ? current
          : { left: nextLeft, width: nextWidth, animated }
      ));
    };
    measure();
    const container = tabsRef.current;
    if (!container || typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(measure);
    observer.observe(container);
    return () => observer.disconnect();
  }, [countSignature, mounted, search.open, search.tab]);

  useEffect(() => {
    keyboardNavRef.current = false;
    setActiveIndex(0);
    setExpandedDictKey(null);
  }, [search.query, search.tab, search.filters]);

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

  const pushRecent = useCallback((item: RecentSearchItem) => {
    if (clearRecentsTimerRef.current !== null) {
      window.clearTimeout(clearRecentsTimerRef.current);
      clearRecentsTimerRef.current = null;
      setClearingRecents(false);
    }
    setRecentItems((current) => recordRecentSearchItem(current, item));
  }, []);

  const clearRecents = useCallback(() => {
    if (clearingRecents) return;
    if (prefersReducedMotion()) {
      setRecentItems(clearRecentSearchItems());
      return;
    }
    setClearingRecents(true);
    clearRecentsTimerRef.current = window.setTimeout(() => {
      clearRecentsTimerRef.current = null;
      setRecentItems(clearRecentSearchItems());
      setClearingRecents(false);
    }, 220);
  }, [clearingRecents]);

  useEffect(() => {
    if (!search.open && clearRecentsTimerRef.current !== null) {
      window.clearTimeout(clearRecentsTimerRef.current);
      clearRecentsTimerRef.current = null;
      setRecentItems(clearRecentSearchItems());
      setClearingRecents(false);
    }
  }, [search.open]);

  useEffect(() => () => {
    if (clearRecentsTimerRef.current !== null) {
      window.clearTimeout(clearRecentsTimerRef.current);
      clearRecentsTimerRef.current = null;
    }
  }, []);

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

  const discoverEntries = useMemo(() => {
    if (!showHomeView) return [];
    const entries: Array<{ tab: GlobalSearchTab; icon: LucideIcon; titleKey: string; hintKey: string }> = [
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
          activate: () => {
            search.setTab(entry.tab);
            search.inputRef.current?.focus();
          },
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
          activate: () => {
            search.closeSearch(true);
            onQuickAction(action.id);
          },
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
    onQuickAction,
    search,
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

  const activeActionId = flatActions[activeIndex]?.id ?? null;

  useEffect(() => {
    if (!keyboardNavRef.current || !activeActionId || !listRef.current) return;
    keyboardNavRef.current = false;
    const container = listRef.current;
    const node = container.querySelector<HTMLElement>(`[data-result-id="${CSS.escape(activeActionId)}"]`);
    if (!node) return;
    const nodeRect = node.getBoundingClientRect();
    const containerRect = container.getBoundingClientRect();
    if (nodeRect.top < containerRect.top) {
      container.scrollTop -= containerRect.top - nodeRect.top + 6;
    } else if (nodeRect.bottom > containerRect.bottom) {
      container.scrollTop += nodeRect.bottom - containerRect.bottom + 6;
    }
  }, [activeActionId]);

  const trimmedQuery = search.query.trim();
  const hasAnyAsyncLoading = (showSubtitles && search.subtitleLoading)
    || (showLearning && search.learningLoading)
    || (showDictionary && search.dictionaryLoading);
  const hasAnyResults = flatActions.length > 0;

  const handleKeyDown = (event: React.KeyboardEvent) => {
    if (event.defaultPrevented) return;
    if (event.key === "Escape") {
      event.preventDefault();
      search.closeSearch(true);
      return;
    }
    if (!search.open) return;
    if (event.key === "ArrowDown" && flatActions.length > 0) {
      event.preventDefault();
      keyboardNavRef.current = true;
      setActiveIndex((current) => (current + 1) % flatActions.length);
      return;
    }
    if (event.key === "ArrowUp" && flatActions.length > 0) {
      event.preventDefault();
      keyboardNavRef.current = true;
      setActiveIndex((current) => (current - 1 + flatActions.length) % flatActions.length);
      return;
    }
    if (event.key === "Enter" && flatActions[activeIndex]) {
      const target = event.target as HTMLElement | null;
      if (target?.closest(".dropdown-field")) return;
      event.preventDefault();
      flatActions[activeIndex].activate();
      return;
    }
    if (event.key === "Tab" && event.target === search.inputRef.current) {
      event.preventDefault();
      const currentTabIndex = tabs.indexOf(search.tab);
      const delta = event.shiftKey ? -1 : 1;
      const nextTab = tabs[(currentTabIndex + delta + tabs.length) % tabs.length]!;
      search.setTab(nextTab);
    }
  };

  return (
    <>
      <div
        ref={barRef}
        className={`global-search-bar${search.open ? " is-open" : ""}${search.hasQuery || search.activeFilterCount > 0 ? " has-state" : ""}`}
        onKeyDown={handleKeyDown}
      >
        <Search className="global-search-bar-icon" size={14} aria-hidden="true" />
        <input
          ref={search.inputRef}
          type="search"
          value={search.query}
          aria-label={t("globalSearch.openLabel", { shortcut: shortcutLabel })}
          aria-expanded={search.open}
          aria-controls={mounted ? "global-search-popover" : undefined}
          placeholder={t("globalSearch.triggerPlaceholder")}
          onFocus={() => {
            if (!search.open) search.openSearch();
          }}
          onPointerDown={() => {
            if (!search.open) search.openSearch();
          }}
          onChange={(event) => {
            if (!search.open) search.openSearch();
            search.setQuery(event.target.value);
          }}
        />
        {search.query && (
          <button
            type="button"
            className="global-search-bar-clear"
            aria-label={t("conversations.clearSearch")}
            onClick={() => {
              search.setQuery("");
              search.inputRef.current?.focus();
            }}
          >
            <X size={13} />
          </button>
        )}
        {(search.open || search.activeFilterCount > 0) && (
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
        {!search.open && !search.query && search.activeFilterCount === 0 && (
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
            className="global-search-popover"
            onKeyDown={handleKeyDown}
          >
          <div
            ref={tabsRef}
            className={`global-search-tabs${indicator ? " has-indicator" : ""}`}
            role="tablist"
            aria-label={t("globalSearch.tabsLabel")}
          >
            {indicator && (
              <span
                className={`global-search-tab-indicator${indicator.animated ? " is-animated" : ""}`}
                aria-hidden="true"
                style={{
                  width: `${indicator.width}px`,
                  transform: `translateX(${indicator.left}px)`,
                }}
              />
            )}
            {tabs.map((tabId, index) => {
              const countLabel = tabCountLabels[index];
              const active = search.tab === tabId;
              return (
                <button
                  key={tabId}
                  ref={(node) => { tabButtonRefs.current[tabId] = node; }}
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

          <div className="global-search-body" ref={listRef}>
            <div key={search.tab} className="global-search-stage" data-direction={tabDirection}>
            {showHomeView ? (
              <>
                {visibleRecents.length > 0 && (
                  <div
                    className="motion-reveal global-search-recents-reveal"
                    data-open={!clearingRecents}
                    inert={clearingRecents}
                  >
                    <div className="motion-reveal-clip">
                      <section className="global-search-section">
                        <div className="global-search-section-header">
                          <span><Clock size={13} aria-hidden="true" />{t("globalSearch.sections.recentOpened")}</span>
                          <button
                            type="button"
                            className="global-search-clear-recents"
                            disabled={clearingRecents}
                            onClick={clearRecents}
                          >
                            <Trash2 size={11} aria-hidden="true" />
                            <span>{t("globalSearch.sections.clearRecent")}</span>
                          </button>
                        </div>
                    {visibleRecents.map((item) => {
                      const liveConversation = item.kind === "conversation"
                        ? conversationMap.get(item.conversationId)
                        : undefined;
                      const label = item.kind === "setting"
                        ? t(item.titleKey)
                        : liveConversation?.title || item.title;
                      const hint = item.kind === "setting"
                        ? item.pathKeys.map((key) => t(key)).join(" → ")
                        : item.kind === "subtitle"
                          ? item.subtitle || t("globalSearch.tabs.subtitles")
                          : item.kind === "conversation"
                            ? t("globalSearch.tabs.conversations")
                            : t("globalSearch.tabs.learning");
                      const ItemIcon = item.kind === "setting"
                        ? SETTINGS_CATEGORY_ICONS[item.category]
                        : item.kind === "subtitle"
                          ? Subtitles
                          : item.kind === "learning"
                            ? GraduationCap
                            : MessageSquare;
                      return (
                        <button
                          key={item.key}
                          type="button"
                          data-result-id={`rec:${item.key}`}
                          className={`global-search-item global-search-item-compact${activeActionId === `rec:${item.key}` ? " is-keyboard-active" : ""}`}
                          onClick={() => activateRecent(item)}
                        >
                          <span className="global-search-item-meta">
                            <strong>
                              <ItemIcon size={14} className="global-search-item-icon" aria-hidden="true" />
                              <span>{label}</span>
                            </strong>
                            <span className="global-search-item-hint">{hint}</span>
                          </span>
                        </button>
                      );
                    })}
                      </section>
                    </div>
                  </div>
                )}

                <section className="global-search-section">
                  <div className="global-search-section-header">
                    <span><Compass size={13} aria-hidden="true" />{t("globalSearch.sections.discover")}</span>
                  </div>
                  {discoverEntries.map((entry) => {
                    const DiscoverIcon = entry.icon;
                    return (
                      <button
                        key={entry.tab}
                        type="button"
                        data-result-id={`disc:${entry.tab}`}
                        className={`global-search-item global-search-item-compact${activeActionId === `disc:${entry.tab}` ? " is-keyboard-active" : ""}`}
                        onClick={() => {
                          search.setTab(entry.tab);
                          search.inputRef.current?.focus();
                        }}
                      >
                        <span className="global-search-item-meta">
                          <strong>
                            <DiscoverIcon size={14} className="global-search-item-icon" aria-hidden="true" />
                            <span>{t(entry.titleKey)}</span>
                          </strong>
                          <span className="global-search-item-hint">{t(entry.hintKey)}</span>
                        </span>
                      </button>
                    );
                  })}
                </section>
              </>
            ) : (
              <>
            {showSubtitles && search.subtitleFailed && (
              <InlineAlert tone="error" compact className="global-search-alert">
                {t("conversations.searchFailed")}
              </InlineAlert>
            )}

            {showSubtitles && (visibleSubtitles.length > 0 || (search.tab === "subtitles" && search.subtitleLoading)) && (
              <section className="global-search-section">
                <div className="global-search-section-header">
                  <span><Subtitles size={13} aria-hidden="true" />{t("globalSearch.tabs.subtitles")}</span>
                  {showAll && (search.subtitleItems.length > visibleSubtitles.length || search.subtitleHasMore) && (
                    <button type="button" onClick={() => search.setTab("subtitles")}>
                      {search.subtitleHasMore
                        ? t("globalSearch.viewAll")
                        : t("globalSearch.viewAllCount", { count: search.subtitleItems.length })}
                    </button>
                  )}
                </div>
                {search.subtitleLoading ? (
                  <p className="global-search-status" role="status">
                    <LoaderCircle className="spinning" size={14} />{t("conversations.searching")}
                  </p>
                ) : (
                  visibleSubtitles.map((hit) => (
                    <SubtitleResultRow
                      key={`${hit.subtitle.conversation_id ?? ""}:${hit.subtitle.id ?? hit.subtitle.created_at}`}
                      hit={hit}
                      query={trimmedQuery}
                      conversationTitle={hit.subtitle.conversation_id ? conversationMap.get(hit.subtitle.conversation_id)?.title : undefined}
                      locale={locale}
                      timeFormatPreference={timeFormatPreference}
                      active={activeActionId === `sub:${hit.subtitle.conversation_id ?? ""}:${hit.subtitle.id ?? ""}`}
                      onSelect={activateSubtitle}
                    />
                  ))
                )}
                {search.tab === "subtitles" && search.subtitleHasMore && !search.subtitleLoading && (
                  <button
                    type="button"
                    className="global-search-load-more"
                    disabled={search.subtitleLoadingMore}
                    onClick={() => void search.loadMoreSubtitles()}
                  >
                    {search.subtitleLoadingMore && <LoaderCircle className="spinning" size={13} />}
                    {t(search.subtitleLoadingMore ? "conversations.searching" : "conversations.searchMore")}
                  </button>
                )}
              </section>
            )}

            {showConversations && visibleConversations.length > 0 && (
              <section className="global-search-section">
                <div className="global-search-section-header">
                  <span><MessageSquare size={13} aria-hidden="true" />{t("globalSearch.tabs.conversations")}</span>
                  {showAll && search.conversationResults.length > visibleConversations.length && (
                    <button type="button" onClick={() => search.setTab("conversations")}>
                      {t("globalSearch.viewAllCount", { count: search.conversationResults.length })}
                    </button>
                  )}
                </div>
                {visibleConversations.map((conversation) => (
                  <button
                    key={conversation.id}
                    type="button"
                    data-result-id={`conv:${conversation.id}`}
                    className={`global-search-item${activeActionId === `conv:${conversation.id}` ? " is-keyboard-active" : ""}`}
                    onClick={() => activateConversation(conversation)}
                  >
                    <span className="global-search-item-meta">
                      <strong><HighlightedText text={conversation.title} query={trimmedQuery} /></strong>
                      <time>{conversationTime(conversation.startedAt, locale, t("date.today"), t("date.yesterday"), timeFormatPreference)}</time>
                    </span>
                    <span className="global-search-item-sub">
                      {t("conversations.subtitleCount", { count: conversation.subtitleCount })}
                    </span>
                  </button>
                ))}
              </section>
            )}

            {showLearning && (visibleLearning.length > 0 || (search.tab === "learning" && search.learningLoading)) && (
              <section className="global-search-section">
                <div className="global-search-section-header">
                  <span><GraduationCap size={13} aria-hidden="true" />{t("globalSearch.tabs.learning")}</span>
                  {showAll && search.learningItems.length > visibleLearning.length && (
                    <button type="button" onClick={() => search.setTab("learning")}>
                      {t("globalSearch.viewAllCount", { count: search.learningItems.length })}
                    </button>
                  )}
                </div>
                {search.learningLoading ? (
                  <p className="global-search-status" role="status">
                    <LoaderCircle className="spinning" size={14} />{t("conversations.searching")}
                  </p>
                ) : (
                  visibleLearning.map((item) => {
                    const title = item.selected_text || item.working_text;
                    const preview = item.source_translation || item.analysis_summary || "";
                    return (
                      <button
                        key={item.id}
                        type="button"
                        data-result-id={`learn:${item.id}`}
                        className={`global-search-item${activeActionId === `learn:${item.id}` ? " is-keyboard-active" : ""}`}
                        onClick={() => activateLearning(item)}
                      >
                        <span className="global-search-item-meta">
                          <strong><HighlightedText text={title} query={trimmedQuery} /></strong>
                          <span className="global-search-badge">{t(`learning.statuses.${item.status}`)}</span>
                        </span>
                        {preview && preview !== title && (
                          <span className="global-search-item-sub">
                            <HighlightedSnippet text={preview} query={trimmedQuery} />
                          </span>
                        )}
                      </button>
                    );
                  })
                )}
              </section>
            )}

            {showDictionary && (visibleDictionary.length > 0 || (search.tab === "dictionary" && search.dictionaryLoading)) && (
              <section className="global-search-section">
                <div className="global-search-section-header">
                  <span><BookOpen size={13} aria-hidden="true" />{t("globalSearch.tabs.dictionary")}</span>
                  {showAll && search.dictionaryItems.length > visibleDictionary.length && (
                    <button type="button" onClick={() => search.setTab("dictionary")}>
                      {t("globalSearch.viewAllCount", { count: search.dictionaryItems.length })}
                    </button>
                  )}
                </div>
                {search.dictionaryLoading ? (
                  <p className="global-search-status" role="status">
                    <LoaderCircle className="spinning" size={14} />{t("conversations.searching")}
                  </p>
                ) : (
                  visibleDictionary.map((entry, index) => {
                    const key = dictEntryKey(entry, index);
                    const expanded = expandedDictKey === key;
                    const added = Boolean(addedDictKeys[key]);
                    const adding = addingDictKey === key;
                    return (
                      <div
                        key={key}
                        data-result-id={`dict:${key}`}
                        className={`global-search-dict-card${activeActionId === `dict:${key}` ? " is-keyboard-active" : ""}`}
                      >
                        <button
                          type="button"
                          className="global-search-dict-trigger"
                          aria-expanded={expanded}
                          onClick={() => setExpandedDictKey(expanded ? null : key)}
                        >
                          <span className="global-search-item-meta">
                            <strong>
                              {entry.term}
                              {entry.reading && entry.reading !== entry.term ? ` (${entry.reading})` : ""}
                            </strong>
                            {entry.dictionary && <span className="global-search-badge">{entry.dictionary}</span>}
                          </span>
                          <span className={`global-search-item-sub${expanded ? " is-expanded" : ""}`}>
                            {entry.definition}
                          </span>
                        </button>
                        <div
                          className="motion-reveal global-search-dict-reveal"
                          data-open={expanded}
                        >
                          <div className="motion-reveal-clip">
                            <div className="global-search-dict-actions">
                              <button
                                type="button"
                                className="secondary-button"
                                tabIndex={expanded ? 0 : -1}
                                onClick={() => {
                                  void navigator.clipboard?.writeText(`${entry.term}: ${entry.definition}`);
                                  setCopiedDictKey(key);
                                  window.setTimeout(() => setCopiedDictKey((c) => (c === key ? null : c)), 1400);
                                }}
                              >
                                {copiedDictKey === key ? <Check size={12} /> : <Copy size={12} />}
                                <span>{t(copiedDictKey === key ? "globalSearch.copied" : "globalSearch.copy")}</span>
                              </button>
                              {onCollectDictionaryEntry && (
                                <button
                                  type="button"
                                  className="secondary-button"
                                  tabIndex={expanded ? 0 : -1}
                                  disabled={adding || added}
                                  onClick={() => {
                                    setAddingDictKey(key);
                                    void onCollectDictionaryEntry(entry)
                                      .then(() => setAddedDictKeys((prev) => ({ ...prev, [key]: true })))
                                      .finally(() => setAddingDictKey((c) => (c === key ? null : c)));
                                  }}
                                >
                                  {added ? <Check size={12} /> : <Plus size={12} />}
                                  <span>{t(added ? "learning.actions.added" : "learning.actions.add")}</span>
                                </button>
                              )}
                            </div>
                          </div>
                        </div>
                      </div>
                    );
                  })
                )}
              </section>
            )}

            {showSettings && (visibleSettings.length > 0 || visibleQuickActions.length > 0) && (
              <section className="global-search-section">
                <div className="global-search-section-header">
                  <span><SettingsIcon size={13} aria-hidden="true" />{t("globalSearch.tabs.settings")}</span>
                </div>
                {visibleQuickActions.map((action) => {
                  const ActionIcon = QUICK_ACTION_ICONS[action.id];
                  return (
                    <button
                      key={action.id}
                      type="button"
                      data-result-id={`act:${action.id}`}
                      className={`global-search-item global-search-item-compact${activeActionId === `act:${action.id}` ? " is-keyboard-active" : ""}`}
                      onClick={() => {
                        search.closeSearch(true);
                        onQuickAction(action.id);
                      }}
                    >
                      <span className="global-search-item-meta">
                        <strong>
                          <ActionIcon size={14} className="global-search-item-icon" aria-hidden="true" />
                          <HighlightedText text={t(action.titleKey)} query={trimmedQuery} />
                        </strong>
                        <span className="global-search-badge">{t("globalSearch.quickAction")}</span>
                      </span>
                    </button>
                  );
                })}
                {visibleSettings.map((setting) => {
                  const CategoryIcon = SETTINGS_CATEGORY_ICONS[setting.category];
                  const breadcrumb = setting.pathKeys.map((key) => t(key)).join(" → ");
                  return (
                    <button
                      key={setting.id}
                      type="button"
                      data-result-id={`set:${setting.id}`}
                      className={`global-search-item global-search-item-compact${activeActionId === `set:${setting.id}` ? " is-keyboard-active" : ""}`}
                      onClick={() => activateSetting(setting)}
                    >
                      <span className="global-search-item-meta">
                        <strong>
                          <CategoryIcon size={14} className="global-search-item-icon" aria-hidden="true" />
                          <HighlightedText text={t(setting.titleKey)} query={trimmedQuery} />
                        </strong>
                        <span className="global-search-badge">
                          <HighlightedText text={breadcrumb} query={trimmedQuery} />
                        </span>
                      </span>
                      {setting.descriptionKey && (
                        <span className="global-search-item-sub">
                          <HighlightedText text={t(setting.descriptionKey)} query={trimmedQuery} />
                        </span>
                      )}
                    </button>
                  );
                })}
              </section>
            )}

            {!hasAnyAsyncLoading && !hasAnyResults && (
              hasTabSearchInput ? (
                <p className="global-search-empty">
                  <SearchX size={16} aria-hidden="true" />
                  <span>{t("conversations.searchEmpty")}</span>
                </p>
              ) : (
                <p className="global-search-empty">
                  <Search size={15} aria-hidden="true" />
                  <span>{t(`globalSearch.emptyPrompt.${search.tab}`)}</span>
                </p>
              )
            )}
              </>
            )}
            </div>
          </div>
          </div>
        </div>,
        document.body,
      )}
    </>
  );
}

const SubtitleResultRow = memo(function SubtitleResultRow({
  hit,
  query,
  conversationTitle,
  locale,
  timeFormatPreference,
  active,
  onSelect,
}: {
  hit: SubtitleSearchHit;
  query: string;
  conversationTitle?: string;
  locale: string;
  timeFormatPreference: ReturnType<typeof useTimeFormat>["timeFormatPreference"];
  active: boolean;
  onSelect: (hit: SubtitleSearchHit) => void;
}) {
  const { t } = useTranslation();
  const matchedTranslation = hit.subtitle.translations.find(
    (translation) => translation.text === hit.matched_text,
  );
  const speakerName = hit.subtitle.speaker?.display_name || hit.subtitle.speaker?.user_id;
  const sourceKey = hit.subtitle.source ?? "speaker";

  return (
    <button
      type="button"
      data-result-id={`sub:${hit.subtitle.conversation_id ?? ""}:${hit.subtitle.id ?? ""}`}
      disabled={hit.subtitle.id === null || !hit.subtitle.conversation_id}
      className={`global-search-item${active ? " is-keyboard-active" : ""}`}
      onClick={() => onSelect(hit)}
    >
      <span className="global-search-item-meta">
        <strong>{conversationTitle ?? t("conversations.untitled")}</strong>
        <span className="global-search-item-tags">
          {speakerName && <span className="global-search-badge">{speakerName}</span>}
          <span className="global-search-badge">{t(`globalSearch.sources.${sourceKey}`)}</span>
          {hit.subtitle.language && (
            <span className="global-search-badge">{hit.subtitle.language.toUpperCase()}</span>
          )}
          <time>{timestamp(hit.subtitle.created_at, locale, timeFormatPreference)}</time>
        </span>
      </span>
      <span
        className="global-search-item-match"
        lang={contentLanguageTag(
          hit.matched_field === "original"
            ? hit.subtitle.language
            : matchedTranslation?.target_language,
        )}
      >
        <HighlightedSnippet text={hit.matched_text} query={query} />
      </span>
      {hit.matched_field === "translation" && (
        <span className="global-search-item-sub" lang={contentLanguageTag(hit.subtitle.language)}>
          {hit.subtitle.text}
        </span>
      )}
    </button>
  );
});

function renderHighlightedParts(
  text: string,
  ranges: ReadonlyArray<{ start: number; end: number }>,
) {
  if (!ranges.length) return text;
  const parts: Array<{ text: string; mark: boolean }> = [];
  let cursor = 0;
  for (const range of ranges) {
    if (range.start > cursor) parts.push({ text: text.slice(cursor, range.start), mark: false });
    parts.push({ text: text.slice(range.start, range.end), mark: true });
    cursor = range.end;
  }
  if (cursor < text.length) parts.push({ text: text.slice(cursor), mark: false });
  return (
    <>
      {parts.map((part, index) => (
        part.mark ? <mark key={index}>{part.text}</mark> : <Fragment key={index}>{part.text}</Fragment>
      ))}
    </>
  );
}

function HighlightedText({ text, query }: { text: string; query: string }) {
  return renderHighlightedParts(text, subtitleSearchMatchRanges(text, query));
}

function HighlightedSnippet({ text, query }: { text: string; query: string }) {
  const maxLength = 150;
  const ranges = subtitleSearchMatchRanges(text, query);
  if (text.length <= maxLength) {
    return renderHighlightedParts(text, ranges);
  }
  const first = ranges[0];
  if (!first) {
    return <>{text.slice(0, maxLength).trimEnd()}…</>;
  }
  const leadContext = Math.floor(maxLength * 0.35);
  let start = Math.max(0, first.start - leadContext);
  let end = start + maxLength;
  if (end > text.length) {
    end = text.length;
    start = Math.max(0, end - maxLength);
  }
  const sliced = text.slice(start, end);
  const shiftedRanges: Array<{ start: number; end: number }> = [];
  for (const r of ranges) {
    if (r.end <= start || r.start >= end) continue;
    shiftedRanges.push({
      start: Math.max(0, r.start - start),
      end: Math.min(sliced.length, r.end - start),
    });
  }
  return (
    <>
      {start > 0 && "…"}
      {renderHighlightedParts(sliced, shiftedRanges)}
      {end < text.length && "…"}
    </>
  );
}

function dictEntryKey(entry: DictionaryEntry, index: number): string {
  return `${entry.dictionary ?? ""}:${entry.term}:${entry.reading ?? ""}:${index}`;
}

function tabCountLabel(tab: GlobalSearchTab, search: GlobalSearchController): string | null {
  switch (tab) {
    case "subtitles": {
      const count = search.subtitleItems.length;
      if (count <= 0) return null;
      return search.subtitleHasMore ? `${count}+` : String(count);
    }
    case "conversations":
      return search.conversationResults.length > 0 ? String(search.conversationResults.length) : null;
    case "learning":
      return search.learningItems.length > 0 ? String(search.learningItems.length) : null;
    case "dictionary":
      return search.dictionaryItems.length > 0 ? String(search.dictionaryItems.length) : null;
    case "settings": {
      if (!search.hasQuery) return null;
      const count = search.settingsResults.length + search.quickActionResults.length;
      return count > 0 ? String(count) : null;
    }
    default:
      return null;
  }
}
