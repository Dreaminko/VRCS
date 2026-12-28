import { useCallback, useState, type Dispatch, type RefObject, type SetStateAction } from "react";

import { getCurrentHealth } from "../core-client/health-store";
import type { DictionaryEntry } from "../dictionary/types";
import { learningApi } from "../learning/api";
import type { GlobalSearchOpenOptions, QuickActionId } from "../search/types";
import type { ApiSettingsTab } from "../settings/sections/ApiSettingsSection";
import type { SettingsCategory } from "../settings/settings-types";
import {
  applyPlayerProximity,
  applyPlayerSourceAction,
  applyPlayerSourceMode,
  applyPlayerViewPriority,
} from "../subtitles/player-controls";
import { openDesktopVision } from "../vision/api";
import type { Page } from "../shared/protocol/lookup";
import type { AppWorkspace } from "./useAppWorkspace";
import type { SettingsNavigationTarget } from "./useNativeMenuBridge";

export function useDesktopShellActions({
  page,
  workspace,
  setPage,
  guardPageLeave,
  setSettingsInitialCategory,
  setSettingsNavigation,
  openGlobalSearchRef,
  chatboxButtonRef,
}: {
  page: Page;
  workspace: AppWorkspace;
  setPage: (page: Page) => void;
  guardPageLeave?: (nextPage: Page, onProceed: () => void) => void;
  setSettingsInitialCategory: (category: SettingsCategory) => void;
  setSettingsNavigation: Dispatch<SetStateAction<SettingsNavigationTarget | null>>;
  openGlobalSearchRef: RefObject<((options?: GlobalSearchOpenOptions) => void) | null>;
  chatboxButtonRef: RefObject<HTMLButtonElement | null>;
}) {
  const runPageTransition = useCallback(
    (nextPage: Page, onProceed: () => void) => {
      if (guardPageLeave) {
        guardPageLeave(nextPage, onProceed);
        return;
      }
      onProceed();
    },
    [guardPageLeave],
  );
  const {
    runtime,
    compact,
    conversations,
    learning,
    selection,
    settings,
    chatbox,
    onboarding,
  } = workspace;

  const [visionOpenError, setVisionOpenError] = useState(false);

  const openVision = useCallback(() => {
    setVisionOpenError(false);
    void openDesktopVision().catch(() => setVisionOpenError(true));
  }, []);

  const openTitleSettings = useCallback(() => {
    runPageTransition("settings", () => {
      setSettingsNavigation(null);
      setSettingsInitialCategory("api");
      setPage("settings");
    });
  }, [runPageTransition, setPage, setSettingsInitialCategory, setSettingsNavigation]);

  const openModelAssignments = useCallback(() => {
    runPageTransition("settings", () => {
      selection.clear();
      runtime.clearErrorFrom("settings");
      setSettingsInitialCategory("api");
      setSettingsNavigation((current) => ({
        category: "api",
        apiTab: "models",
        token: (current?.token ?? 0) + 1,
      }));
      setPage("settings");
    });
  }, [runPageTransition, runtime.clearErrorFrom, selection.clear, setPage, setSettingsInitialCategory, setSettingsNavigation]);

  const openApiProfiles = useCallback(() => {
    runPageTransition("settings", () => {
      selection.clear();
      runtime.clearErrorFrom("settings");
      setSettingsInitialCategory("api");
      setSettingsNavigation((current) => ({
        category: "api",
        apiTab: "profiles",
        token: (current?.token ?? 0) + 1,
      }));
      setPage("settings");
    });
  }, [runPageTransition, runtime.clearErrorFrom, selection.clear, setPage, setSettingsInitialCategory, setSettingsNavigation]);

  const openLocalModels = useCallback(() => {
    runPageTransition("settings", () => {
      selection.clear();
      runtime.clearErrorFrom("settings");
      setSettingsInitialCategory("api");
      setSettingsNavigation((current) => ({
        category: "api",
        apiTab: "local",
        token: (current?.token ?? 0) + 1,
      }));
      setPage("settings");
    });
  }, [runPageTransition, runtime.clearErrorFrom, selection.clear, setPage, setSettingsInitialCategory, setSettingsNavigation]);

  const openRecognition = useCallback(() => {
    runPageTransition("settings", () => {
      selection.clear();
      setSettingsInitialCategory("recognition");
      setSettingsNavigation((current) => ({ category: "recognition", token: (current?.token ?? 0) + 1 }));
      setPage("settings");
    });
  }, [runPageTransition, selection.clear, setPage, setSettingsInitialCategory, setSettingsNavigation]);

  const handlePlayerSource = useCallback(
    (action: Parameters<typeof applyPlayerSourceAction>[1], speaker: Parameters<typeof applyPlayerSourceAction>[2]) =>
      settings.update((current) => applyPlayerSourceAction(current, action, speaker)),
    [settings.update],
  );

  const handlePlayerSourceMode = useCallback(
    (mode: Parameters<typeof applyPlayerSourceMode>[1]) =>
      settings.update((current) => applyPlayerSourceMode(current, mode)),
    [settings.update],
  );

  const handleProximityChange = useCallback(
    (radius_m: number) => settings.update((current) => applyPlayerProximity(current, radius_m)),
    [settings.update],
  );

  const handleViewPriorityChange = useCallback(
    (enabled: boolean, horizontal_fov_deg: number) =>
      settings.update((current) => applyPlayerViewPriority(current, enabled, horizontal_fov_deg)),
    [settings.update],
  );

  const handleClearSettingsError = useCallback(
    () => runtime.clearErrorFrom("settings"),
    [runtime.clearErrorFrom],
  );

  const handleStartOnboarding = useCallback(() => {
    if (getCurrentHealth()?.capture_requested) return;
    onboarding.restart();
  }, [onboarding.restart]);

  const selectConversation = useCallback((id: string) => {
    conversations.selectConversation(id);
    selection.clear();
  }, [conversations.selectConversation, selection.clear]);

  const selectConversationAt = useCallback((conversationId: string, subtitleId: number) => {
    conversations.selectConversationAt(conversationId, subtitleId);
    selection.clear();
  }, [conversations.selectConversationAt, selection.clear]);

  const createConversation = useCallback(async () => {
    if (await conversations.createConversation()) selection.clear();
  }, [conversations.createConversation, selection.clear]);

  const toggleConversationSidebar = useCallback(() => {
    const nextOpen = !conversations.sidebarOpen;
    if (nextOpen && typeof window !== "undefined" && window.innerWidth <= 680) {
      chatbox.close();
    }
    conversations.setSidebarOpen(nextOpen);
  }, [chatbox.close, conversations.setSidebarOpen, conversations.sidebarOpen]);

  const openChatbox = useCallback(() => {
    selection.clear();
    chatbox.show();
  }, [chatbox.show, selection.clear]);

  const closeChatbox = useCallback(() => {
    chatbox.close();
    requestAnimationFrame(() => chatboxButtonRef.current?.focus());
  }, [chatbox.close, chatboxButtonRef]);

  const handleGlobalOpenConversation = useCallback((conversationId: string) => {
    runPageTransition("live", () => {
      setPage("live");
      selectConversation(conversationId);
    });
  }, [runPageTransition, selectConversation, setPage]);

  const handleSelectHoverPlayer = useCallback((conversationId: string, speakerId: string) => {
    runPageTransition("live", () => {
      setPage("live");
      selectConversation(conversationId);
      openGlobalSearchRef.current?.({
        tab: "subtitles",
        currentConversationOnly: true,
        speakerId,
        filtersOpen: true,
        query: "",
      });
    });
  }, [openGlobalSearchRef, runPageTransition, selectConversation, setPage]);

  const handleGlobalOpenSubtitle = useCallback((conversationId: string, subtitleId: number) => {
    runPageTransition("live", () => {
      setPage("live");
      selectConversationAt(conversationId, subtitleId);
    });
  }, [runPageTransition, selectConversationAt, setPage]);

  const handleGlobalOpenLearning = useCallback((itemId: number) => {
    runPageTransition("learning", () => {
      selection.clear();
      learning.actions.openLearningItem(itemId);
    });
  }, [learning.actions, runPageTransition, selection]);

  const handleGlobalOpenSettings = useCallback((
    category: SettingsCategory,
    apiTab?: ApiSettingsTab,
    highlightText?: string,
  ) => {
    runPageTransition("settings", () => {
      selection.clear();
      setSettingsInitialCategory(category);
      setSettingsNavigation((current) => ({
        category,
        apiTab,
        highlightText,
        token: (current?.token ?? 0) + 1,
      }));
      setPage("settings");
    });
  }, [runPageTransition, selection, setPage, setSettingsInitialCategory, setSettingsNavigation]);

  const handleGlobalQuickAction = useCallback((action: QuickActionId) => {
    if (action === "newConversation") {
      runPageTransition("live", () => {
        setPage("live");
        void createConversation();
      });
      return;
    }
    if (action === "toggleChatbox") {
      if (page !== "live") {
        runPageTransition("live", () => {
          setPage("live");
          openChatbox();
        });
      } else if (chatbox.open) {
        closeChatbox();
      } else {
        openChatbox();
      }
      return;
    }
    if (action === "enterCompact") {
      void compact.enterCompact();
    }
  }, [chatbox.open, closeChatbox, compact, createConversation, openChatbox, page, runPageTransition, setPage]);

  const handleCollectDictionaryEntry = useCallback(async (entry: DictionaryEntry) => {
    const item = await learningApi.createLearningItem({
      kind: "word",
      source_text: entry.term,
      working_text: entry.term,
      selected_text: entry.term,
      source_translation: null,
      source_language: entry.language || null,
      source_subtitle_ids: [],
      dictionary_entries: [entry],
    });
    learning.workspace.applyItem?.(item, false);
  }, [learning.workspace]);

  return {
    visionOpenError,
    setVisionOpenError,
    openVision,
    openTitleSettings,
    openModelAssignments,
    openApiProfiles,
    openLocalModels,
    openRecognition,
    handlePlayerSource,
    handlePlayerSourceMode,
    handleProximityChange,
    handleViewPriorityChange,
    handleClearSettingsError,
    handleStartOnboarding,
    selectConversation,
    selectConversationAt,
    createConversation,
    toggleConversationSidebar,
    openChatbox,
    closeChatbox,
    handleGlobalOpenConversation,
    handleSelectHoverPlayer,
    handleGlobalOpenSubtitle,
    handleGlobalOpenLearning,
    handleGlobalOpenSettings,
    handleGlobalQuickAction,
    handleCollectDictionaryEntry,
  };
}
