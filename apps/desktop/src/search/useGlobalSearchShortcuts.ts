import { useEffect } from "react";

import type { Page } from "../shared/protocol/lookup";
import type { GlobalSearchOpenOptions } from "./types";

export function resolveGlobalSearchShortcut(
  event: Pick<KeyboardEvent, "ctrlKey" | "metaKey" | "altKey" | "key">,
  context: {
    page: Page;
    learningAvailable: boolean;
    selectedConversationId?: string;
  },
): GlobalSearchOpenOptions | null {
  if (!(event.ctrlKey || event.metaKey) || event.altKey) return null;
  const key = event.key.toLocaleLowerCase();
  if (key === "k") {
    return { tab: "all" };
  }
  if (key === "f") {
    if (context.page === "learning" && context.learningAvailable) {
      return { tab: "learning" };
    }
    if (context.page === "settings") {
      return { tab: "settings" };
    }
    return {
      tab: "subtitles",
      currentConversationOnly: Boolean(context.selectedConversationId),
    };
  }
  return null;
}

export function useGlobalSearchShortcuts({
  enabled,
  open,
  page,
  learningAvailable,
  selectedConversationId,
  openSearch,
  closeSearch,
}: {
  enabled: boolean;
  open: boolean;
  page: Page;
  learningAvailable: boolean;
  selectedConversationId?: string;
  openSearch: (options?: GlobalSearchOpenOptions) => void;
  closeSearch: (blurInput?: boolean) => void;
}) {
  // Global keyboard shortcuts: Ctrl/Cmd+K for global search, Ctrl/Cmd+F for contextual tab.
  useEffect(() => {
    if (!enabled) return;
    const onKeyDown = (event: KeyboardEvent) => {
      const options = resolveGlobalSearchShortcut(event, {
        page,
        learningAvailable,
        selectedConversationId,
      });
      if (!options) return;
      event.preventDefault();
      if (event.key.toLocaleLowerCase() === "k" && open) {
        closeSearch(true);
        return;
      }
      openSearch(options);
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [closeSearch, enabled, learningAvailable, open, openSearch, page, selectedConversationId]);
}
