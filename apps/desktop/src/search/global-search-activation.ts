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

export function mergePendingGlobalSearchOptions(
  current: GlobalSearchOpenOptions | null,
  next?: GlobalSearchOpenOptions,
  draftQuery?: string,
): GlobalSearchOpenOptions {
  const merged: GlobalSearchOpenOptions = {
    ...(current ?? {}),
    ...(next ?? {}),
  };
  if (next?.query !== undefined) {
    merged.query = next.query;
  } else if (merged.query === undefined && draftQuery) {
    merged.query = draftQuery;
  }
  return merged;
}
