import { useEffect, useRef, type Dispatch, type RefObject, type SetStateAction } from "react";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

import { useHealthSelector } from "../core-client/health-store";
import type { GlobalSearchOpenOptions } from "../search/types";
import type { ApiSettingsTab } from "../settings/sections/ApiSettingsSection";
import type { SettingsCategory } from "../settings/settings-types";
import type { Page } from "../shared/protocol/lookup";
import { exportErrorReport } from "../shared/diagnostics";
import {
  DEFAULT_INTERFACE_SCALE,
  INTERFACE_SCALE_STEP,
  normalizeInterfaceScale,
} from "../shared/interface-scale";
import type { AppWorkspace } from "./useAppWorkspace";

export type SettingsNavigationTarget = {
  category: SettingsCategory;
  apiTab?: ApiSettingsTab;
  highlightText?: string;
  token: number;
};

type NativeMenuState = {
  onboardingComplete: boolean;
  coreReady: boolean;
  page: Page;
  captureRunning: boolean;
  captureAvailable: boolean;
  ocrAvailable: boolean;
  visionAvailable: boolean;
  learningAvailable: boolean;
  automationAvailable: boolean;
  chatboxAvailable: boolean;
  chatboxOpen: boolean;
  sidebarOpen: boolean;
  compactActive: boolean;
  compactLocked: boolean;
  interfaceScale: number;
  updaterAvailable: boolean;
};

export function useNativeMenuBridge({
  page,
  setPage,
  setSettingsInitialCategory,
  setSettingsNavigation,
  openGlobalSearchRef,
  pendingSearchRef,
  workspace,
}: {
  page: Page;
  setPage: (page: Page) => void;
  setSettingsInitialCategory: (category: SettingsCategory) => void;
  setSettingsNavigation: Dispatch<SetStateAction<SettingsNavigationTarget | null>>;
  openGlobalSearchRef: RefObject<((options?: GlobalSearchOpenOptions) => void) | null>;
  pendingSearchRef: RefObject<GlobalSearchOpenOptions | null>;
  workspace: AppWorkspace;
}): void {
  const onboardingComplete = workspace.onboarding.status === "complete";
  const settingsValue = workspace.settings.value;
  const screenshotAvailable = workspace.runtime.capabilities.desktop?.screenshot.available === true;
  const compactActive = onboardingComplete && workspace.compact.compact;
  const compactLocked = workspace.compact.locked;
  const captureRunning = useHealthSelector((health) => health?.capture_requested ?? false);
  const learningAvailable = Boolean(settingsValue?.features.learning);
  const automationAvailable = Boolean(settingsValue?.features.automation);
  const chatboxAvailable = settingsValue !== null;
  const ocrAvailable = Boolean(
    settingsValue?.features.ocr
    && settingsValue.ocr.master_enabled
    && settingsValue.ocr.desktop_enabled
    && screenshotAvailable,
  );
  const visionAvailable = Boolean(
    settingsValue?.features.visual_question_answering
    && settingsValue.vision.enabled
    && settingsValue.vision.desktop_enabled
    && screenshotAvailable,
  );

  const statePayload: NativeMenuState = {
    onboardingComplete,
    coreReady: workspace.runtime.ready,
    page,
    captureRunning,
    captureAvailable: workspace.capture.available,
    ocrAvailable,
    visionAvailable,
    learningAvailable,
    automationAvailable,
    chatboxAvailable,
    chatboxOpen: workspace.chatbox.open,
    sidebarOpen: workspace.conversations.sidebarOpen,
    compactActive,
    compactLocked,
    interfaceScale: workspace.settings.interfaceScale,
    updaterAvailable: workspace.integrations.updater.buildInfo?.updaterAvailable ?? false,
  };

  const lastStateJsonRef = useRef<string>("");
  useEffect(() => {
    if (!isTauri()) return;
    const json = JSON.stringify(statePayload);
    if (json === lastStateJsonRef.current) return;
    lastStateJsonRef.current = json;
    void invoke("update_native_menu_state", { state: statePayload }).catch((reason) => {
      console.warn("Failed to sync native menu state", reason);
    });
  }, [
    statePayload.onboardingComplete,
    statePayload.coreReady,
    statePayload.page,
    statePayload.captureRunning,
    statePayload.captureAvailable,
    statePayload.ocrAvailable,
    statePayload.visionAvailable,
    statePayload.learningAvailable,
    statePayload.automationAvailable,
    statePayload.chatboxAvailable,
    statePayload.chatboxOpen,
    statePayload.sidebarOpen,
    statePayload.compactActive,
    statePayload.compactLocked,
    statePayload.interfaceScale,
    statePayload.updaterAvailable,
  ]);

  const contextRef = useRef({
    page,
    setPage,
    setSettingsInitialCategory,
    setSettingsNavigation,
    openGlobalSearchRef,
    pendingSearchRef,
    workspace,
    onboardingComplete,
    compactActive,
    compactLocked,
    captureRunning,
    learningAvailable,
    automationAvailable,
    chatboxAvailable,
  });
  contextRef.current = {
    page,
    setPage,
    setSettingsInitialCategory,
    setSettingsNavigation,
    openGlobalSearchRef,
    pendingSearchRef,
    workspace,
    onboardingComplete,
    compactActive,
    compactLocked,
    captureRunning,
    learningAvailable,
    automationAvailable,
    chatboxAvailable,
  };

  useEffect(() => {
    if (!isTauri()) return;
    let disposed = false;
    let unlisten: (() => void) | undefined;

    const handleAction = async (action: string) => {
      const ctx = contextRef.current;
      const { workspace: ws } = ctx;

      const ensureFullWindow = async (): Promise<boolean> => {
        if (!ctx.onboardingComplete) return false;
        if (ctx.compactActive) {
          if (ctx.compactLocked) return false;
          if (!(await ws.compact.exitCompact())) return false;
        }
        return true;
      };

      const openSettingsCategory = (category: SettingsCategory) => {
        ws.selection.clear();
        ctx.setSettingsInitialCategory(category);
        ctx.setSettingsNavigation((current) => ({
          category,
          token: (current?.token ?? 0) + 1,
        }));
        ctx.setPage("settings");
      };

      const openSearch = (options: GlobalSearchOpenOptions) => {
        if (ctx.openGlobalSearchRef.current && !ctx.compactActive) {
          ctx.openGlobalSearchRef.current(options);
        } else {
          ctx.pendingSearchRef.current = options;
        }
      };

      switch (action) {
        case "about":
          if (await ensureFullWindow()) openSettingsCategory("about");
          return;
        case "settings":
          if (await ensureFullWindow()) openSettingsCategory("system");
          return;
        case "check_for_updates":
          if (await ensureFullWindow()) {
            openSettingsCategory("system");
            if (ws.integrations.updater.buildInfo?.updaterAvailable !== false) {
              void ws.integrations.updater.check(true);
            }
          }
          return;
        case "new_conversation":
          if (await ensureFullWindow()) {
            ctx.setPage("live");
            ws.selection.clear();
            void ws.conversations.createConversation();
          }
          return;
        case "toggle_capture":
          if (
            ctx.onboardingComplete
            && ws.runtime.ready
            && !ws.capture.pending
            && (ctx.captureRunning || ws.capture.available)
          ) {
            void ws.capture.toggleCapture();
          }
          return;
        case "export_error_report":
          void exportErrorReport("VRCS-error-report.txt");
          return;
        case "find":
          if (await ensureFullWindow()) {
            if (ctx.page === "learning" && ctx.learningAvailable) {
              openSearch({ tab: "learning" });
            } else if (ctx.page === "settings") {
              openSearch({ tab: "settings" });
            } else {
              openSearch({
                tab: "subtitles",
                currentConversationOnly: Boolean(ws.conversations.selectedConversationId),
              });
            }
          }
          return;
        case "global_search":
          if (await ensureFullWindow()) openSearch({ tab: "all" });
          return;
        case "page_live":
          if (await ensureFullWindow()) {
            ws.selection.clear();
            ctx.setPage("live");
          }
          return;
        case "page_learning":
          if (ctx.learningAvailable && (await ensureFullWindow())) {
            ws.selection.clear();
            ctx.setPage("learning");
          }
          return;
        case "page_automation":
          if (ctx.automationAvailable && (await ensureFullWindow())) {
            ws.selection.clear();
            ctx.setPage("automation");
          }
          return;
        case "toggle_sidebar":
          if (await ensureFullWindow()) {
            ctx.setPage("live");
            ws.conversations.setSidebarOpen((current) => !current);
          }
          return;
        case "toggle_chatbox":
          if (!ctx.onboardingComplete || !ws.runtime.ready || !ctx.chatboxAvailable || ctx.compactLocked) {
            return;
          }
          if (!ctx.compactActive && ctx.page !== "live") {
            ctx.setPage("live");
            ws.selection.clear();
            ws.chatbox.show();
          } else if (ws.chatbox.open) {
            ws.chatbox.close();
          } else {
            ws.selection.clear();
            ws.chatbox.show();
          }
          return;
        case "toggle_compact":
          if (!ctx.onboardingComplete || ctx.compactLocked) return;
          if (ctx.compactActive) void ws.compact.exitCompact();
          else void ws.compact.enterCompact();
          return;
        case "zoom_in":
          if (!ctx.onboardingComplete || ctx.compactActive) return;
          ws.settings.setInterfaceScale((current) => normalizeInterfaceScale(current + INTERFACE_SCALE_STEP));
          return;
        case "zoom_out":
          if (!ctx.onboardingComplete || ctx.compactActive) return;
          ws.settings.setInterfaceScale((current) => normalizeInterfaceScale(current - INTERFACE_SCALE_STEP));
          return;
        case "zoom_reset":
          if (!ctx.onboardingComplete || ctx.compactActive) return;
          ws.settings.setInterfaceScale(DEFAULT_INTERFACE_SCALE);
          return;
        case "restart_onboarding":
          if (ctx.captureRunning) return;
          if (await ensureFullWindow()) ws.onboarding.restart();
          return;
        default:
          return;
      }
    };

    void listen<string>("native-menu-action", (event) => {
      void handleAction(event.payload);
    }).then((stop) => {
      if (disposed) stop();
      else unlisten = stop;
    });

    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);
}
