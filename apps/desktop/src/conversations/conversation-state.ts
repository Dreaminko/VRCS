import type { Subtitle } from "../subtitles/types";
import {
  SUBTITLE_HISTORY_PAGE_SIZE,
  type ConversationCatalogEvent,
} from "../subtitles/subtitle-stream.ts";
import type { ConversationCatalog, CoreConversation } from "./conversations";

export type ConversationSwitchDirection = "up" | "down" | "neutral";

export function conversationSwitchDirection(
  orderedIds: readonly string[],
  fromId: string | null | undefined,
  toId: string | null | undefined,
): ConversationSwitchDirection {
  if (!fromId || !toId || fromId === toId) return "neutral";
  const fromIndex = orderedIds.indexOf(fromId);
  const toIndex = orderedIds.indexOf(toId);
  if (fromIndex < 0 || toIndex < 0 || fromIndex === toIndex) return "neutral";
  return toIndex > fromIndex ? "down" : "up";
}

export interface CachedConversationPage {
  items: Subtitle[];
  hasOlder: boolean;
  nextBeforeId: number | null;
}

export const MAX_CACHED_CONVERSATIONS = 4;
export const MAX_CACHED_CONVERSATION_ITEMS = SUBTITLE_HISTORY_PAGE_SIZE;

function trimCachedConversationPage(page: CachedConversationPage): CachedConversationPage {
  if (page.items.length <= MAX_CACHED_CONVERSATION_ITEMS) return page;
  const items = page.items.slice(0, MAX_CACHED_CONVERSATION_ITEMS);
  let oldestRetainedId: number | null = null;
  for (let index = items.length - 1; index >= 0; index -= 1) {
    const id = items[index]?.id ?? null;
    if (id !== null) {
      oldestRetainedId = id;
      break;
    }
  }
  return {
    items,
    hasOlder: true,
    nextBeforeId: oldestRetainedId ?? page.nextBeforeId,
  };
}

export function conversationViewKey(
  conversationId: string | null,
  focusedSubtitleId: number | null = null,
): string | null {
  if (conversationId === null) return null;
  return focusedSubtitleId === null
    ? `${conversationId}:latest`
    : `${conversationId}:at:${focusedSubtitleId}`;
}

export function getCachedConversationPage(
  cache: Map<string, CachedConversationPage>,
  conversationId: string,
): CachedConversationPage | undefined {
  const entry = cache.get(conversationId);
  if (!entry) return undefined;
  cache.delete(conversationId);
  cache.set(conversationId, entry);
  return entry;
}

export function setCachedConversationPage(
  cache: Map<string, CachedConversationPage>,
  conversationId: string,
  page: CachedConversationPage,
): void {
  cache.delete(conversationId);
  cache.set(conversationId, trimCachedConversationPage(page));
  while (cache.size > MAX_CACHED_CONVERSATIONS) {
    const oldestKey = cache.keys().next().value;
    if (oldestKey === undefined) break;
    cache.delete(oldestKey);
  }
}

export function updateCachedConversationPage(
  cache: Map<string, CachedConversationPage>,
  conversationId: string,
  updater: (items: Subtitle[]) => Subtitle[],
): void {
  const entry = cache.get(conversationId);
  if (!entry) return;
  const nextItems = updater(entry.items);
  if (nextItems !== entry.items) {
    cache.set(conversationId, trimCachedConversationPage({ ...entry, items: nextItems }));
  }
}

export function replaceCachedConversationItems(
  cache: Map<string, CachedConversationPage>,
  conversationId: string,
  items: Subtitle[],
): void {
  const entry = cache.get(conversationId);
  if (!entry || entry.items === items) return;
  cache.set(conversationId, trimCachedConversationPage({ ...entry, items }));
}

export function normalizeConversationTitle(value: string) {
  return Array.from(value.replace(/\s+/g, " ").trim()).slice(0, 40).join("");
}

export function activeConversationId(catalog: ConversationCatalog): string | null {
  return catalog.conversations.find((conversation) => conversation.active)?.id
    ?? catalog.conversations[0]?.id
    ?? null;
}

export function catalogConversation(
  catalog: ConversationCatalog | null,
  id: string,
): CoreConversation | undefined {
  return catalog?.conversations.find((conversation) => conversation.id === id);
}

export function selectedConversationIdForCatalog(
  catalog: ConversationCatalog,
  currentId: string | null,
): string | null {
  return currentId && catalogConversation(catalog, currentId)
    ? currentId
    : activeConversationId(catalog);
}

export function catalogAfterRequest(
  response: ConversationCatalog,
  requestStartSequence: number,
  latestEvent: { sequence: number; catalog: ConversationCatalog } | null,
): ConversationCatalog {
  return latestEvent && latestEvent.sequence > requestStartSequence
    ? latestEvent.catalog
    : response;
}

export function sameCoreConversation(
  a: CoreConversation,
  b: CoreConversation,
): boolean {
  return a.id === b.id
    && a.started_at === b.started_at
    && a.ended_at === b.ended_at
    && a.automatic_title === b.automatic_title
    && (a.summary_title ?? null) === (b.summary_title ?? null)
    && (a.summary_icon ?? null) === (b.summary_icon ?? null)
    && (a.title_generation_status ?? "idle") === (b.title_generation_status ?? "idle")
    && (a.title_generation_error_code ?? null) === (b.title_generation_error_code ?? null)
    && (a.summary_text ?? null) === (b.summary_text ?? null)
    && (a.summary_generation_status ?? "idle") === (b.summary_generation_status ?? "idle")
    && (a.summary_generation_error_code ?? null) === (b.summary_generation_error_code ?? null)
    && a.custom_title === b.custom_title
    && a.icon === b.icon
    && a.subtitle_count === b.subtitle_count
    && a.updated_at === b.updated_at
    && a.active === b.active;
}

export function reconcileConversationCatalog(
  previous: ConversationCatalog | null,
  next: ConversationCatalog,
): ConversationCatalog {
  if (previous === null) return next;
  const previousById = new Map(
    previous.conversations.map((conversation) => [conversation.id, conversation]),
  );
  let allReused = previous.conversations.length === next.conversations.length;
  const conversations = next.conversations.map((conversation, index) => {
    const prev = previousById.get(conversation.id);
    if (prev && sameCoreConversation(prev, conversation)) {
      if (allReused && previous.conversations[index] !== prev) {
        allReused = false;
      }
      return prev;
    }
    allReused = false;
    return conversation;
  });
  return allReused ? previous : { conversations };
}

export function applyConversationUpdated(
  previous: ConversationCatalog | null,
  conversation: CoreConversation,
): ConversationCatalog | null {
  if (previous === null) return null;
  const index = previous.conversations.findIndex((item) => item.id === conversation.id);
  if (index >= 0) {
    if (sameCoreConversation(previous.conversations[index], conversation)) {
      return previous;
    }
    const nextConversations = previous.conversations.slice();
    nextConversations[index] = conversation;
    return { conversations: nextConversations };
  }
  return { conversations: [conversation, ...previous.conversations] };
}

export function applyConversationDeleted(
  previous: ConversationCatalog | null,
  id: string,
): ConversationCatalog | null {
  if (previous === null) return null;
  const index = previous.conversations.findIndex((item) => item.id === id);
  if (index < 0) return previous;
  const nextConversations = previous.conversations.slice();
  nextConversations.splice(index, 1);
  return { conversations: nextConversations };
}

export function reconcileCatalogAfterRequest(
  response: ConversationCatalog,
  requestStartSequence: number,
  events: readonly ConversationCatalogEvent[],
): ConversationCatalog {
  let resolved = response;
  for (const event of events) {
    if (event.sequence <= requestStartSequence) continue;
    if (event.type === "conversation_catalog") {
      resolved = event.catalog;
    } else if (event.type === "conversation_updated") {
      resolved = applyConversationUpdated(resolved, event.conversation) ?? resolved;
    } else if (event.type === "conversation_deleted") {
      resolved = applyConversationDeleted(resolved, event.id) ?? resolved;
    }
  }
  return resolved;
}
