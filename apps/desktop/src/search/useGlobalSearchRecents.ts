import { useCallback, useEffect, useRef, useState } from "react";

import { prefersReducedMotion } from "../shared/app-motion";
import {
  clearRecentSearchItems,
  loadRecentSearchItems,
  recordRecentSearchItem,
  type RecentSearchItem,
} from "./recent-items";

export function useGlobalSearchRecents(open: boolean) {
  const clearRecentsTimerRef = useRef<number | null>(null);
  const [recentItems, setRecentItems] = useState<RecentSearchItem[]>(() => loadRecentSearchItems());
  const [clearingRecents, setClearingRecents] = useState(false);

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
    if (!open && clearRecentsTimerRef.current !== null) {
      window.clearTimeout(clearRecentsTimerRef.current);
      clearRecentsTimerRef.current = null;
      setRecentItems(clearRecentSearchItems());
      setClearingRecents(false);
    }
  }, [open]);

  useEffect(() => () => {
    if (clearRecentsTimerRef.current !== null) {
      window.clearTimeout(clearRecentsTimerRef.current);
      clearRecentsTimerRef.current = null;
    }
  }, []);

  return {
    recentItems,
    clearingRecents,
    pushRecent,
    clearRecents,
  };
}
