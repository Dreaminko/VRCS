import { useRef } from "react";
import { useTranslation } from "react-i18next";

import {
  createExternalStore,
  useStoreSelector,
  useStoreValue,
  type StoreListener,
} from "../shared/external-store";
import { catalogConversation, sameCoreConversation } from "./conversation-state";
import {
  conversationsFromCatalog,
  type ConversationCatalog,
  type ConversationSummary,
  type CoreConversation,
} from "./conversations";

const EMPTY_CONVERSATIONS: ConversationSummary[] = [];
const nullCatalogSnapshot = (): ConversationCatalog | null => null;

const catalogStore = createExternalStore<ConversationCatalog | null>(null);
const selectedIdStore = createExternalStore<string | null>(null);

export function getConversationCatalog(): ConversationCatalog | null {
  return catalogStore.get();
}

export function publishConversationCatalog(next: ConversationCatalog | null): boolean {
  return catalogStore.publish(next);
}

export function subscribeConversationCatalog(listener: StoreListener): () => void {
  return catalogStore.subscribe(listener);
}

export function getSelectedConversationId(): string | null {
  return selectedIdStore.get();
}

export function publishSelectedConversationId(next: string | null): boolean {
  return selectedIdStore.publish(next);
}

export function subscribeSelectedConversationId(listener: StoreListener): () => void {
  return selectedIdStore.subscribe(listener);
}

export function resetConversationStore(): void {
  catalogStore.reset();
  selectedIdStore.reset();
}

export function useConversationCatalogValue(enabled = true): ConversationCatalog | null {
  return useStoreValue(catalogStore, {
    enabled,
    disabledValue: nullCatalogSnapshot,
  });
}

export function useConversationCatalogSelector<T>(
  selector: (catalog: ConversationCatalog | null) => T,
  isEqual: (previous: T, next: T) => boolean = Object.is,
  enabled = true,
): T {
  return useStoreSelector(catalogStore, selector, {
    isEqual,
    enabled,
    disabledState: nullCatalogSnapshot,
  });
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
