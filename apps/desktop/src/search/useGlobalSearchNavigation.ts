import { useEffect, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent } from "react";

import type { DictionaryEntry } from "../dictionary/types";
import { isImeComposingEvent } from "../shared/lib/ime.ts";
import type { GlobalSearchController } from "./useGlobalSearch";
import type { GlobalSearchTab } from "./types";

export type FlatResultAction = {
  id: string;
  activate: () => void;
};

export function dictEntryKey(entry: DictionaryEntry, index: number): string {
  return `${entry.dictionary ?? ""}:${entry.term}:${entry.reading ?? ""}:${index}`;
}

export type TabCountSearchSlice = Pick<
  GlobalSearchController,
  | "subtitleItems"
  | "subtitleHasMore"
  | "conversationResults"
  | "learningItems"
  | "dictionaryItems"
  | "hasQuery"
  | "settingsResults"
  | "quickActionResults"
>;

export function tabCountLabel(tab: GlobalSearchTab, search: TabCountSearchSlice): string | null {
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

export interface UseGlobalSearchNavigationOptions {
  search: GlobalSearchController;
  mounted: boolean;
  tabsHidden?: boolean;
  learningAvailable: boolean;
  showHomeView: boolean;
  flatActions: readonly FlatResultAction[];
}

export function useGlobalSearchNavigation({
  search,
  mounted,
  tabsHidden = false,
  learningAvailable,
  showHomeView,
  flatActions,
}: UseGlobalSearchNavigationOptions) {
  const listRef = useRef<HTMLDivElement>(null);
  const tabsRef = useRef<HTMLDivElement>(null);
  const tabButtonRefs = useRef<Partial<Record<GlobalSearchTab, HTMLButtonElement | null>>>({});
  const hadIndicatorMeasurementRef = useRef(false);
  const keyboardNavRef = useRef(false);
  const [indicator, setIndicator] = useState<{ left: number; width: number; animated: boolean } | null>(null);
  const [activeIndex, setActiveIndex] = useState(0);

  const tabs = useMemo<GlobalSearchTab[]>(() => {
    const base: GlobalSearchTab[] = ["all", "subtitles", "conversations"];
    if (learningAvailable) base.push("learning", "dictionary");
    base.push("settings");
    return base;
  }, [learningAvailable]);

  const [trackedTab, setTrackedTab] = useState(search.tab);
  const [trackedOpen, setTrackedOpen] = useState(search.open);
  const [trackedShowHomeView, setTrackedShowHomeView] = useState(showHomeView);
  const [tabDirection, setTabDirection] = useState<"none" | "forward" | "backward">("none");

  if (
    search.open !== trackedOpen
    || search.tab !== trackedTab
    || showHomeView !== trackedShowHomeView
  ) {
    if (!search.open || !trackedOpen) {
      if (tabDirection !== "none") setTabDirection("none");
    } else if (search.tab !== trackedTab) {
      const prevIndex = tabs.indexOf(trackedTab);
      const nextIndex = tabs.indexOf(search.tab);
      setTabDirection(nextIndex >= prevIndex ? "forward" : "backward");
    } else if (showHomeView !== trackedShowHomeView) {
      if (tabDirection !== "none") setTabDirection("none");
    }
    if (search.open !== trackedOpen) setTrackedOpen(search.open);
    if (search.tab !== trackedTab) setTrackedTab(search.tab);
    if (showHomeView !== trackedShowHomeView) setTrackedShowHomeView(showHomeView);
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
    if (!mounted || !search.open || tabsHidden) {
      hadIndicatorMeasurementRef.current = false;
      if (!mounted || tabsHidden) {
        setIndicator((current) => (current === null ? current : null));
      }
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
    let rafId: number | null = null;
    if (hadIndicatorMeasurementRef.current) {
      measure();
    } else {
      // On initial open, `.global-search-tab.is-active` already paints the pill background;
      // defer measuring until after the first frame paints so open does not force sync reflow.
      rafId = window.requestAnimationFrame(measure);
    }
    const container = tabsRef.current;
    if (!container || typeof ResizeObserver === "undefined") {
      return () => {
        if (rafId !== null) window.cancelAnimationFrame(rafId);
      };
    }
    const observer = new ResizeObserver(measure);
    observer.observe(container);
    return () => {
      if (rafId !== null) window.cancelAnimationFrame(rafId);
      observer.disconnect();
    };
  }, [countSignature, mounted, search.open, search.tab, tabsHidden]);

  useEffect(() => {
    keyboardNavRef.current = false;
    setActiveIndex(0);
  }, [search.query, search.tab, search.filters]);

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

  const handleKeyDown = (event: KeyboardEvent) => {
    if (event.defaultPrevented || isImeComposingEvent(event)) return;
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
      if (target?.closest(".dropdown-field, .inline-alert-action")) return;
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

  return {
    tabs,
    tabDirection,
    tabCountLabels,
    indicator,
    listRef,
    tabsRef,
    tabButtonRefs,
    flatActions,
    activeActionId,
    handleKeyDown,
  };
}
