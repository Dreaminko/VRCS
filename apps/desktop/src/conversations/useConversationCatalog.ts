import { useCallback, useEffect, useRef, useState } from "react";

import {
  getLatestCatalogEventSequence,
  subscribeCoreCatalogEvents,
  subscribeCoreStreamResync,
} from "../core-client/useCoreEventStream";
import { conversationsApi } from "./api";
import {
  activeConversationId,
  applyConversationDeleted,
  applyConversationUpdated,
  catalogConversation,
  reconcileCatalogAfterRequest,
  reconcileConversationCatalog,
  selectedConversationIdForCatalog,
} from "./conversation-state";
import type {
  ConversationCatalog,
  ConversationIcon,
} from "./conversations";
import type { ConversationCatalogEvent } from "../subtitles/subtitle-stream";

type SelectionMode = "active" | "preserve";

export function useConversationCatalog({
  coreReady,
  openConversation,
  openConversationAt,
  reportError,
  clearErrorFrom,
}: {
  coreReady: boolean;
  openConversation: (conversationId: string | null) => Promise<void>;
  openConversationAt: (conversationId: string, subtitleId: number) => Promise<void>;
  reportError: (reason: unknown, fallbackKey: string, source?: string) => void;
  clearErrorFrom: (source: string) => void;
}) {
  const [catalog, setCatalog] = useState<ConversationCatalog | null>(null);
  const [selectedConversationId, setSelectedConversationId] = useState<string | null>(null);
  const catalogRef = useRef<ConversationCatalog | null>(catalog);
  const appliedCatalogSequenceRef = useRef(0);
  const inFlightRequestsRef = useRef(0);
  const pendingEventsRef = useRef<ConversationCatalogEvent[]>([]);
  const selectedConversationIdRef = useRef(selectedConversationId);
  catalogRef.current = catalog;
  selectedConversationIdRef.current = selectedConversationId;

  const commitCatalog = useCallback(async (
    nextCatalog: ConversationCatalog,
    selectionMode: SelectionMode,
  ) => {
    const reconciled = reconcileConversationCatalog(catalogRef.current, nextCatalog);
    const currentId = selectedConversationIdRef.current;
    const nextId = selectionMode === "active"
      ? activeConversationId(reconciled)
      : selectedConversationIdForCatalog(reconciled, currentId);
    if (reconciled !== catalogRef.current) {
      catalogRef.current = reconciled;
      setCatalog(reconciled);
    }
    if (nextId === currentId) return;
    selectedConversationIdRef.current = nextId;
    setSelectedConversationId(nextId);
    await openConversation(nextId);
  }, [openConversation]);

  const applyCatalogEvent = useCallback((event: ConversationCatalogEvent) => {
    if (inFlightRequestsRef.current > 0) {
      if (event.type === "conversation_catalog") {
        pendingEventsRef.current = [event];
      } else {
        pendingEventsRef.current.push(event);
      }
    }
    if (event.sequence <= appliedCatalogSequenceRef.current) return;
    appliedCatalogSequenceRef.current = event.sequence;

    const previous = catalogRef.current;
    let next: ConversationCatalog | null = previous;
    if (event.type === "conversation_catalog") {
      next = reconcileConversationCatalog(previous, event.catalog);
    } else if (event.type === "conversation_updated") {
      next = applyConversationUpdated(previous, event.conversation);
    } else if (event.type === "conversation_deleted") {
      next = applyConversationDeleted(previous, event.id);
    }

    if (next === null) return;
    if (next !== previous) {
      catalogRef.current = next;
      setCatalog(next);
    }
    clearErrorFrom("conversation-catalog");

    const currentId = selectedConversationIdRef.current;
    const nextId = selectedConversationIdForCatalog(next, currentId);
    if (nextId !== currentId) {
      selectedConversationIdRef.current = nextId;
      setSelectedConversationId(nextId);
      void openConversation(nextId);
    }
  }, [clearErrorFrom, openConversation]);

  const beginRequest = useCallback((): number => {
    inFlightRequestsRef.current += 1;
    return getLatestCatalogEventSequence();
  }, []);

  const finishRequest = useCallback((
    response: ConversationCatalog,
    requestStartSequence: number,
  ): ConversationCatalog => {
    const events = pendingEventsRef.current;
    inFlightRequestsRef.current = Math.max(0, inFlightRequestsRef.current - 1);
    const latestEvent = events.at(-1);
    if (latestEvent && latestEvent.sequence > requestStartSequence) {
      appliedCatalogSequenceRef.current = Math.max(
        appliedCatalogSequenceRef.current,
        latestEvent.sequence,
      );
    }
    const resolved = reconcileCatalogAfterRequest(response, requestStartSequence, events);
    if (inFlightRequestsRef.current === 0) {
      pendingEventsRef.current = [];
    }
    return resolved;
  }, []);

  const abortRequest = useCallback(() => {
    inFlightRequestsRef.current = Math.max(0, inFlightRequestsRef.current - 1);
    if (inFlightRequestsRef.current === 0) {
      pendingEventsRef.current = [];
    }
  }, []);

  useEffect(() => {
    if (!coreReady) {
      catalogRef.current = null;
      setCatalog(null);
      setSelectedConversationId(null);
      selectedConversationIdRef.current = null;
      inFlightRequestsRef.current = 0;
      pendingEventsRef.current = [];
      appliedCatalogSequenceRef.current = getLatestCatalogEventSequence();
      return;
    }

    let cancelled = false;
    const loadCatalog = async () => {
      const requestStartSequence = beginRequest();
      try {
        const response = await conversationsApi.conversations();
        if (cancelled) {
          abortRequest();
          return;
        }
        await commitCatalog(
          finishRequest(response, requestStartSequence),
          "preserve",
        );
        clearErrorFrom("conversation-catalog");
      } catch (reason) {
        abortRequest();
        if (!cancelled) {
          reportError(reason, "errors.core.connect", "conversation-catalog");
        }
      }
    };
    const unsubscribeCatalog = subscribeCoreCatalogEvents((event) => {
      if (!cancelled) applyCatalogEvent(event);
    });
    const unsubscribeResync = subscribeCoreStreamResync(() => {
      if (!cancelled) void loadCatalog();
    });
    void loadCatalog();
    return () => {
      cancelled = true;
      unsubscribeCatalog();
      unsubscribeResync();
    };
  }, [
    abortRequest,
    applyCatalogEvent,
    beginRequest,
    clearErrorFrom,
    commitCatalog,
    coreReady,
    finishRequest,
    reportError,
  ]);

  const selectConversation = useCallback((id: string) => {
    if (!catalogConversation(catalogRef.current, id) || id === selectedConversationIdRef.current) return;
    selectedConversationIdRef.current = id;
    setSelectedConversationId(id);
    void openConversation(id);
  }, [openConversation]);

  const selectConversationAt = useCallback((id: string, subtitleId: number) => {
    if (!catalogConversation(catalogRef.current, id)) return;
    selectedConversationIdRef.current = id;
    setSelectedConversationId(id);
    void openConversationAt(id, subtitleId);
  }, [openConversationAt]);

  const createConversation = useCallback(async (): Promise<boolean> => {
    const requestStartSequence = beginRequest();
    try {
      const response = await conversationsApi.createConversation();
      await commitCatalog(
        finishRequest(response, requestStartSequence),
        "active",
      );
      clearErrorFrom("conversation-catalog");
      return true;
    } catch (reason) {
      abortRequest();
      reportError(reason, "errors.operation", "conversation-catalog");
      return false;
    }
  }, [abortRequest, beginRequest, clearErrorFrom, commitCatalog, finishRequest, reportError]);

  const updateConversation = useCallback(async (
    id: string,
    input: { custom_title?: string | null; icon?: ConversationIcon | null },
  ) => {
    if (!catalogConversation(catalogRef.current, id)) return;
    const requestStartSequence = beginRequest();
    try {
      const response = await conversationsApi.updateConversation(id, input);
      await commitCatalog(
        finishRequest(response, requestStartSequence),
        "preserve",
      );
      clearErrorFrom("conversation-catalog");
    } catch (reason) {
      abortRequest();
      reportError(reason, "errors.operation", "conversation-catalog");
    }
  }, [abortRequest, beginRequest, clearErrorFrom, commitCatalog, finishRequest, reportError]);

  const deleteConversation = useCallback(async (id: string) => {
    if (!catalogConversation(catalogRef.current, id)) return;
    const requestStartSequence = beginRequest();
    try {
      const response = await conversationsApi.deleteConversation(id);
      await commitCatalog(
        finishRequest(response, requestStartSequence),
        "preserve",
      );
      clearErrorFrom("conversation-catalog");
    } catch (reason) {
      abortRequest();
      reportError(reason, "errors.subtitles.delete_failed", "conversation-catalog");
    }
  }, [abortRequest, beginRequest, clearErrorFrom, commitCatalog, finishRequest, reportError]);

  const generateTitle = useCallback(async (id: string, regenerate: boolean) => {
    const requestStartSequence = beginRequest();
    try {
      const response = await conversationsApi.generateTitle(id, regenerate);
      await commitCatalog(finishRequest(response, requestStartSequence), "preserve");
      clearErrorFrom("conversation-title");
    } catch (reason) {
      abortRequest();
      reportError(reason, "errors.operation", "conversation-title");
    }
  }, [abortRequest, beginRequest, clearErrorFrom, commitCatalog, finishRequest, reportError]);

  const generateSummary = useCallback(async (id: string, regenerate: boolean) => {
    const requestStartSequence = beginRequest();
    try {
      const response = await conversationsApi.generateSummary(id, regenerate);
      await commitCatalog(finishRequest(response, requestStartSequence), "preserve");
      clearErrorFrom("conversation-summary");
    } catch (reason) {
      abortRequest();
      reportError(reason, "errors.operation", "conversation-summary");
    }
  }, [abortRequest, beginRequest, clearErrorFrom, commitCatalog, finishRequest, reportError]);

  return {
    catalog,
    selectedConversationId,
    selectConversation,
    selectConversationAt,
    createConversation,
    updateConversation,
    deleteConversation,
    generateTitle,
    generateSummary,
  };
}
