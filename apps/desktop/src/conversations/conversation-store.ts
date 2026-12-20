import { useCallback, useRef, useSyncExternalStore } from "react";
import { useTranslation } from "react-i18next";

import { catalogConversation, sameCoreConversation } from "./conversation-state";
import {
  conversationsFromCatalog,
  type ConversationCatalog,
  type ConversationSummary,
  type CoreConversation,
} from "./conversations";

type Listener = () => void;

const EMPTY_CONVERSATIONS: ConversationSummary[] = [];

const nullCatalogSnapshot = (): ConversationCatalog | null => null;
const nullIdSnapshot = (): string | null => null;
const noopSubscribe = () => () => undefined;

let currentCatalog: ConversationCatalog | null = null;
let currentSelectedConversationId: string | null = null;

const catalogListeners = new Set<Listener>();
const selectedIdListeners = new Set<Listener>();

function notify(listeners: Set<Listener>): void {
  for (const listener of listeners) listener();
}

export function getConversationCatalog(): ConversationCatalog | null {
  return currentCatalog;
}

export function publishConversationCatalog(next: ConversationCatalog | null): boolean {
  if (next === currentCatalog) return false;
  currentCatalog = next;
  notify(catalogListeners);
  return true;
}

export function subscribeConversationCatalog(listener: Listener): () => void {
  catalogListeners.add(listener);
  return () => {
    catalogListeners.delete(listener);
  };
}

export function getSelectedConversationId(): string | null {
  return currentSelectedConversationId;
}

export function publishSelectedConversationId(next: string | null): boolean {
  if (next === currentSelectedConversationId) return false;
  currentSelectedConversationId = next;
  notify(selectedIdListeners);
  return true;
}

export function subscribeSelectedConversationId(listener: Listener): () => void {
  selectedIdListeners.add(listener);
  return () => {
    selectedIdListeners.delete(listener);
  };
}

export function resetConversationStore(): void {
  publishConversationCatalog(null);
  publishSelectedConversationId(null);
}

export function useConversationCatalogValue(enabled = true): ConversationCatalog | null {
  return useSyncExternalStore(
    enabled ? subscribeConversationCatalog : noopSubscribe,
    enabled ? getConversationCatalog : nullCatalogSnapshot,
    nullCatalogSnapshot,
  );
}

export function useConversationCatalogSelector<T>(
  selector: (catalog: ConversationCatalog | null) => T,
  isEqual: (previous: T, next: T) => boolean = Object.is,
  enabled = true,
): T {
  const selectorRef = useRef(selector);
  const isEqualRef = useRef(isEqual);
  selectorRef.current = selector;
  isEqualRef.current = isEqual;
  const cacheRef = useRef<{
    hasValue: boolean;
    catalog: ConversationCatalog | null;
    selector: (catalog: ConversationCatalog | null) => T;
    value: T;
  }>({
    hasValue: false,
    catalog: null,
    selector,
    value: undefined as T,
  });

  const getSnapshot = useCallback(() => {
    const catalog = enabled ? getConversationCatalog() : null;
    const currentSelector = selectorRef.current;
    const cached = cacheRef.current;
    if (cached.hasValue && cached.catalog === catalog && cached.selector === currentSelector) {
      return cached.value;
    }
    const next = currentSelector(catalog);
    if (cached.hasValue && isEqualRef.current(cached.value, next)) {
      cached.catalog = catalog;
      cached.selector = currentSelector;
      return cached.value;
    }
    cacheRef.current = {
      hasValue: true,
      catalog,
      selector: currentSelector,
      value: next,
    };
    return next;
  }, [enabled]);

  return useSyncExternalStore(
    enabled ? subscribeConversationCatalog : noopSubscribe,
    getSnapshot,
    getSnapshot,
  );
}

export function useSelectedConversationId(enabled = true): string | null {
  return useSyncExternalStore(
    enabled ? subscribeSelectedConversationId : noopSubscribe,
    enabled ? getSelectedConversationId : nullIdSnapshot,
    nullIdSnapshot,
  );
}

export function useConversationSummaries(enabled = true): ConversationSummary[] {
  const { t, i18n } = useTranslation();
  const catalog = useConversationCatalogValue(enabled);
  const untitled = t("conversations.untitled");
  const newConversation = t("conversations.new");
  const locale = i18n.resolvedLanguage ?? "";
  const cacheRef = useRef<{
    enabled: boolean;
    catalog: ConversationCatalog | null;
    locale: string;
    untitled: string;
    newConversation: string;
    value: ConversationSummary[];
  }>({
    enabled: false,
    catalog: null,
    locale: "",
    untitled: "",
    newConversation: "",
    value: EMPTY_CONVERSATIONS,
  });

  const cached = cacheRef.current;
  if (
    cached.enabled === enabled
    && cached.catalog === catalog
    && cached.locale === locale
    && cached.untitled === untitled
    && cached.newConversation === newConversation
  ) {
    return cached.value;
  }
  const value = !enabled || catalog === null
    ? EMPTY_CONVERSATIONS
    : conversationsFromCatalog(
      catalog,
      { untitled, newConversation },
      cached.value,
    );
  cacheRef.current = {
    enabled,
    catalog,
    locale,
    untitled,
    newConversation,
    value,
  };
  return value;
}

function sameOptionalCoreConversation(
  previous: CoreConversation | undefined,
  next: CoreConversation | undefined,
): boolean {
  if (previous === next) return true;
  if (!previous || !next) return false;
  return sameCoreConversation(previous, next);
}

export function useConversationSummary(
  conversationId: string | null,
  enabled = true,
): ConversationSummary | undefined {
  const { t, i18n } = useTranslation();
  const coreConversation = useConversationCatalogSelector(
    (catalog) => (conversationId ? catalogConversation(catalog, conversationId) : undefined),
    sameOptionalCoreConversation,
    enabled && conversationId !== null,
  );
  const untitled = t("conversations.untitled");
  const newConversation = t("conversations.new");
  const locale = i18n.resolvedLanguage ?? "";
  const cacheRef = useRef<{
    enabled: boolean;
    coreConversation: CoreConversation | undefined;
    locale: string;
    untitled: string;
    newConversation: string;
    list: ConversationSummary[];
  }>({
    enabled: false,
    coreConversation: undefined,
    locale: "",
    untitled: "",
    newConversation: "",
    list: [],
  });

  const cached = cacheRef.current;
  if (
    cached.enabled === enabled
    && cached.coreConversation === coreConversation
    && cached.locale === locale
    && cached.untitled === untitled
    && cached.newConversation === newConversation
  ) {
    return cached.list[0];
  }
  const list = !enabled || !coreConversation
    ? []
    : conversationsFromCatalog(
      { conversations: [coreConversation] },
      { untitled, newConversation },
      cached.list,
    );
  cacheRef.current = {
    enabled,
    coreConversation,
    locale,
    untitled,
    newConversation,
    list,
  };
  return list[0];
}
