import type { Subtitle } from "../shared/protocol/runtime";

export type {
  SpeakerIdentity,
  Subtitle,
  SubtitleTranslation,
} from "../shared/protocol/runtime";

export interface ConversationSubtitleContext {
  items: Subtitle[];
  target_id: number;
  has_older: boolean;
}

export type SubtitleMatchField = "all" | "original" | "translation";
export type SubtitleSearchSort = "relevance" | "newest" | "oldest";

export interface SubtitleSearchFilters {
  conversationId?: string;
  sources?: Array<NonNullable<Subtitle["source"]>>;
  language?: string;
  targetLanguage?: string;
  matchIn?: SubtitleMatchField;
  speakerId?: string;
  speaker?: string;
  from?: string;
  to?: string;
  sort?: SubtitleSearchSort;
}

export interface SubtitleSearchSpeakerFacet {
  id: string;
  display_name?: string | null;
  user_id?: string | null;
}

export interface SubtitleSearchFacets {
  speakers: SubtitleSearchSpeakerFacet[];
  languages: string[];
}

export interface SubtitleSearchHit {
  subtitle: Subtitle;
  matched_field: "original" | "translation";
  matched_text: string;
}

export interface SubtitleSearchPage {
  items: SubtitleSearchHit[];
  has_more: boolean;
}
