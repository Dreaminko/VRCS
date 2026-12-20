import { lazy, Suspense, useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { ComponentProps, CSSProperties, Dispatch, MutableRefObject, ReactNode, SetStateAction } from "react";
import { useTranslation } from "react-i18next";
import { ChevronDown, LoaderCircle } from "lucide-react";

import { useHealthSelector } from "../core-client/health-store";
import type { Health } from "../core-client/types";
import { ALIBABA_FREE_TIER_ERROR, AlibabaQuotaHelp } from "../providers/AlibabaQuotaHelp";

import type { Page } from "./app-types";
import { useAnimatedPresence } from "../shared/hooks/use-animated-presence";
import { SectionErrorBoundary } from "../shared/ui/AppErrorBoundary";
import { ErrorBanner } from "./components/ErrorBanner";
import { PastConversationNotice } from "./components/PastConversationNotice";
import { WorkspaceFrame } from "./components/WorkspaceFrame";
import { conversationViewKey } from "../conversations/conversation-state";
import { ConversationSidebar } from "../conversations/ConversationSidebar";
import { useConversationTransition } from "../conversations/useConversationTransition";
import { useLiveConversationScroll } from "../conversations/useLiveConversationScroll";

import type { SettingsCategory } from "../settings/settings-types";
import type { SettingsNavigationTarget } from "./useNativeMenuBridge";
import type { ApiSettingsTab } from "../settings/sections/ApiSettingsSection";
import {
  errorRequiresApiProfileSettings,
  errorRequiresTranslationModelSettings,
} from "../settings/translation/translation-readiness";
import { BottomDock } from "../shell/BottomDock";
import { WindowChrome } from "../shell/WindowChrome";
import { GlobalSearch } from "../search/GlobalSearch";
import type { GlobalSearchOpenOptions, QuickActionId } from "../search/types";
import { learningApi } from "../learning/api";
import type { DictionaryEntry } from "../dictionary/types";
import { LiveView, TopStatus } from "../subtitles/components/SubtitleViews";
import { MAX_SUBTITLE_HISTORY_ITEMS } from "../subtitles/subtitle-stream";
import { useSubtitleItems, useTranslatingSubtitleIds } from "../subtitles/subtitle-store";
import type { Subtitle } from "../subtitles/types";
import { RuntimeUpdateNotice } from "../updates/RuntimeUpdateNotice";
import { UpdateNotice } from "../updates/UpdateNotice";
import { SelectionToolOverlays } from "./SelectionToolOverlays";
import type { AppWorkspace } from "./useAppWorkspace";
import { openDesktopVision } from "../vision/api";
import { PlayerHistoryControls } from "../subtitles/components/PlayerHistoryControls";
import { applyPlayerProximity, applyPlayerSourceAction, applyPlayerSourceMode, applyPlayerViewPriority, sourceMode } from "../subtitles/player-controls";

let learningWorkspaceModule: Promise<typeof import("../learning/components/LearningWorkspace")> | undefined;
let settingsPanelModule: Promise<typeof import("../settings/SettingsPanel")> | undefined;

function loadLearningWorkspace() {
  learningWorkspaceModule ??= import("../learning/components/LearningWorkspace").catch((error) => {
    learningWorkspaceModule = undefined;
    throw error;
  });
  return learningWorkspaceModule;
}

function loadSettingsPanel() {
  settingsPanelModule ??= import("../settings/SettingsPanel").catch((error) => {
    settingsPanelModule = undefined;
    throw error;
  });
  return settingsPanelModule;
}

const LearningWorkspace = lazy(() => loadLearningWorkspace().then(
  ({ LearningWorkspace }) => ({ default: LearningWorkspace }),
));
const SettingsPanel = lazy(() => loadSettingsPanel().then(
  ({ SettingsPanel }) => ({ default: SettingsPanel }),
));
const ChatboxComposer = lazy(() => import("../chatbox/ChatboxComposer").then(
  ({ ChatboxComposer }) => ({ default: ChatboxComposer }),
));
const UpdateDetailsDialog = lazy(() => import("../updates/UpdateDetailsDialog").then(
  ({ UpdateDetailsDialog }) => ({ default: UpdateDetailsDialog }),
));

function preloadPage(page: Page) {
  if (page === "learning") void loadLearningWorkspace().catch(() => undefined);
  if (page === "settings") void loadSettingsPanel().catch(() => undefined);
}

function settingsHealthKey(health: Health | null): string | null {
  if (!health) return null;
  return JSON.stringify({
    ...health,
    network_players: undefined,
    player_audio: health.player_audio ? { ...health.player_audio, players: undefined } : undefined,
    network_capture: health.network_capture ? { ...health.network_capture, players: undefined } : undefined,
  });
}

function isSettingsHealthEqual(previous: Health | null, next: Health | null): boolean {
  return settingsHealthKey(previous) === settingsHealthKey(next);
}

const EMPTY_SUBTITLES: Subtitle[] = [];

function LiveSettingsPanel(props: ComponentProps<typeof SettingsPanel>) {
  const liveHealth = useHealthSelector((health) => health, isSettingsHealthEqual);
  return <SettingsPanel {...props} health={liveHealth ?? props.health} />;
}

function LiveLearningWorkspace({
  openedConversationId,
  hasOlder,
  ...props
}: Omit<ComponentProps<typeof LearningWorkspace>, "subtitles" | "translatingSubtitleIds"> & {
  openedConversationId: string | null;
}) {
  const liveSubtitles = useSubtitleItems();
  const translatingSubtitleIds = useTranslatingSubtitleIds();
  const subtitles = openedConversationId !== null ? liveSubtitles : EMPTY_SUBTITLES;
  return (
    <LearningWorkspace
      {...props}
      subtitles={subtitles}
      translatingSubtitleIds={translatingSubtitleIds}
      hasOlder={hasOlder && subtitles.length < MAX_SUBTITLE_HISTORY_ITEMS}
    />
  );
}

function LiveConversationStage({
  displayedKey,
  committedKey,
  phase,
  direction,
  openedConversationId,
  hasOlder,
  notice,
  liveViewProps,
}: {
  displayedKey: string | null;
  committedKey: string | null;
  phase: ComponentProps<typeof LiveView>["transitionPhase"];
  direction: string;
  openedConversationId: string | null;
  hasOlder: boolean;
  notice: ReactNode;
  liveViewProps: Omit<
    ComponentProps<typeof LiveView>,
    "subtitles" | "hasOlder" | "translatingSubtitleIds" | "transitionPhase"
  >;
}) {
  const liveSubtitles = useSubtitleItems();
  const translatingSubtitleIds = useTranslatingSubtitleIds();
  const selectedSubtitles = openedConversationId !== null ? liveSubtitles : EMPTY_SUBTITLES;
  const lastLiveSubtitlesRef = useRef<{ key: string | null; subtitles: Subtitle[] }>({
    key: committedKey,
    subtitles: selectedSubtitles,
  });
  const isLive = displayedKey === committedKey && (phase === "idle" || phase === "entering");
  if (isLive) {
    lastLiveSubtitlesRef.current = { key: committedKey, subtitles: selectedSubtitles };
  }
  const displayedSubtitles = isLive
    ? selectedSubtitles
    : displayedKey === lastLiveSubtitlesRef.current.key
      ? lastLiveSubtitlesRef.current.subtitles
      : EMPTY_SUBTITLES;

  return (
    <div
      className="conversation-stage"
      data-transition-phase={phase}
      data-transition-direction={direction}
    >
      {notice}
      <LiveView
        {...liveViewProps}
        subtitles={displayedSubtitles}
        hasOlder={hasOlder && displayedSubtitles.length < MAX_SUBTITLE_HISTORY_ITEMS}
        translatingSubtitleIds={translatingSubtitleIds}
        transitionPhase={phase}
      />
    </div>
  );
}

function PageLoading() {
  const { t } = useTranslation();
  return (
    <div className="empty-state" role="status">
      <LoaderCircle className="spinning" size={22} />
      <p>{t("common.loading")}</p>
    </div>
  );
}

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
  const conversationIds = useMemo(
    () => conversations.conversations.map((item) => item.id),
    [conversations.conversations],
  );
  const liveTargetKey = subtitles.targetViewKey ?? conversationViewKey(
    conversations.selectedConversation?.id ?? null,
    subtitles.focusedSubtitleId ?? null,
  );
  const liveCommittedKey = subtitles.committedViewKey ?? conversationViewKey(
    subtitles.openedConversationId ?? null,
    subtitles.focusedSubtitleId ?? null,
  );
  const liveStage = useConversationTransition({
    targetKey: liveTargetKey,
    committedKey: liveCommittedKey,
    targetId: conversations.selectedConversation?.id ?? null,
    committedId: conversations.displayedConversation?.id ?? subtitles.openedConversationId ?? null,
    orderedIds: conversationIds,
    loading: conversations.selectedLoading,
    data: {
      conversation: conversations.displayedConversation ?? conversations.selectedConversation,
      hasOlder: conversations.selectedConversationHasOlder,
      focusedSubtitleId: subtitles.focusedSubtitleId,
    },
  });
  const stageWaiting = liveStage.phase === "waiting" || liveStage.phase === "skeleton";
  const stageTransitioning = liveStage.phase === "exiting" || stageWaiting;
  const displayedConversation = liveStage.displayedData.conversation;
  const liveScroll = useLiveConversationScroll({
    page,
    activeConversationId: conversations.activeConversation?.id ?? null,
    selectedConversationId: displayedConversation?.id ?? conversations.selectedConversation?.id ?? null,
    openedConversationId: displayedConversation?.id ?? subtitles.openedConversationId,
    loadingConversationSubtitles: stageTransitioning,
    selectedConversationUpdatedAt: displayedConversation?.updatedAt ?? null,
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
  const [visionOpenError, setVisionOpenError] = useState(false);
  useEffect(() => {
    if (hidden || !pendingSearchRef.current || !openGlobalSearchRef.current) return;
    const options = pendingSearchRef.current;
    pendingSearchRef.current = null;
    openGlobalSearchRef.current(options);
  }, [hidden, openGlobalSearchRef, pendingSearchRef]);
  const openVision = useCallback(() => {
    setVisionOpenError(false);
    void openDesktopVision().catch(() => setVisionOpenError(true));
  }, []);
  const chatboxButtonRef = useRef<HTMLButtonElement | null>(null);
  const shellRef = useRef<HTMLDivElement>(null);
  const previewSidebarWidth = useCallback((width: number) => {
    shellRef.current?.style.setProperty("--conversation-sidebar-width", `${width}px`);
  }, []);
  const openTitleSettings = useCallback(() => {
    setSettingsNavigation(null);
    setSettingsInitialCategory("api");
    setPage("settings");
  }, [setPage, setSettingsInitialCategory]);
  const openModelAssignments = useCallback(() => {
    selection.clear();
    runtime.clearErrorFrom("settings");
    setSettingsInitialCategory("api");
    setSettingsNavigation((current) => ({
      category: "api",
      apiTab: "models",
      token: (current?.token ?? 0) + 1,
    }));
    setPage("settings");
  }, [runtime.clearErrorFrom, selection.clear, setPage, setSettingsInitialCategory]);
  const openApiProfiles = useCallback(() => {
    selection.clear();
    runtime.clearErrorFrom("settings");
    setSettingsInitialCategory("api");
    setSettingsNavigation((current) => ({
      category: "api",
      apiTab: "profiles",
      token: (current?.token ?? 0) + 1,
    }));
    setPage("settings");
  }, [runtime.clearErrorFrom, selection.clear, setPage, setSettingsInitialCategory]);
  const openLocalModels = useCallback(() => {
    selection.clear();
    runtime.clearErrorFrom("settings");
    setSettingsInitialCategory("api");
    setSettingsNavigation((current) => ({
      category: "api",
      apiTab: "local",
      token: (current?.token ?? 0) + 1,
    }));
    setPage("settings");
  }, [runtime.clearErrorFrom, selection.clear, setPage, setSettingsInitialCategory]);
  const openRecognition = useCallback(() => {
    selection.clear();
    setSettingsInitialCategory("recognition");
    setSettingsNavigation((current) => ({ category: "recognition", token: (current?.token ?? 0) + 1 }));
    setPage("settings");
  }, [selection.clear, setPage, setSettingsInitialCategory]);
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
  const handlePlayerSource = useCallback(
    (action: Parameters<typeof applyPlayerSourceAction>[1], speaker: Parameters<typeof applyPlayerSourceAction>[2]) =>
      settings.update(current => applyPlayerSourceAction(current, action, speaker)),
    [settings.update],
  );
  const handlePlayerSourceMode = useCallback(
    (mode: Parameters<typeof applyPlayerSourceMode>[1]) =>
      settings.update(current => applyPlayerSourceMode(current, mode)),
    [settings.update],
  );
  const handleProximityChange = useCallback(
    (radius_m: number) => settings.update(current => applyPlayerProximity(current, radius_m)),
    [settings.update],
  );
  const handleViewPriorityChange = useCallback(
    (enabled: boolean, horizontal_fov_deg: number) =>
      settings.update(current => applyPlayerViewPriority(current, enabled, horizontal_fov_deg)),
    [settings.update],
  );
  const handleClearSettingsError = useCallback(
    () => runtime.clearErrorFrom("settings"),
    [runtime.clearErrorFrom],
  );
  const handleStartOnboarding = useCallback(() => {
    if (runtime.health?.capture_requested) return;
    onboarding.restart();
  }, [onboarding.restart, runtime.health?.capture_requested]);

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
    conversations.setSidebarOpen((current) => !current);
  }, [conversations.setSidebarOpen]);
  const openChatbox = useCallback(() => {
    selection.clear();
    chatbox.show();
  }, [chatbox.show, selection.clear]);
  const closeChatbox = useCallback(() => {
    chatbox.close();
    requestAnimationFrame(() => chatboxButtonRef.current?.focus());
  }, [chatbox.close]);

  const handleGlobalOpenConversation = useCallback((conversationId: string) => {
    setPage("live");
    selectConversation(conversationId);
  }, [selectConversation, setPage]);

  const handleSelectHoverPlayer = useCallback((conversationId: string, speakerId: string) => {
    setPage("live");
    selectConversation(conversationId);
    openGlobalSearchRef.current?.({
      tab: "subtitles",
      currentConversationOnly: true,
      speakerId,
      filtersOpen: true,
      query: "",
    });
  }, [selectConversation, setPage]);

  const handleGlobalOpenSubtitle = useCallback((conversationId: string, subtitleId: number) => {
    setPage("live");
    selectConversationAt(conversationId, subtitleId);
  }, [selectConversationAt, setPage]);

  const handleGlobalOpenLearning = useCallback((itemId: number) => {
    selection.clear();
    learning.actions.openLearningItem(itemId);
  }, [learning.actions, selection]);

  const handleGlobalOpenSettings = useCallback((
    category: SettingsCategory,
    apiTab?: ApiSettingsTab,
    highlightText?: string,
  ) => {
    selection.clear();
    setSettingsInitialCategory(category);
    setSettingsNavigation((current) => ({
      category,
      apiTab,
      highlightText,
      token: (current?.token ?? 0) + 1,
    }));
    setPage("settings");
  }, [selection, setPage, setSettingsInitialCategory]);

  const handleGlobalQuickAction = useCallback((action: QuickActionId) => {
    if (action === "newConversation") {
      setPage("live");
      void createConversation();
      return;
    }
    if (action === "toggleChatbox") {
      if (page !== "live") {
        setPage("live");
        openChatbox();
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
  }, [chatbox.open, closeChatbox, compact, createConversation, openChatbox, page, setPage]);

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

  const chatboxVisible = !hidden && page === "live" && chatbox.open;
  const chatboxPresence = useAnimatedPresence(chatboxVisible, hidden || page !== "live" ? 0 : 130);
  const chatboxMounted = !hidden && page === "live" && chatboxPresence.mounted;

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
              conversations={conversations.conversations}
              selectedConversationId={conversations.selectedConversation?.id}
              learningAvailable={Boolean(features?.learning)}
              openSearchRef={openGlobalSearchRef}
              onSelectConversation={handleGlobalOpenConversation}
              onSelectSubtitle={handleGlobalOpenSubtitle}
              onSelectLearningItem={handleGlobalOpenLearning}
              onSelectSettings={handleGlobalOpenSettings}
              onQuickAction={handleGlobalQuickAction}
              onCollectDictionaryEntry={features?.learning ? handleCollectDictionaryEntry : undefined}
            />
          }
        />
      )}
      <div className="app-body">
        {page === "live" && (
          <ConversationSidebar
            open={conversations.sidebarOpen}
            conversations={conversations.conversations}
            activeId={conversations.activeConversation?.id}
            selectedId={conversations.selectedConversation?.id}
            width={conversations.sidebarWidth}
            onPreviewWidth={previewSidebarWidth}
            onWidthChange={conversations.setSidebarWidth}
            onResizeStateChange={setSidebarResizing}
            onToggle={toggleConversationSidebar}
            onNew={createConversation}
            onSelect={selectConversation}
            onRename={conversations.renameConversation}
            onIconChange={conversations.setConversationIcon}
            onResetCustomization={conversations.resetConversationCustomization}
            onDelete={conversations.deleteConversation}
            onGenerateTitle={conversations.generateTitle}
            onGenerateSummary={conversations.generateSummary}
            onSelectPlayer={handleSelectHoverPlayer}
            titleConfigured={titleConfigured}
            onOpenTitleSettings={openTitleSettings}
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
            <Suspense fallback={null}>
              <ChatboxComposer
                draft={chatbox.draft}
                preferredTarget={chatbox.preferredTarget}
                preview={chatbox.preview}
                busy={chatbox.busy}
                feedback={chatbox.feedback}
                translationStale={chatbox.translationStale}
                oscEnabled={settings.value?.osc.enabled ?? false}
                unitextEnabled={settings.value?.unitext?.enabled ?? false}
                languageCodes={providers.translationLanguageCodes}
                allowCustomLanguage={providers.allowCustomTranslationLanguage}
                closing={chatboxPresence.closing}
                onDraftChange={chatbox.setDraft}
                onTranslate={chatbox.translate}
                onSend={chatbox.send}
                onClose={closeChatbox}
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
                  onSource={handlePlayerSource}
                  onSourceMode={handlePlayerSourceMode}
                  onProximityChange={handleProximityChange}
                  onViewPriorityChange={handleViewPriorityChange}
                />}
            />
          }
        >

            {visionOpenError && <ErrorBanner error={t("visionWindow.errors.openFailed")} retryable={false}
              onRetry={openVision} onClose={() => setVisionOpenError(false)} />}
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
                  ? openModelAssignments
                  : showApiProfilesAction
                    ? openApiProfiles
                    : undefined}
                onClose={runtime.dismissError}
              >
                {runtime.errorCode === ALIBABA_FREE_TIER_ERROR && (
                  <AlibabaQuotaHelp
                    detail={runtime.errorDetail}
                    onChangeSource={openRecognition}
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
                notice={
                  !stageWaiting
                  && displayedConversation
                  && conversations.activeConversation
                  && displayedConversation.id !== conversations.activeConversation.id
                  && (
                    <PastConversationNotice
                      conversation={displayedConversation}
                      locale={locale}
                      onReturnCurrent={() => conversations.selectConversation(
                        conversations.activeConversation!.id,
                      )}
                    />
                  )
                }
                liveViewProps={{
                  playerName: settings.value?.vrchat_player_id?.trim() || undefined,
                  hiddenTracks: playerDisplay.hiddenTracks,
                  hiddenSourceLanguages: playerDisplay.hiddenSourceLanguages,
                  scrollContainerRef: liveScroll.liveScrollRef,
                  running:
                    (runtime.health?.capture_requested ?? false)
                    && !stageTransitioning
                    && displayedConversation?.id === conversations.activeConversation?.id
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
                  streamingAnalysisByItem: features?.learning ? learning.workspace.streamingAnalysisByItem : undefined,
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
                }}
              />
            )}

            {page === "learning" && features?.learning && (
              <SectionErrorBoundary section="learning" resetKey={page}>
                <Suspense fallback={<PageLoading />}>
                  <LiveLearningWorkspace
                    openedConversationId={subtitles.openedConversationId}
                    conversation={conversations.selectedConversation}
                    conversations={conversations.conversations}
                    activeConversationId={conversations.activeConversation?.id}
                    onSelectConversation={selectConversation}
                    workspace={learning.workspace}
                    ankiAvailable={features?.anki ?? false}
                    ankiEnabled={Boolean(features?.anki && settings.value?.anki.enabled)}
                    onOpenAiSettings={openTitleSettings}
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
            )}

            {page === "settings" && settings.value && (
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
                    onClearSettingsError={handleClearSettingsError}
                    onTestOsc={settings.testOsc}
                    onStartOnboarding={handleStartOnboarding}
                    updater={integrations.updater}
                  />
                </Suspense>
              </SectionErrorBoundary>
            )}
        </WorkspaceFrame>
      </div>

      {scrollButtonPresence.mounted && (
        <button
          className={`live-scroll-to-bottom${scrollButtonPresence.closing ? " closing" : ""}`}
          type="button"
          disabled={scrollButtonPresence.closing}
          aria-hidden={scrollButtonPresence.closing || undefined}
          tabIndex={scrollButtonPresence.closing ? -1 : undefined}
          aria-label={t(subtitles.focusedSubtitleId !== null
            ? "live.returnToLatest"
            : "live.returnToBottom")}
          data-tooltip={t(subtitles.focusedSubtitleId !== null
            ? "live.returnToLatestShort"
            : "live.returnToBottomShort")}
          onClick={() => {
            if (scrollButtonPresence.closing) return;
            if (subtitles.focusedSubtitleId !== null && conversations.selectedConversation) {
              void subtitles.openConversation(conversations.selectedConversation.id);
            } else {
              liveScroll.scrollLiveViewToBottom();
            }
          }}
        >
          <ChevronDown size={20} strokeWidth={2} />
        </button>
      )}

      <BottomDock
        learningAvailable={features?.learning ?? false}
        chatboxAvailable={settings.value !== null}
        onVision={features?.visual_question_answering && settings.value?.vision.enabled && settings.value.vision.desktop_enabled ? openVision : undefined}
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
          selection.clear();
          if (next === "settings") {
            setSettingsNavigation(null);
            setSettingsInitialCategory("system");
          }
          setPage(next);
        }}
        onPageIntent={preloadPage}
        updateAvailable={integrations.updater.hasUnreadUpdate}
        onCompact={() => void compact.enterCompact()}
        onChatbox={() => {
          if (page !== "live") {
            setPage("live");
            openChatbox();
            return;
          }
          if (chatbox.open) closeChatbox();
          else openChatbox();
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
          <UpdateNotice
            updater={integrations.updater}
            transcriptionRunning={runtime.health?.capture_requested ?? false}
            hideError={page === "settings"}
          />
          <RuntimeUpdateNotice
            enabled={runtime.ready && onboarding.status === "complete" && !appUpdateNoticeVisible}
            onOpenLocalModels={openLocalModels}
          />
          {integrations.updater.detailsOpen && integrations.updater.update && (
            <Suspense fallback={null}>
              <UpdateDetailsDialog
                updater={integrations.updater}
                transcriptionRunning={runtime.health?.capture_requested ?? false}
              />
            </Suspense>
          )}
        </>
      )}
    </div>
  );
}
