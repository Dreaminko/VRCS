import { Suspense, useCallback, useEffect, useRef, useState } from "react";
import type { CSSProperties, Dispatch, MutableRefObject, SetStateAction } from "react";
import { useTranslation } from "react-i18next";

import { ALIBABA_FREE_TIER_ERROR, AlibabaQuotaHelp } from "../providers/AlibabaQuotaHelp";
import type { Page } from "../shared/protocol/lookup";
import { useAnimatedPresence } from "../shared/hooks/use-animated-presence";
import { useConfirmAction } from "../shared/hooks/use-confirm-action";
import { SectionErrorBoundary } from "../shared/ui/AppErrorBoundary";
import { EmptyState } from "../shared/ui/EmptyState";
import { ErrorBanner } from "./components/ErrorBanner";
import { LiveConversationStage, LiveScrollToBottomButton } from "./components/LiveConversationStage";
import { WorkspaceFrame } from "./components/WorkspaceFrame";
import { conversationViewKey } from "../conversations/conversation-state";
import { getConversationCatalog } from "../conversations/conversation-store";
import { ConversationSidebar } from "../conversations/ConversationSidebar";
import { useConversationTransition } from "../conversations/useConversationTransition";
import { useLiveConversationScroll } from "../conversations/useLiveConversationScroll";

import type { SettingsCategory } from "../settings/settings-types";
import { isUnitextEffectivelyEnabled } from "../settings/feature-availability";
import type { SettingsNavigationTarget } from "./useNativeMenuBridge";
import {
  errorRequiresApiProfileSettings,
  errorRequiresTranslationModelSettings,
} from "../settings/translation/translation-readiness";
import { BottomDock } from "../shell/BottomDock";
import { WindowChrome } from "../shell/WindowChrome";
import { GlobalSearch } from "../search/GlobalSearch";
import type { GlobalSearchOpenOptions } from "../search/types";
import { TopStatus } from "../subtitles/components/SubtitleViews";
import { RuntimeUpdateNotice } from "../updates/RuntimeUpdateNotice";
import { UpdateNotice } from "../updates/UpdateNotice";
import { LanPairPinNotice } from "../integrations/LanPairPinNotice";
import { SelectionToolOverlays } from "./SelectionToolOverlays";
import type { AppWorkspace } from "./useAppWorkspace";
import { PlayerHistoryControls } from "../subtitles/components/PlayerHistoryControls";
import { sourceMode } from "../subtitles/player-controls";
import {
  AutomationWorkspace,
  ChatboxComposer,
  LiveLearningWorkspace,
  LiveSettingsPanel,
  PageLoading,
  preloadPage,
  UpdateDetailsDialog,
} from "./desktop-shell-pages";
import { ChatboxLoadingFallback, DialogLoadingFallback } from "./LazyFallbacks";
import { useDesktopShellActions } from "./useDesktopShellActions";

export function DesktopShell({
  hidden = false,
  page,
  settingsInitialCategory,
  settingsNavigation,
  setSettingsNavigation,
  openGlobalSearchRef,
  pendingSearchRef,
  setPage,
  setSettingsInitialCategory,
  workspace,
}: {
  hidden?: boolean;
  page: Page;
  settingsInitialCategory: SettingsCategory;
  settingsNavigation: SettingsNavigationTarget | null;
  setSettingsNavigation: Dispatch<SetStateAction<SettingsNavigationTarget | null>>;
  openGlobalSearchRef: MutableRefObject<((options?: GlobalSearchOpenOptions) => void) | null>;
  pendingSearchRef: MutableRefObject<GlobalSearchOpenOptions | null>;
  setPage: (page: Page) => void;
  setSettingsInitialCategory: (category: SettingsCategory) => void;
  workspace: AppWorkspace;
}) {
  const { t } = useTranslation();
  const {
    runtime,
    capture,
    compact,
    conversations,
    subtitles,
    learning,
    selection,
    settings,
    providers,
    chatbox,
    integrations,
    dictionary,
    onboarding,
    locale,
    playerDisplay,
  } = workspace;
  const getOrderedConversationIds = useCallback(
    () => getConversationCatalog()?.conversations.map((item) => item.id) ?? [],
    [],
  );
  const liveTargetKey = subtitles.targetViewKey ?? conversationViewKey(
    conversations.selectedConversationId ?? null,
    subtitles.focusedSubtitleId ?? null,
  );
  const liveCommittedKey = subtitles.committedViewKey ?? conversationViewKey(
    subtitles.openedConversationId ?? null,
    subtitles.focusedSubtitleId ?? null,
  );
  const liveStage = useConversationTransition({
    targetKey: liveTargetKey,
    committedKey: liveCommittedKey,
    targetId: conversations.selectedConversationId ?? null,
    committedId: subtitles.openedConversationId ?? null,
    getOrderedIds: getOrderedConversationIds,
    loading: conversations.selectedLoading,
    data: {
      conversationId: subtitles.openedConversationId ?? conversations.selectedConversationId,
      hasOlder: conversations.selectedConversationHasOlder,
      focusedSubtitleId: subtitles.focusedSubtitleId,
    },
  });
  const stageWaiting = liveStage.phase === "waiting" || liveStage.phase === "skeleton";
  const stageTransitioning = liveStage.phase === "exiting" || stageWaiting;
  const displayedConversationId = liveStage.displayedData.conversationId;
  const liveScroll = useLiveConversationScroll({
    page,
    activeConversationId: conversations.activeConversationId,
    selectedConversationId: displayedConversationId ?? conversations.selectedConversationId,
    openedConversationId: displayedConversationId ?? subtitles.openedConversationId,
    loadingConversationSubtitles: stageTransitioning,
    focusedSubtitleId: liveStage.displayedData.focusedSubtitleId,
  });
  const scrollButtonPresence = useAnimatedPresence(
    page === "live" && !stageTransitioning && !liveScroll.followingLiveSubtitles && !chatbox.open,
    140,
  );
  const features = settings.value?.features;
  const titleConfig = settings.value?.conversation_titles;
  const titleConfigured = Boolean(titleConfig?.model.trim()
    && providers.catalog.profiles.some((profile) => profile.id === titleConfig.profile_id
      && profile.capabilities.supports_text_generation));
  const [sidebarResizing, setSidebarResizing] = useState(false);

  useEffect(() => {
    if (hidden || !pendingSearchRef.current || !openGlobalSearchRef.current) return;
    const options = pendingSearchRef.current;
    pendingSearchRef.current = null;
    openGlobalSearchRef.current(options);
  }, [hidden, openGlobalSearchRef, pendingSearchRef]);

  const chatboxButtonRef = useRef<HTMLButtonElement | null>(null);
  const shellRef = useRef<HTMLDivElement>(null);
  const automationDirtyRef = useRef(false);
  const confirmAction = useConfirmAction();

  useEffect(() => {
    if (page !== "automation") {
      automationDirtyRef.current = false;
    }
  }, [page]);

  const handleAutomationDirtyChange = useCallback((dirty: boolean) => {
    automationDirtyRef.current = dirty;
  }, []);

  const guardPageLeave = useCallback(
    (nextPage: Page, onProceed: () => void) => {
      if (page === "automation" && nextPage !== "automation" && automationDirtyRef.current) {
        confirmAction.confirm({
          title: t("common.discardChanges"),
          message: t("common.confirmDiscardChanges"),
          confirmLabel: t("common.discardChanges"),
          onConfirm: () => {
            automationDirtyRef.current = false;
            onProceed();
          },
        });
        return;
      }
      onProceed();
    },
    [confirmAction, page, t],
  );

  const previewSidebarWidth = useCallback((width: number) => {
    shellRef.current?.style.setProperty("--conversation-sidebar-width", `${width}px`);
  }, []);

  const actions = useDesktopShellActions({
    page,
    workspace,
    setPage,
    guardPageLeave,
    setSettingsInitialCategory,
    setSettingsNavigation,
    openGlobalSearchRef,
    chatboxButtonRef,
  });

  const appUpdateNoticeVisible = Boolean(
    integrations.updater.noticeVisible
      && integrations.updater.update
      && !integrations.updater.detailsOpen,
  );
  const showModelAssignmentsAction = errorRequiresTranslationModelSettings(runtime.errorCode);
  const showApiProfilesAction = !showModelAssignmentsAction
    && errorRequiresApiProfileSettings(runtime.errorCode);
  const activeAsrProfile = providers.catalog.profiles.find(
    (profile) => profile.id === settings.value?.asr.active_profile_id,
  );

  const chatboxVisible = !hidden && page === "live" && chatbox.open;
  const chatboxPresence = useAnimatedPresence(chatboxVisible, hidden || page !== "live" ? 0 : 130);
  const chatboxMounted = !hidden && page === "live" && chatboxPresence.mounted;
  const clearLiveFilters = useCallback(() => {
    playerDisplay.update((current) => ({
      ...current,
      hiddenTracks: [],
      hiddenSourceLanguages: [],
    }));
  }, [playerDisplay.update]);
  const nullSettingsFallback = runtime.startupFailed ? (
    <EmptyState
      variant="error"
      message={runtime.error || t("errors.settingsUnavailable")}
      primaryAction={{
        label: t("common.retry"),
        onClick: () => void runtime.retry(),
      }}
      secondaryAction={{
        label: t("common.backToLive"),
        onClick: () => setPage("live"),
      }}
    />
  ) : (
    <EmptyState
      variant="loading"
      message={t("common.loading")}
    />
  );

  return (
    <div
      ref={shellRef}
      hidden={hidden}
      inert={hidden}
      aria-hidden={hidden || undefined}
      className={[
        "app-shell",
        page === "live" ? "live-shell" : "",
        conversations.sidebarOpen ? "sidebar-open" : "sidebar-collapsed",
        sidebarResizing ? "sidebar-resizing" : "",
      ].join(" ")}
      style={{
        "--conversation-sidebar-width": `${conversations.sidebarWidth}px`,
      } as CSSProperties}
    >
      {!hidden && (
        <WindowChrome
          center={
            <GlobalSearch
              enabled={!hidden}
              coreReady={runtime.ready}
              page={page}
              features={features}
              selectedConversationId={conversations.selectedConversationId ?? undefined}
              learningAvailable={Boolean(features?.learning)}
              openSearchRef={openGlobalSearchRef}
              onSelectConversation={actions.handleGlobalOpenConversation}
              onSelectSubtitle={actions.handleGlobalOpenSubtitle}
              onSelectLearningItem={actions.handleGlobalOpenLearning}
              onSelectPage={(next) => {
                if (next === page) return;
                guardPageLeave(next, () => setPage(next));
              }}
              onSelectSettings={actions.handleGlobalOpenSettings}
              onQuickAction={actions.handleGlobalQuickAction}
              onCollectDictionaryEntry={features?.learning ? actions.handleCollectDictionaryEntry : undefined}
            />
          }
        />
      )}
      <div className="app-body">
        {page === "live" && (
          <ConversationSidebar
            open={conversations.sidebarOpen}
            activeId={conversations.activeConversationId ?? undefined}
            selectedId={conversations.selectedConversationId ?? undefined}
            width={conversations.sidebarWidth}
            onPreviewWidth={previewSidebarWidth}
            onWidthChange={conversations.setSidebarWidth}
            onResizeStateChange={setSidebarResizing}
            onToggle={actions.toggleConversationSidebar}
            onNew={actions.createConversation}
            onSelect={actions.selectConversation}
            onRename={conversations.renameConversation}
            onIconChange={conversations.setConversationIcon}
            onResetCustomization={conversations.resetConversationCustomization}
            onDelete={conversations.deleteConversation}
            onExport={conversations.exportConversation}
            onGenerateTitle={conversations.generateTitle}
            onGenerateSummary={conversations.generateSummary}
            onSelectPlayer={actions.handleSelectHoverPlayer}
            titleConfigured={titleConfigured}
            onOpenTitleSettings={actions.openTitleSettings}
          />
        )}
        {page === "live" && conversations.sidebarOpen && (
          <button
            className="sidebar-scrim"
            type="button"
            aria-label={t("conversations.closeSidebar")}
            onClick={() => conversations.setSidebarOpen(false)}
          />
        )}
        <WorkspaceFrame
          page={page}
          scrollRef={liveScroll.liveScrollRef}
          onScroll={liveScroll.onLiveScroll}
          chatbox={chatboxMounted && (
            <Suspense fallback={<ChatboxLoadingFallback />}>
              <ChatboxComposer
                oscEnabled={settings.value?.osc.enabled ?? false}
                unitextEnabled={isUnitextEffectivelyEnabled(settings.value)}
                languageCodes={providers.translationLanguageCodes}
                allowCustomLanguage={providers.allowCustomTranslationLanguage}
                closing={chatboxPresence.closing}
                onDraftChange={chatbox.setDraft}
                onTranslate={chatbox.translate}
                onSend={chatbox.send}
                onClose={actions.closeChatbox}
              />
            </Suspense>
          )}
          toolbar={
            <TopStatus
              connection={runtime.connection}
              health={runtime.health}
              settings={settings.value}
              apiProfiles={providers.catalog.profiles}
              providerDefinitions={providers.catalog.providerDefinitions}
              controls={
                <PlayerHistoryControls
                  useLiveHealth
                  useLiveSubtitles
                  enabled={settings.value?.audio.output.mode === "vrchat_players" && runtime.capabilities.core?.audio.player_audio.available === true}
                  proximityEnabled={
                    (settings.value?.audio.output.mode === "vrchat_players" && runtime.capabilities.core?.audio.player_audio.available === true)
                    || (settings.value?.audio.output.player_audio?.enabled === true
                      && settings.value?.vrchat_chatbox?.enabled === true
                      && runtime.capabilities.core?.chatbox.network_receive.available === true)
                  }
                  selectedUserNames={settings.value?.audio.output.player_audio?.selected_user_names}
                  sourceOverrides={settings.value?.audio.output.player_audio?.source_overrides}
                  sourceMode={sourceMode(settings.value?.audio.output.player_audio)}
                  proximity={settings.value?.audio.output.player_audio?.proximity}
                  viewPriority={settings.value?.audio.output.player_audio?.view_priority ?? { enabled: false, horizontal_fov_deg: 120 }}
                  defaultLanguages={playerDisplay.defaultLanguages}
                  preferences={playerDisplay.preferences}
                  onPreferences={playerDisplay.update}
                  onSource={actions.handlePlayerSource}
                  onSourceMode={actions.handlePlayerSourceMode}
                  onProximityChange={actions.handleProximityChange}
                  onViewPriorityChange={actions.handleViewPriorityChange}
                />}
            />
          }
        >
          {actions.visionOpenError && (
            <ErrorBanner
              error={t("visionWindow.errors.openFailed")}
              retryable={false}
              onRetry={actions.openVision}
              onClose={() => actions.setVisionOpenError(false)}
            />
          )}
          {runtime.error && (
            <ErrorBanner
              error={runtime.error}
              retryable={runtime.startupFailed && runtime.errorCode !== ALIBABA_FREE_TIER_ERROR}
              onRetry={() => void runtime.retry()}
              actionLabel={showModelAssignmentsAction
                ? t("settings.translation.goToModelAssignments")
                : showApiProfilesAction
                  ? t("settings.apiManagement.goToProfiles")
                  : undefined}
              onAction={showModelAssignmentsAction
                ? actions.openModelAssignments
                : showApiProfilesAction
                  ? actions.openApiProfiles
                  : undefined}
              onSuppressForSession={runtime.suppressErrorForSession}
              onClose={runtime.dismissError}
            >
              {runtime.errorCode === ALIBABA_FREE_TIER_ERROR && (
                <AlibabaQuotaHelp
                  detail={runtime.errorDetail}
                  onChangeSource={actions.openRecognition}
                  region={activeAsrProfile?.region}
                  provider={activeAsrProfile?.provider}
                />
              )}
            </ErrorBanner>
          )}

          {page === "live" && (
            <LiveConversationStage
              displayedKey={liveStage.displayedKey}
              committedKey={liveCommittedKey}
              phase={liveStage.phase}
              direction={liveStage.direction}
              openedConversationId={subtitles.openedConversationId}
              hasOlder={liveStage.displayedData.hasOlder}
              stageWaiting={stageWaiting}
              displayedConversationId={displayedConversationId}
              activeConversationId={conversations.activeConversationId}
              locale={locale}
              onReturnCurrent={conversations.selectConversation}
              liveViewProps={{
                playerName: settings.value?.vrchat_player_id?.trim() || undefined,
                hiddenTracks: playerDisplay.hiddenTracks,
                hiddenSourceLanguages: playerDisplay.hiddenSourceLanguages,
                onClearFilters: clearLiveFilters,
                scrollContainerRef: liveScroll.liveScrollRef,
                running:
                  (runtime.health?.capture_requested ?? false)
                  && !stageTransitioning
                  && displayedConversationId === conversations.activeConversationId
                  && liveStage.displayedData.focusedSubtitleId === null,
                loading: liveStage.phase === "skeleton",
                loadingOlder: subtitles.loadingOlder,
                onLoadOlder: subtitles.loadOlder,
                onSelect: selection.selectText,
                onTranslate: subtitles.translationHandler,
                onAddLearning: features?.learning ? learning.workspace.collectSubtitle : undefined,
                onOpenLearning: features?.learning ? learning.actions.openSubtitleLearning : undefined,
                onAnalyzeSentence: features?.learning ? learning.actions.analyzeSubtitleSentence : undefined,
                onAddLearningSelection: features?.learning ? learning.actions.collectSubtitleSelection : undefined,
                onOpenLearningSelection: features?.learning ? learning.actions.openSubtitleSelectionLearning : undefined,
                onAnalyzeSelection: features?.learning ? learning.actions.analyzeSubtitleSelection : undefined,
                quickAnalyses: features?.learning ? learning.actions.quickAnalyses : undefined,
                openQuickAnalysisKey: features?.learning ? learning.actions.openQuickAnalysisKey : undefined,
                onReanalyzeQuickAnalysis: features?.learning ? learning.actions.reanalyzeQuickAnalysis : undefined,
                onCancelQuickAnalysis: features?.learning ? learning.actions.cancelQuickAnalysis : undefined,
                onOpenQuickAnalysis: features?.learning ? learning.actions.openQuickAnalysis : undefined,
                onCloseQuickAnalysis: features?.learning ? learning.actions.closeQuickAnalysis : undefined,
                onDismissQuickAnalysis: features?.learning ? learning.actions.dismissQuickAnalysis : undefined,
                onOpenLearningItem: features?.learning ? learning.actions.openLearningItem : undefined,
                ankiEnabled: Boolean(features?.anki && settings.value?.anki.enabled),
                isLearningBusy: learning.actions.isSubtitleLearningBusy,
                isLearningCaptured: learning.actions.isSubtitleLearningCaptured,
                isLearningSelectionBusy: learning.actions.isSubtitleSelectionLearningBusy,
                isLearningSelectionCaptured: learning.actions.isSubtitleSelectionLearningCaptured,
                focusedSubtitleId: liveStage.displayedData.focusedSubtitleId,
                onStickToBottom: liveScroll.followingLiveSubtitles
                  ? liveScroll.autoScrollLiveViewToBottom
                  : undefined,
              }}
            />
          )}

          {page === "learning" && (
            features?.learning ? (
              <SectionErrorBoundary section="learning" resetKey={page}>
                <Suspense fallback={<PageLoading />}>
                  <LiveLearningWorkspace
                    openedConversationId={subtitles.openedConversationId}
                    selectedConversationId={conversations.selectedConversationId}
                    onSelectConversation={actions.selectConversation}
                    workspace={learning.workspace}
                    ankiAvailable={features?.anki ?? false}
                    ankiEnabled={Boolean(features?.anki && settings.value?.anki.enabled)}
                    onOpenAiSettings={actions.openTitleSettings}
                    onSelect={selection.selectText}
                    onTranslate={subtitles.translationHandler}
                    hasOlder={conversations.selectedConversationHasOlder}
                    loading={conversations.selectedLoading}
                    loadingOlder={subtitles.loadingOlder}
                    onLoadOlder={subtitles.loadOlder}
                    targetViewKey={subtitles.targetViewKey}
                    committedViewKey={subtitles.committedViewKey}
                  />
                </Suspense>
              </SectionErrorBoundary>
            ) : settings.value === null ? (
              nullSettingsFallback
            ) : null
          )}

          {page === "automation" && (
            features?.automation ? (
              <SectionErrorBoundary section="automation" resetKey={page}>
                <Suspense fallback={<PageLoading />}>
                  <AutomationWorkspace
                    active={!hidden && runtime.ready}
                    presets={settings.value?.language_presets ?? []}
                    glossarySources={settings.value?.glossary.sources ?? []}
                    health={runtime.health}
                    vrOverlayEnabled={Boolean(features?.vr_overlay)}
                    wristMenuItems={settings.value?.vr_overlay.wrist_menu.items}
                    onDirtyChange={handleAutomationDirtyChange}
                    onUpdateWristMenuItems={(items) =>
                      settings.update((current) => ({
                        ...current,
                        vr_overlay: {
                          ...current.vr_overlay,
                          wrist_menu: {
                            ...current.vr_overlay.wrist_menu,
                            items,
                          },
                        },
                      })).then(() => undefined)}
                  />
                </Suspense>
              </SectionErrorBoundary>
            ) : settings.value === null ? (
              nullSettingsFallback
            ) : null
          )}

          {page === "settings" && (
            settings.value ? (
              <SectionErrorBoundary section="settings" resetKey={page}>
                <Suspense fallback={<PageLoading />}>
                  <LiveSettingsPanel
                    initialCategory={settingsInitialCategory}
                    navigationTarget={settingsNavigation}
                    settings={settings.value}
                    playerAudioStart={capture.playerAudioStart}
                    interfaceScale={settings.interfaceScale}
                    devices={settings.devices.items}
                    devicesReady={settings.devices.ready}
                    devicesError={settings.devices.error}
                    onStartMicrophoneTest={capture.startMicrophoneTest}
                    onStopMicrophoneTest={capture.stopMicrophoneTest}
                    dictionaries={dictionary.sources}
                    disabled={runtime.health?.capture_requested ?? false}
                    health={runtime.health}
                    modelStatus={runtime.health?.asr_status ?? "unknown"}
                    onRefresh={settings.devices.refresh}
                    onRefreshSettings={settings.refresh}
                    onImportDictionary={dictionary.importFile}
                    onDeleteDictionary={dictionary.deleteById}
                    onModelsChanged={settings.asr.refresh}
                    onInterfaceScaleChange={settings.setInterfaceScale}
                    onSave={settings.save}
                    onClearSettingsError={actions.handleClearSettingsError}
                    onTestOsc={settings.testOsc}
                    onStartOnboarding={actions.handleStartOnboarding}
                    updater={integrations.updater}
                  />
                </Suspense>
              </SectionErrorBoundary>
            ) : (
              nullSettingsFallback
            )
          )}
        </WorkspaceFrame>
      </div>

      <LiveScrollToBottomButton
        mounted={scrollButtonPresence.mounted}
        closing={scrollButtonPresence.closing}
        focusedSubtitleId={subtitles.focusedSubtitleId}
        selectedConversationId={conversations.selectedConversationId}
        onOpenConversation={(id) => void subtitles.openConversation(id)}
        onScrollToBottom={liveScroll.scrollLiveViewToBottom}
      />

      <BottomDock
        learningAvailable={features?.learning ?? false}
        automationAvailable={features?.automation ?? false}
        chatboxAvailable={settings.value !== null}
        onVision={features?.visual_question_answering && settings.value?.vision.enabled && settings.value.vision.desktop_enabled ? actions.openVision : undefined}
        visionDisabled={!runtime.ready || !runtime.capabilities.desktop?.screenshot.available}
        page={page}
        running={runtime.health?.capture_requested ?? false}
        captureDisabled={!runtime.ready || capture.pending || (!runtime.health?.capture_requested && !capture.available)}
        captureReason={capture.unavailableReason}
        networkCaptureVisible={capture.networkCaptureVisible}
        networkCaptureRunning={runtime.health?.network_capture_requested ?? false}
        networkCaptureDisabled={!runtime.ready || capture.networkPending || (!runtime.health?.network_capture_requested && !capture.networkAvailable)}
        chatboxOpen={page === "live" && chatbox.open}
        chatboxDisabled={!runtime.ready || settings.value === null}
        chatboxButtonRef={chatboxButtonRef}
        onPageChange={(next) => {
          if (next === page) return;
          guardPageLeave(next, () => {
            selection.clear();
            if (next === "settings") {
              setSettingsNavigation(null);
              setSettingsInitialCategory("system");
            }
            setPage(next);
          });
        }}
        onPageIntent={preloadPage}
        updateAvailable={integrations.updater.hasUnreadUpdate}
        onCompact={() => void compact.enterCompact()}
        onChatbox={() => {
          if (page !== "live") {
            guardPageLeave("live", () => {
              setPage("live");
              actions.openChatbox();
            });
            return;
          }
          if (chatbox.open) actions.closeChatbox();
          else actions.openChatbox();
        }}
        onCapture={() => void capture.toggleCapture()}
        onNetworkCapture={() => void capture.toggleNetworkCapture()}
      />

      {!hidden && (
        <>
          <SelectionToolOverlays
            selection={selection}
            learning={learning}
            ankiEnabled={Boolean(features?.anki && settings.value?.anki.enabled)}
          />
          <div className="desktop-notice-stack">
            <LanPairPinNotice
              enabled={runtime.ready && onboarding.status === "complete"}
              lanServerEnabled={Boolean(settings.value?.lan_server?.enabled)}
            />
            <UpdateNotice
              updater={integrations.updater}
              transcriptionRunning={runtime.health?.capture_requested ?? false}
              hideError={page === "settings"}
            />
            <RuntimeUpdateNotice
              enabled={runtime.ready && onboarding.status === "complete" && !appUpdateNoticeVisible}
              onOpenLocalModels={actions.openLocalModels}
            />
          </div>
          {integrations.updater.detailsOpen && integrations.updater.update && (
            <Suspense fallback={<DialogLoadingFallback />}>
              <UpdateDetailsDialog
                updater={integrations.updater}
                transcriptionRunning={runtime.health?.capture_requested ?? false}
              />
            </Suspense>
          )}
        </>
      )}
      {confirmAction.dialog}
    </div>
  );
}
