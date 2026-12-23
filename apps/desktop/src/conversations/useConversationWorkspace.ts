import { useCallback, useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";

import { conversationsApi } from "./api";
import {
  conversationExportFileName,
  formatConversationExport,
  resolveExportConversationTitle,
  type ConversationExportFormat,
} from "./conversation-export";
import { saveConversationExportFile } from "./conversation-export-io";
import { normalizeConversationTitle } from "./conversation-state";
import { normalizeConversationSidebarWidth } from "./conversation-sidebar-width";
import type { ConversationIcon } from "./conversations";
import { useConversationCatalog } from "./useConversationCatalog";
import { currentTimeFormatPreference } from "../shared/time-format";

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
  playerName,
  reportError,
  clearErrorFrom,
}: {
  coreReady: boolean;
  openedConversationId: string | null;
  openConversation: (conversationId: string | null) => Promise<void>;
  openConversationAt: (conversationId: string, subtitleId: number) => Promise<void>;
  hasOlderSubtitles: boolean;
  playerName?: string;
  reportError: (reason: unknown, fallbackKey: string, source?: string) => void;
  clearErrorFrom: (source: string) => void;
}) {
  const { t, i18n } = useTranslation();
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

  const exportConversation = useCallback(async (
    id: string,
    format: ConversationExportFormat,
  ): Promise<boolean> => {
    try {
      const payload = await conversationsApi.exportConversation(id);
      const locale = i18n.resolvedLanguage ?? "en-US";
      const labels = {
        untitled: t("conversations.untitled"),
        newConversation: t("conversations.new"),
        microphoneMe: t("live.microphoneMe"),
        speakerOther: t("live.speakerOther"),
        chatboxTitle: t("chatbox.title"),
        speakerNumber: (number: number) => t("live.speakerNumber", { number }),
        trackNumber: (number: number) => t("live.trackNumber", { number }),
        enteredWorld: (name: string) => t("live.enteredWorld", { name }),
        metaStarted: t("conversations.export.metaStarted"),
        metaEnded: t("conversations.export.metaEnded"),
        metaMessages: t("conversations.export.metaMessages"),
        metaSummary: t("conversations.export.metaSummary"),
      };
      const title = resolveExportConversationTitle(payload.conversation, labels);
      const contents = formatConversationExport(payload, format, {
        locale,
        timeFormat: currentTimeFormatPreference(),
        playerName,
        labels,
      });
      const defaultName = conversationExportFileName(title, format);
      const saved = await saveConversationExportFile(defaultName, format, contents);
      clearErrorFrom("conversation-export");
      return saved;
    } catch (reason) {
      reportError(reason, "errors.conversations.export_failed", "conversation-export");
      return false;
    }
  }, [clearErrorFrom, i18n.resolvedLanguage, playerName, reportError, t]);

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
    exportConversation,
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
    exportConversation,
    renameConversation,
    resetConversationCustomization,
    selectedConversationHasOlder,
    setConversationIcon,
    sidebarOpen,
    sidebarWidth,
  ]);
}
