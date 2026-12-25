import { lazy, type ComponentProps } from "react";
import { useTranslation } from "react-i18next";
import { LoaderCircle } from "lucide-react";

import { useHealthSelector } from "../core-client/health-store";
import type { Health } from "../core-client/types";
import { useConversationSummaries } from "../conversations/conversation-store";
import { MAX_SUBTITLE_HISTORY_ITEMS } from "../subtitles/subtitle-stream";
import { useSubtitleItems, useTranslatingSubtitleIds } from "../subtitles/subtitle-store";
import type { Subtitle } from "../subtitles/types";
import type { Page } from "../shared/protocol/lookup";

let learningWorkspaceModule: Promise<typeof import("../learning/components/LearningWorkspace")> | undefined;
let automationWorkspaceModule: Promise<typeof import("../automation/components/AutomationWorkspace")> | undefined;
let settingsPanelModule: Promise<typeof import("../settings/SettingsPanel")> | undefined;

function loadLearningWorkspace() {
  learningWorkspaceModule ??= import("../learning/components/LearningWorkspace").catch((error) => {
    learningWorkspaceModule = undefined;
    throw error;
  });
  return learningWorkspaceModule;
}

function loadAutomationWorkspace() {
  automationWorkspaceModule ??= import("../automation/components/AutomationWorkspace").catch((error) => {
    automationWorkspaceModule = undefined;
    throw error;
  });
  return automationWorkspaceModule;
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
export const AutomationWorkspace = lazy(() => loadAutomationWorkspace().then(
  ({ AutomationWorkspace }) => ({ default: AutomationWorkspace }),
));
const SettingsPanel = lazy(() => loadSettingsPanel().then(
  ({ SettingsPanel }) => ({ default: SettingsPanel }),
));
export const ChatboxComposer = lazy(() => import("../chatbox/ChatboxComposer").then(
  ({ ChatboxComposer }) => ({ default: ChatboxComposer }),
));
export const UpdateDetailsDialog = lazy(() => import("../updates/UpdateDetailsDialog").then(
  ({ UpdateDetailsDialog }) => ({ default: UpdateDetailsDialog }),
));

export function preloadPage(page: Page) {
  if (page === "learning") void loadLearningWorkspace().catch(() => undefined);
  if (page === "automation") void loadAutomationWorkspace().catch(() => undefined);
  if (page === "settings") void loadSettingsPanel().catch(() => undefined);
}

export function settingsHealthKey(health: Health | null): string | null {
  if (!health) return null;
  return JSON.stringify({
    ...health,
    network_players: undefined,
    player_audio: health.player_audio ? { ...health.player_audio, players: undefined } : undefined,
    network_capture: health.network_capture ? { ...health.network_capture, players: undefined } : undefined,
  });
}

export function isSettingsHealthEqual(previous: Health | null, next: Health | null): boolean {
  return settingsHealthKey(previous) === settingsHealthKey(next);
}

const EMPTY_SUBTITLES: Subtitle[] = [];

export function LiveSettingsPanel(props: ComponentProps<typeof SettingsPanel>) {
  const liveHealth = useHealthSelector((health) => health, isSettingsHealthEqual);
  return <SettingsPanel {...props} health={liveHealth ?? props.health} />;
}

export function LiveLearningWorkspace({
  openedConversationId,
  selectedConversationId,
  hasOlder,
  ...props
}: Omit<
  ComponentProps<typeof LearningWorkspace>,
  "subtitles" | "translatingSubtitleIds" | "conversation" | "conversations" | "activeConversationId"
> & {
  openedConversationId: string | null;
  selectedConversationId: string | null;
}) {
  const liveSubtitles = useSubtitleItems();
  const translatingSubtitleIds = useTranslatingSubtitleIds();
  const conversations = useConversationSummaries();
  const activeConversation = conversations.find((conversation) => conversation.active)
    ?? conversations[0];
  const selectedConversation = conversations.find(
    (conversation) => conversation.id === selectedConversationId,
  ) ?? activeConversation;
  const subtitles = openedConversationId !== null ? liveSubtitles : EMPTY_SUBTITLES;
  return (
    <LearningWorkspace
      {...props}
      conversation={selectedConversation}
      conversations={conversations}
      activeConversationId={activeConversation?.id}
      subtitles={subtitles}
      translatingSubtitleIds={translatingSubtitleIds}
      hasOlder={hasOlder && subtitles.length < MAX_SUBTITLE_HISTORY_ITEMS}
    />
  );
}

export function PageLoading() {
  const { t } = useTranslation();
  return (
    <div className="empty-state" role="status">
      <LoaderCircle className="spinning" size={22} />
      <p>{t("common.loading")}</p>
    </div>
  );
}
