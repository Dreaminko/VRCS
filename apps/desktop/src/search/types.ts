import type { SettingsCategory } from "../settings/settings-types";
import type { ApiSettingsTab } from "../settings/sections/ApiSettingsSection";
import type { FeatureSettings } from "../settings/types";
import type { Subtitle, SubtitleMatchField, SubtitleSearchSort } from "../subtitles/types";

export type GlobalSearchTab =
  | "all"
  | "subtitles"
  | "conversations"
  | "learning"
  | "dictionary"
  | "settings";

export type GlobalSearchAsyncDomain = "subtitles" | "learning" | "dictionary";

export type GlobalSearchDatePreset = "all" | "today" | "week" | "month";

export type GlobalSearchSubtitleFilters = {
  currentConversationOnly: boolean;
  source: NonNullable<Subtitle["source"]> | "";
  language: string;
  matchIn: SubtitleMatchField;
  speakerId: string;
  datePreset: GlobalSearchDatePreset;
  sort: SubtitleSearchSort;
};

export type GlobalSearchOpenOptions = {
  tab?: GlobalSearchTab;
  currentConversationOnly?: boolean;
  speakerId?: string;
  filtersOpen?: boolean;
  query?: string;
};

export type SettingsSearchTarget = {
  id: string;
  category: SettingsCategory;
  apiTab?: ApiSettingsTab;
  titleKey: string;
  pathKeys: string[];
  descriptionKey?: string;
  detail?: boolean;
  keywordsKey?: string;
  keywords: string[];
  feature?: keyof FeatureSettings;
  secondaryFeature?: keyof FeatureSettings;
};

export type QuickActionId = "newConversation" | "toggleChatbox" | "enterCompact";

export type QuickActionItem = {
  id: QuickActionId;
  titleKey: string;
  keywordsKey?: string;
  keywords: string[];
};
