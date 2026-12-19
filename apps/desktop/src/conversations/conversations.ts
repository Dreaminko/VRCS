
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

function sameConversationSummary(a: ConversationSummary, b: ConversationSummary): boolean {
  return a.id === b.id
    && a.title === b.title
    && a.icon === b.icon
    && a.customized === b.customized
    && a.hasCustomTitle === b.hasCustomTitle
    && a.summaryTitle === b.summaryTitle
    && a.summaryIcon === b.summaryIcon
    && a.automaticTitle === b.automaticTitle
    && a.titleStatus === b.titleStatus
    && a.titleError === b.titleError
    && a.summaryText === b.summaryText
    && a.summaryStatus === b.summaryStatus
    && a.summaryError === b.summaryError
    && a.startedAt === b.startedAt
    && a.endedAt === b.endedAt
    && a.updatedAt === b.updatedAt
    && a.subtitleCount === b.subtitleCount
    && a.active === b.active;
}

export function conversationsFromCatalog(
  catalog: ConversationCatalog | null,
  labels: ConversationLabels = DEFAULT_LABELS,
  previous?: readonly ConversationSummary[],
): ConversationSummary[] {
  if (catalog === null) return [];
  const previousById = previous && previous.length > 0
    ? new Map(previous.map((item) => [item.id, item]))
    : null;
  let allReused = previous !== undefined && previous.length === catalog.conversations.length;
  const result = catalog.conversations.map((conversation, index) => {
    const customIcon = isConversationIcon(conversation.icon) ? conversation.icon : null;
    const summaryIcon = isConversationIcon(conversation.summary_icon) ? conversation.summary_icon : null;
    const candidate: ConversationSummary = {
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
    const prev = previousById?.get(conversation.id);
    if (prev && sameConversationSummary(prev, candidate)) {
      if (allReused && previous![index] !== prev) {
        allReused = false;
      }
      return prev;
    }
    allReused = false;
    return candidate;
  });
  return allReused ? (previous as ConversationSummary[]) : result;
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

function compareConversationTimestamps(
  a: ConversationSummary,
  b: ConversationSummary,
): number {
  const aUpdated = conversationTimestampMs(a.updatedAt || a.startedAt);
  const bUpdated = conversationTimestampMs(b.updatedAt || b.startedAt);
  if (aUpdated !== bUpdated) return bUpdated > aUpdated ? 1 : -1;
  const aStarted = conversationTimestampMs(a.startedAt);
  const bStarted = conversationTimestampMs(b.startedAt);
  if (aStarted !== bStarted) return bStarted > aStarted ? 1 : -1;
  return 0;
}

export function sortConversationsByUpdatedAt(
  conversations: readonly ConversationSummary[],
  previousSorted?: readonly ConversationSummary[],
): ConversationSummary[] {
  if (previousSorted && previousSorted.length > 0) {
    const nextById = new Map<string, ConversationSummary>();
    for (const item of conversations) {
      nextById.set(item.id, item);
    }
    if (nextById.size === conversations.length) {
      if (conversations.length === previousSorted.length) {
        let allMatched = true;
        let allSameRef = true;
        let sortKeyChangedIndex = -1;
        let multipleSortKeysChanged = false;
        const nextSorted = new Array<ConversationSummary>(previousSorted.length);

        for (let i = 0; i < previousSorted.length; i += 1) {
          const prev = previousSorted[i];
          const next = nextById.get(prev.id);
          if (!next) {
            allMatched = false;
            break;
          }
          nextSorted[i] = next;
          if (next !== prev) {
            allSameRef = false;
            if (next.updatedAt !== prev.updatedAt || next.startedAt !== prev.startedAt) {
              if (sortKeyChangedIndex === -1) {
                sortKeyChangedIndex = i;
              } else {
                multipleSortKeysChanged = true;
              }
            }
          }
        }

        if (allMatched) {
          if (allSameRef) return previousSorted as ConversationSummary[];
          if (sortKeyChangedIndex === -1) return nextSorted;
          if (!multipleSortKeysChanged) {
            const moved = nextSorted[sortKeyChangedIndex];
            const afterPrev = sortKeyChangedIndex === 0
              || compareConversationTimestamps(nextSorted[sortKeyChangedIndex - 1], moved) <= 0;
            const beforeNext = sortKeyChangedIndex === nextSorted.length - 1
              || compareConversationTimestamps(moved, nextSorted[sortKeyChangedIndex + 1]) <= 0;
            if (afterPrev && beforeNext) {
              return nextSorted;
            }
            nextSorted.splice(sortKeyChangedIndex, 1);
            let low = 0;
            let high = nextSorted.length;
            while (low < high) {
              const mid = (low + high) >>> 1;
              if (compareConversationTimestamps(nextSorted[mid], moved) <= 0) {
                low = mid + 1;
              } else {
                high = mid;
              }
            }
            nextSorted.splice(low, 0, moved);
            return nextSorted;
          }
        }
      } else if (conversations.length === previousSorted.length - 1) {
        const nextSorted: ConversationSummary[] = [];
        let missingCount = 0;
        let sortKeyChanged = false;
        for (const prev of previousSorted) {
          const next = nextById.get(prev.id);
          if (!next) {
            missingCount += 1;
            if (missingCount > 1) break;
            continue;
          }
          if (
            next !== prev
            && (next.updatedAt !== prev.updatedAt || next.startedAt !== prev.startedAt)
          ) {
            sortKeyChanged = true;
            break;
          }
          nextSorted.push(next);
        }
        if (missingCount === 1 && !sortKeyChanged && nextSorted.length === conversations.length) {
          return nextSorted;
        }
      }
    }
  }

  return conversations
    .map((item) => ({
      item,
      updatedMs: conversationTimestampMs(item.updatedAt || item.startedAt),
      startedMs: conversationTimestampMs(item.startedAt),
    }))
    .sort((a, b) => {
      if (a.updatedMs !== b.updatedMs) return b.updatedMs > a.updatedMs ? 1 : -1;
      if (a.startedMs !== b.startedMs) return b.startedMs > a.startedMs ? 1 : -1;
      return 0;
    })
    .map((entry) => entry.item);
}
