import { request } from "../core-client/transport";
import type {
  Subtitle,
  SubtitleSearchFacets,
  SubtitleSearchFilters,
  SubtitleSearchPage,
  SubtitleTranslation,
} from "./types";

export const subtitlesApi = {
  subtitles: ({ limit = 100, beforeId }: { limit?: number; beforeId?: number } = {}) => {
    const params = new URLSearchParams({ limit: String(limit) });
    if (beforeId !== undefined) params.set("before_id", String(beforeId));
    return request<Subtitle[]>(`/api/subtitles?${params}`);
  },
  translateSubtitle: (subtitleId: number) => request<{ translations: SubtitleTranslation[] }>(
    `/api/subtitles/${subtitleId}/translation`,
    { method: "POST", body: JSON.stringify({}) },
  ).then((response) => response.translations),
  previewTranslation: (
    text: string,
    sourceLanguage?: string | null,
    targetLanguage?: string,
  ) => request<SubtitleTranslation>("/api/translations/preview", {
    method: "POST",
    body: JSON.stringify({
      text,
      source_language: sourceLanguage,
      target_language: targetLanguage,
    }),
  }),
  search: (
    query: string,
    {
      limit = 50,
      offset = 0,
      filters,
      signal,
    }: {
      limit?: number;
      offset?: number;
      filters?: SubtitleSearchFilters;
      signal?: AbortSignal;
    } = {},
  ) => {
    const params = new URLSearchParams({
      limit: String(limit),
      offset: String(offset),
    });
    const trimmedQuery = query.trim();
    if (trimmedQuery) params.set("q", trimmedQuery);
    if (filters?.conversationId) params.set("conversation_id", filters.conversationId);
    if (filters?.sources?.length) params.set("source", filters.sources.join(","));
    if (filters?.language) params.set("language", filters.language);
    if (filters?.targetLanguage) params.set("target_language", filters.targetLanguage);
    if (filters?.matchIn && filters.matchIn !== "all") params.set("match_in", filters.matchIn);
    if (filters?.speakerId) params.set("speaker_id", filters.speakerId);
    if (filters?.speaker) params.set("speaker", filters.speaker);
    if (filters?.from) params.set("from", filters.from);
    if (filters?.to) params.set("to", filters.to);
    if (filters?.sort && filters.sort !== "relevance") params.set("sort", filters.sort);
    return request<SubtitleSearchPage>(`/api/subtitles/search?${params}`, { signal });
  },
  searchFacets: (conversationId?: string, signal?: AbortSignal) => {
    const params = new URLSearchParams();
    if (conversationId) params.set("conversation_id", conversationId);
    const suffix = params.toString();
    return request<SubtitleSearchFacets>(
      `/api/subtitles/search/facets${suffix ? `?${suffix}` : ""}`,
      { signal },
    );
  },
};
