import { lazy, Suspense, useEffect, useMemo, useRef, useState } from "react";

import type { Page } from "../shared/protocol/lookup";
import { DesktopShell } from "./DesktopShell";
import { OnboardingEntry } from "./OnboardingEntry";
import { RuntimeWarningDialogs } from "./components/RuntimeNotices";
import "../styles/app-shell.css";
import { useAppTheme } from "../shared/useAppTheme";
import { useAppWorkspace } from "./useAppWorkspace";
import { useNativeMenuBridge, type SettingsNavigationTarget } from "./useNativeMenuBridge";
import type { GlobalSearchOpenOptions } from "../search/types";
import type { SettingsCategory } from "../settings/settings-types";
import { PlayerAudioStartDialog } from "../capture/PlayerAudioStartDialog";
import { MemoryCompressionDialog } from "../capture/MemoryCompressionControls";
import { PlatformCapabilitiesContext } from "../core-client/capabilities";
import { samePlayerAudioSummary, useHealthSelector } from "../core-client/health-store";
import { shallowEqual } from "../shared/external-store";
import { createLazyModuleLoader } from "../shared/lazy-module";
import { SectionErrorBoundary } from "../shared/ui/AppErrorBoundary";
import { UndoToastProvider } from "../shared/ui/UndoToast";
import { AutomationToastBridge } from "../automation/AutomationToastBridge";
import { CompactLoadingFallback } from "./LazyFallbacks";
import { shouldMountVrBridges, shouldMountVrPlayerDisplayBridge } from "./vr-bridge-gating";

const loadCompactEntry = createLazyModuleLoader(() => import("./CompactEntry"));
const loadVrControlBridgeHost = createLazyModuleLoader(() => import("../vr-controls/VrControlBridgeHost"));
const loadVrDashboardBridgeHost = createLazyModuleLoader(() => import("../vr-dashboard/VrDashboardBridgeHost"));
const loadVrPlayerDisplayBridgeHost = createLazyModuleLoader(() => import("../vr-controls/VrPlayerDisplayBridgeHost"));

const CompactEntry = lazy(() => loadCompactEntry().then(
  ({ CompactEntry }) => ({ default: CompactEntry }),
));
const VrControlBridgeHost = lazy(() => loadVrControlBridgeHost().then(
  ({ VrControlBridgeHost }) => ({ default: VrControlBridgeHost }),
));
const VrDashboardBridgeHost = lazy(() => loadVrDashboardBridgeHost().then(
  ({ VrDashboardBridgeHost }) => ({ default: VrDashboardBridgeHost }),
));
const VrPlayerDisplayBridgeHost = lazy(() => loadVrPlayerDisplayBridgeHost().then(
  ({ VrPlayerDisplayBridgeHost }) => ({ default: VrPlayerDisplayBridgeHost }),
));

function App() {
  const [page, setPage] = useState<Page>("live");
  const [settingsInitialCategory, setSettingsInitialCategory] = useState<SettingsCategory>("system");
  const [settingsNavigation, setSettingsNavigation] = useState<SettingsNavigationTarget | null>(null);
  const [controlEpoch, setControlEpoch] = useState(0);
  const openGlobalSearchRef = useRef<((options?: GlobalSearchOpenOptions) => void) | null>(null);
  const pendingSearchRef = useRef<GlobalSearchOpenOptions | null>(null);
  useAppTheme();
  const workspace = useAppWorkspace({ page, setPage, setSettingsInitialCategory });
  useNativeMenuBridge({
    page,
    setPage,
    setSettingsInitialCategory,
    setSettingsNavigation,
    openGlobalSearchRef,
    pendingSearchRef,
    workspace,
  });
  const platformOs = workspace.runtime.capabilities.desktop?.os ?? workspace.runtime.capabilities.core?.os;
  const vrSceneCapture = workspace.runtime.capabilities.desktop?.vr.scene_capture.supported === true;
  const vrBridgesEnabled = shouldMountVrBridges(workspace.runtime.capabilities, workspace.settings.value);
  const controllerInputSupported = workspace.runtime.capabilities.desktop?.vr.controller_input.supported === true;
  const networkAvailable = workspace.runtime.ready && workspace.onboarding.status === "complete"
    && controllerInputSupported
    && workspace.capture.networkCaptureVisible;
  const vrBridgeHealth = useHealthSelector(
    (health) => ({
      captureRequested: health?.capture_requested,
      captureRunning: health?.capture_running ?? false,
      networkCaptureRequested: health?.network_capture_requested,
      networkCaptureRunning: health?.network_capture_running ?? false,
      playerAudio: health?.network_capture ?? health?.player_audio,
      chatbox: health?.vrchat_chatbox,
    }),
    (previous, next) =>
      previous.captureRequested === next.captureRequested
      && previous.captureRunning === next.captureRunning
      && previous.networkCaptureRequested === next.networkCaptureRequested
      && previous.networkCaptureRunning === next.networkCaptureRunning
      && samePlayerAudioSummary(previous.playerAudio, next.playerAudio)
      && shallowEqual(previous.chatbox, next.chatbox),
  );
  const dashboardPlayerAudio = vrBridgeHealth.playerAudio;
  const dashboardCaptureRunning = vrBridgeHealth.captureRequested ?? false;
  const dashboardCaptureAvailable = workspace.runtime.ready
    && !workspace.capture.pending
    && workspace.onboarding.status === "complete"
    && controllerInputSupported;
  const dashboardNetworkRunning = vrBridgeHealth.networkCaptureRequested ?? false;
  const dashboardNetworkAvailable = networkAvailable
    && !workspace.capture.networkPending
    && (Boolean(vrBridgeHealth.networkCaptureRequested) || workspace.capture.networkAvailable);
  const dashboardCapture = useMemo(() => ({
    playerAudio: dashboardPlayerAudio,
    running: dashboardCaptureRunning,
    available: dashboardCaptureAvailable,
    toggle: workspace.capture.toggleCapture,
    networkVisible: workspace.capture.networkCaptureVisible,
    networkRunning: dashboardNetworkRunning,
    networkAvailable: dashboardNetworkAvailable,
  }), [
    dashboardCaptureAvailable,
    dashboardCaptureRunning,
    dashboardNetworkAvailable,
    dashboardNetworkRunning,
    dashboardPlayerAudio,
    workspace.capture.networkCaptureVisible,
    workspace.capture.toggleCapture,
  ]);

  useEffect(() => {
    const preventBrowserContextMenu = (event: MouseEvent) => event.preventDefault();
    document.addEventListener("contextmenu", preventBrowserContextMenu);
    return () => document.removeEventListener("contextmenu", preventBrowserContextMenu);
  }, []);

  const onboardingComplete = workspace.onboarding.status === "complete";
  const compactActive = onboardingComplete && workspace.compact.compact;
  const vrPlayerDisplayEnabled = shouldMountVrPlayerDisplayBridge(
    vrBridgesEnabled,
    controlEpoch,
    workspace.settings.value,
  );

  return (
    <PlatformCapabilitiesContext value={workspace.runtime.capabilities}>
      <UndoToastProvider>
        <AutomationToastBridge
          enabled={workspace.runtime.ready && Boolean(workspace.settings.value?.features.automation)}
        />
        {vrBridgesEnabled && (
          <SectionErrorBoundary section="vr_bridges" fallback={null}>
            <Suspense fallback={null}>
              <VrControlBridgeHost
                os={platformOs}
                settings={workspace.settings.value}
                getSettings={workspace.settings.getCurrent}
                update={workspace.settings.update}
                available={workspace.runtime.ready && workspace.onboarding.status === "complete"
                  && workspace.runtime.capabilities.desktop?.vr.controller_input.supported === true}
                sceneCapture={vrSceneCapture}
                requested={vrBridgeHealth.captureRequested}
                getRequested={workspace.capture.getRunning}
                running={vrBridgeHealth.captureRunning}
                busy={workspace.capture.pending}
                setCaptureRunning={workspace.capture.setCaptureRunning}
                networkVisible={workspace.capture.networkCaptureVisible}
                networkRequested={vrBridgeHealth.networkCaptureRequested}
                getNetworkRequested={workspace.capture.getNetworkRunning}
                networkRunning={vrBridgeHealth.networkCaptureRunning}
                networkBusy={workspace.capture.networkPending}
                setNetworkCaptureRunning={workspace.capture.setNetworkCaptureRunning}
                playerAudioStart={workspace.capture.playerAudioStart}
                playerAudioStatus={vrBridgeHealth.playerAudio}
                chatboxStatus={vrBridgeHealth.chatbox}
                onEpochChange={setControlEpoch}
              />
              <VrDashboardBridgeHost
                settings={workspace.settings.value}
                save={workspace.settings.update}
                profiles={workspace.providers.catalog.profiles}
                capture={dashboardCapture}
                display={workspace.playerDisplay}
                sceneCapture={vrSceneCapture}
                providerDefinitions={workspace.providers.catalog.providerDefinitions}
              />
            </Suspense>
          </SectionErrorBoundary>
        )}
        {vrPlayerDisplayEnabled && (
          <SectionErrorBoundary section="vr_player_display_bridge" fallback={null}>
            <Suspense fallback={null}>
              <VrPlayerDisplayBridgeHost epoch={controlEpoch} workspace={workspace} />
            </Suspense>
          </SectionErrorBoundary>
        )}
        {!onboardingComplete && (
          <OnboardingEntry
            onboarding={workspace.onboarding}
            runtime={workspace.runtime}
            capture={workspace.capture}
            settings={workspace.settings}
          />
        )}
        {onboardingComplete && !compactActive && (
          <DesktopShell
            page={page}
            settingsInitialCategory={settingsInitialCategory}
            settingsNavigation={settingsNavigation}
            setSettingsNavigation={setSettingsNavigation}
            openGlobalSearchRef={openGlobalSearchRef}
            pendingSearchRef={pendingSearchRef}
            setPage={setPage}
            setSettingsInitialCategory={setSettingsInitialCategory}
            workspace={workspace}
          />
        )}
        {compactActive && (
          <Suspense fallback={<CompactLoadingFallback />}>
            <CompactEntry
              playerDisplay={workspace.playerDisplay}
              compact={workspace.compact}
              runtime={workspace.runtime}
              capture={workspace.capture}
              settings={workspace.settings}
              selection={workspace.selection}
              learning={workspace.learning}
              chatbox={workspace.chatbox}
              providers={workspace.providers}
            />
          </Suspense>
        )}
        <PlayerAudioStartDialog
          open={Boolean(workspace.capture.playerAudioStart.notice)}
          openedAt={workspace.capture.playerAudioStart.notice?.openedAt ?? 0}
          os={platformOs}
          onDecision={workspace.capture.playerAudioStart.decide}
        />
        <MemoryCompressionDialog memory={workspace.capture.playerAudioStart.memory} />
        <RuntimeWarningDialogs
          vrchatWarningOpen={workspace.capture.vrchatWarningOpen}
          onCloseVrchatWarning={workspace.capture.closeVrchatWarning}
        />
      </UndoToastProvider>
    </PlatformCapabilitiesContext>
  );
}

export default App;
