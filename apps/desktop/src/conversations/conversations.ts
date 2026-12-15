
export const CONVERSATION_ICON_KEYS = [
  "message",
  "game",
  "headphones",
  "languages",
  "study",
  "users",
  "bookmark",
  "sparkles",
  "mic",
  "music",
  "video",
  "globe",
  "heart",
  "star",
  "coffee",
  "trophy",
] as const;

export type ConversationIcon = typeof CONVERSATION_ICON_KEYS[number];

export interface CoreConversation {
  id: string;
  started_at: string;
  ended_at: string | null;
  automatic_title: string | null;
  summary_title?: string | null;
  summary_icon?: string | null;
  title_generation_status?: "idle" | "pending" | "running" | "ready" | "failed";
  title_generation_error_code?: string | null;
  summary_text?: string | null;
  summary_generation_status?: "idle" | "pending" | "running" | "ready" | "failed";
  summary_generation_error_code?: string | null;
  custom_title: string | null;
  icon: string | null;
  subtitle_count: number;
  updated_at: string;
  active: boolean;
}

export interface ConversationCatalog {
  conversations: CoreConversation[];
}

export type ConversationPreviewPlayer = {
  key: string;
  speaker_id: string | null;
  display_name: string | null;
  user_id: string | null;
  search_key: string;
  subtitle_count: number;
  sources: string[];
  last_spoke_at: string;
};

export type ConversationPreviewExcerpt = {
  source: string;
  speaker_name: string | null;
  text: string;
  translation: string | null;
};

export type ConversationPreview = {
  conversation_id: string;
  players: ConversationPreviewPlayer[];
  total_player_count: number;
  unidentified_speaker_count: number;
  self_subtitle_count: number;
  worlds: string[];
  languages: string[];
  recent_excerpt: ConversationPreviewExcerpt | null;
};

export type ConversationSummary = {
  id: string;
  title: string;
  icon: ConversationIcon;
  customized: boolean;
  hasCustomTitle: boolean;
  summaryTitle: string | null;
  summaryIcon: ConversationIcon | null;
  automaticTitle: string | null;
  titleStatus: NonNullable<CoreConversation["title_generation_status"]>;
  titleError: string | null;
  summaryText: string | null;
  summaryStatus: NonNullable<CoreConversation["summary_generation_status"]>;
  summaryError: string | null;
  startedAt: string;
  endedAt: string | null;
  updatedAt: string;
  subtitleCount: number;
  active: boolean;
};


interface ConversationLabels {
  untitled: string;
  newConversation: string;
}

const DEFAULT_LABELS: ConversationLabels = {
  untitled: "未命名对话",
  newConversation: "新对话",
};

const VALID_ICONS = new Set<string>(CONVERSATION_ICON_KEYS);

export function isConversationIcon(value: unknown): value is ConversationIcon {
  return typeof value === "string" && VALID_ICONS.has(value);
}

function catalogTitle(
  conversation: CoreConversation,
  labels: ConversationLabels,
): string {
  const customTitle = conversation.custom_title?.trim();
  if (customTitle) return customTitle;
  const summaryTitle = conversation.summary_title?.trim();
  if (summaryTitle) return summaryTitle;
  const automaticTitle = conversation.automatic_title?.trim();
  if (automaticTitle) return automaticTitle;
  return conversation.active && conversation.subtitle_count === 0
    ? labels.newConversation
    : labels.untitled;
}

export function conversationsFromCatalog(
  catalog: ConversationCatalog | null,
  labels: ConversationLabels = DEFAULT_LABELS,
): ConversationSummary[] {
  if (catalog === null) return [];
  return catalog.conversations.map((conversation) => {
    const customIcon = isConversationIcon(conversation.icon) ? conversation.icon : null;
    const summaryIcon = isConversationIcon(conversation.summary_icon) ? conversation.summary_icon : null;
    return {
      id: conversation.id,
      title: catalogTitle(conversation, labels),
      icon: customIcon ?? summaryIcon ?? "message",
      customized: Boolean(conversation.custom_title?.trim() || conversation.icon),
      hasCustomTitle: Boolean(conversation.custom_title?.trim()),
      summaryTitle: conversation.summary_title ?? null,
      summaryIcon,
      automaticTitle: conversation.automatic_title ?? null,
      titleStatus: conversation.title_generation_status ?? "idle",
      titleError: conversation.title_generation_error_code ?? null,
      summaryText: conversation.summary_text ?? null,
      summaryStatus: conversation.summary_generation_status ?? "idle",
      summaryError: conversation.summary_generation_error_code ?? null,
      startedAt: conversation.started_at,
      endedAt: conversation.ended_at,
      updatedAt: conversation.updated_at,
      subtitleCount: conversation.subtitle_count,
      active: conversation.active,
    };
  });
}

export function matchingConversationTitles(
  conversations: ConversationSummary[],
  query: string,
): ConversationSummary[] {
  const keyword = query.trim().toLocaleLowerCase();
  if (!keyword) return [];
  return conversations.filter((item) =>
    [item.title, item.summaryTitle, item.automaticTitle]
      .some((candidate) => candidate?.toLocaleLowerCase().includes(keyword)),
  );
}

function conversationTimestampMs(value: string): number {
  const timestamp = Date.parse(value);
  return Number.isFinite(timestamp) ? timestamp : Number.NEGATIVE_INFINITY;
}

function compareConversationTimestampsDesc(a: string, b: string): number {
  const aMs = conversationTimestampMs(a);
  const bMs = conversationTimestampMs(b);
  if (aMs === bMs) return 0;
  return bMs > aMs ? 1 : -1;
}

export function sortConversationsByUpdatedAt(
  conversations: readonly ConversationSummary[],
): ConversationSummary[] {
  return [...conversations].sort((a, b) => {
    const updatedOrder = compareConversationTimestampsDesc(
      a.updatedAt || a.startedAt,
      b.updatedAt || b.startedAt,
    );
    if (updatedOrder !== 0) return updatedOrder;
    return compareConversationTimestampsDesc(a.startedAt, b.startedAt);
  });
}
