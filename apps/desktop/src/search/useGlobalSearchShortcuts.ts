import { useEffect } from "react";

import type { Page } from "../shared/protocol/lookup";
import type { GlobalSearchOpenOptions } from "./types";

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
}
