import { useCallback, useEffect, useMemo, useState } from "react";

import { normalizeConversationTitle } from "./conversation-state";
import { normalizeConversationSidebarWidth } from "./conversation-sidebar-width";
import type { ConversationIcon } from "./conversations";
import { useConversationCatalog } from "./useConversationCatalog";

const SIDEBAR_OPEN_KEY = "vrcs.conversation-sidebar-open";
const SIDEBAR_WIDTH_KEY = "vrcs.conversation-sidebar-width";

function initialSidebarWidth(): number {
  return normalizeConversationSidebarWidth(localStorage.getItem(SIDEBAR_WIDTH_KEY));
}

export function useConversationWorkspace({
  coreReady,
  openedConversationId,
  openConversation,
  openConversationAt,
  hasOlderSubtitles,
  reportError,
  clearErrorFrom,
}: {
  coreReady: boolean;
  openedConversationId: string | null;
  openConversation: (conversationId: string | null) => Promise<void>;
  openConversationAt: (conversationId: string, subtitleId: number) => Promise<void>;
  hasOlderSubtitles: boolean;
  reportError: (reason: unknown, fallbackKey: string, source?: string) => void;
  clearErrorFrom: (source: string) => void;
}) {
  const [sidebarOpen, setSidebarOpen] = useState(
    () => localStorage.getItem(SIDEBAR_OPEN_KEY) !== "false",
  );
  const [sidebarWidth, setSidebarWidth] = useState(initialSidebarWidth);
  const catalogState = useConversationCatalog({
    coreReady,
    openConversation,
    openConversationAt,
    reportError,
    clearErrorFrom,
  });
  const selectedConversationHasOlder = Boolean(
    openedConversationId !== null && hasOlderSubtitles,
  );

  useEffect(() => {
    localStorage.setItem(SIDEBAR_OPEN_KEY, String(sidebarOpen));
  }, [sidebarOpen]);

  useEffect(() => {
    const timer = window.setTimeout(() => {
      localStorage.setItem(SIDEBAR_WIDTH_KEY, String(sidebarWidth));
    }, 120);
    return () => window.clearTimeout(timer);
  }, [sidebarWidth]);

  const renameConversation = useCallback((id: string, value: string) => {
    const title = normalizeConversationTitle(value);
    if (title) void catalogState.updateConversation(id, { custom_title: title });
  }, [catalogState.updateConversation]);

  const setConversationIcon = useCallback((id: string, icon: ConversationIcon | null) => {
    void catalogState.updateConversation(id, { icon });
  }, [catalogState.updateConversation]);

  const resetConversationCustomization = useCallback((id: string) => {
    void catalogState.updateConversation(id, {
      custom_title: null,
      icon: null,
    });
  }, [catalogState.updateConversation]);

  return useMemo(() => ({
    activeConversationId: catalogState.activeConversationId,
    selectedConversationId: catalogState.selectedConversationId,
    sidebarOpen,
    setSidebarOpen,
    sidebarWidth,
    setSidebarWidth,
    selectConversation: catalogState.selectConversation,
    selectConversationAt: catalogState.selectConversationAt,
    createConversation: catalogState.createConversation,
    renameConversation,
    setConversationIcon,
    resetConversationCustomization,
    deleteConversation: catalogState.deleteConversation,
    generateTitle: catalogState.generateTitle,
    generateSummary: catalogState.generateSummary,
    selectedConversationHasOlder,
  }), [
    catalogState.activeConversationId,
    catalogState.createConversation,
    catalogState.deleteConversation,
    catalogState.generateSummary,
    catalogState.generateTitle,
    catalogState.selectConversation,
    catalogState.selectConversationAt,
    catalogState.selectedConversationId,
    renameConversation,
    resetConversationCustomization,
    selectedConversationHasOlder,
    setConversationIcon,
    sidebarOpen,
    sidebarWidth,
  ]);
}
