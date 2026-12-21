import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { prefersReducedMotion } from "../shared/app-motion";
import { useUndoToast } from "../shared/ui/UndoToast";
import {
  clearRecentSearchItems,
  loadRecentSearchItems,
  recordRecentSearchItem,
  restoreRecentSearchItems,
  type RecentSearchItem,
} from "./recent-items";

export function useGlobalSearchRecents(open: boolean) {
  const { t } = useTranslation();
  const { showUndoToast } = useUndoToast();
  const clearRecentsTimerRef = useRef<number | null>(null);
  const pendingSnapshotRef = useRef<RecentSearchItem[] | null>(null);
  const [recentItems, setRecentItems] = useState<RecentSearchItem[]>(() => loadRecentSearchItems());
  const recentItemsRef = useRef(recentItems);
  recentItemsRef.current = recentItems;
  const [clearingRecents, setClearingRecents] = useState(false);

  const commitClear = useCallback((snapshot: RecentSearchItem[]) => {
    const empty = clearRecentSearchItems();
    recentItemsRef.current = empty;
    setRecentItems(empty);
    if (snapshot.length === 0) return;
    showUndoToast({
      message: t("globalSearch.sections.recentClearedToast"),
      onUndo: () => {
        if (clearRecentsTimerRef.current !== null) {
          window.clearTimeout(clearRecentsTimerRef.current);
          clearRecentsTimerRef.current = null;
          pendingSnapshotRef.current = null;
          setClearingRecents(false);
        }
        const restored = restoreRecentSearchItems(recentItemsRef.current, snapshot);
        recentItemsRef.current = restored;
        setRecentItems(restored);
      },
    });
  }, [showUndoToast, t]);

  const pushRecent = useCallback((item: RecentSearchItem) => {
    if (clearRecentsTimerRef.current !== null) {
      window.clearTimeout(clearRecentsTimerRef.current);
      clearRecentsTimerRef.current = null;
      pendingSnapshotRef.current = null;
      setClearingRecents(false);
    }
    setRecentItems((current) => {
      const next = recordRecentSearchItem(current, item);
      recentItemsRef.current = next;
      return next;
    });
  }, []);

  const clearRecents = useCallback(() => {
    if (clearingRecents) return;
    const snapshot = recentItemsRef.current.slice();
    if (snapshot.length === 0) return;
    if (prefersReducedMotion()) {
      commitClear(snapshot);
      return;
    }
    pendingSnapshotRef.current = snapshot;
    setClearingRecents(true);
    clearRecentsTimerRef.current = window.setTimeout(() => {
      clearRecentsTimerRef.current = null;
      const cleared = pendingSnapshotRef.current ?? snapshot;
      pendingSnapshotRef.current = null;
      commitClear(cleared);
      setClearingRecents(false);
    }, 220);
  }, [clearingRecents, commitClear]);

  useEffect(() => {
    if (!open && clearRecentsTimerRef.current !== null) {
      window.clearTimeout(clearRecentsTimerRef.current);
      clearRecentsTimerRef.current = null;
      const cleared = pendingSnapshotRef.current ?? recentItemsRef.current.slice();
      pendingSnapshotRef.current = null;
      commitClear(cleared);
      setClearingRecents(false);
    }
  }, [commitClear, open]);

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
