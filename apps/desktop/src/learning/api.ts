import { parseSseJson, request, streamCoreSseResult } from "../core-client/transport";
import type {
  FillBlankGenerateInput,
  FillBlankPrepareInput,
  FillBlankPrepareResponse,
  LearningAnalysisInput,
  LearningAnalysisStreamStage,
  LearningDraftInput,
  LearningExportInput,
  LearningItem,
  LearningItemCreateInput,
  LearningItemKind,
  LearningItemPatchInput,
  LearningItemStatus,
  LearningItemSummary,
  LearningTranslateInput,
  PartialLearningAnalysis,
  SelectionQueryInput,
  SelectionQueryResponse,
} from "./types";

export const AI_REQUEST_TIMEOUT_MS = 125_000;

export const learningApi = {
  learningItems: ({
    status,
    kind,
    q,
    limit = 50,
    beforeId,
    signal,
  }: {
    status?: LearningItemStatus;
    kind?: LearningItemKind;
    q?: string;
    limit?: number;
    beforeId?: number;
    signal?: AbortSignal;
  } = {}) => {
    const params = new URLSearchParams({ limit: String(limit) });
    if (status) params.set("status", status);
    if (kind) params.set("kind", kind);
    const normalizedQuery = q?.trim();
    if (normalizedQuery) params.set("q", normalizedQuery);
    if (beforeId !== undefined) params.set("before_id", String(beforeId));
    return request<LearningItemSummary[]>(`/api/learning/items?${params}`, { signal });
  },
  learningItem: (itemId: number, signal?: AbortSignal) => request<LearningItem>(
    `/api/learning/items/${itemId}`,
    { signal },
  ),
  learningCaptureKeys: () => request<{ keys: string[] }>("/api/learning/capture-keys"),
  createLearningItem: (input: LearningItemCreateInput) => request<LearningItem>(
    "/api/learning/items",
    { method: "POST", body: JSON.stringify(input) },
  ),
  updateLearningItem: (itemId: number, input: LearningItemPatchInput) => request<LearningItem>(
    `/api/learning/items/${itemId}`,
    { method: "PATCH", body: JSON.stringify(input) },
  ),
  archiveLearningItem: (itemId: number) => request<LearningItem>(
    `/api/learning/items/${itemId}/archive`,
    { method: "POST" },
  ),
  restoreLearningItem: (itemId: number) => request<LearningItem>(
    `/api/learning/items/${itemId}/restore`,
    { method: "POST" },
  ),
  deleteLearningItem: (itemId: number) => request<{ deleted: boolean }>(
    `/api/learning/items/${itemId}`,
    { method: "DELETE" },
  ),
  analyzeLearningItem: (itemId: number, input: LearningAnalysisInput, signal?: AbortSignal) => request<LearningItem>(
    `/api/learning/items/${itemId}/analysis`,
    {
      method: "POST",
      body: JSON.stringify(input),
      signal,
      timeoutMs: AI_REQUEST_TIMEOUT_MS,
    },
  ),
  translateLearningItem: (itemId: number, input: LearningTranslateInput) => request<LearningItem>(
    `/api/learning/items/${itemId}/translate`,
    {
      method: "POST",
      body: JSON.stringify(input),
      timeoutMs: AI_REQUEST_TIMEOUT_MS,
    },
  ),
  analyzeLearningItemStream: (
    itemId: number,
    input: LearningAnalysisInput,
    callbacks: {
      onStage?: (stage: LearningAnalysisStreamStage) => void;
      onPartial?: (partial: PartialLearningAnalysis) => void;
    },
    signal?: AbortSignal,
  ): Promise<LearningItem> => streamCoreSseResult<LearningItem>(
    `/api/learning/items/${itemId}/analysis/stream`,
    {
      method: "POST",
      body: JSON.stringify(input),
      signal,
      timeoutMs: AI_REQUEST_TIMEOUT_MS,
    },
    {
      missingResultDetail: "Analysis stream ended without a completed result",
      onEvent: ({ event, data }) => {
        if (event === "stage") {
          const parsed = parseSseJson<{ stage?: LearningAnalysisStreamStage }>(data);
          if (parsed.stage) callbacks.onStage?.(parsed.stage);
        } else if (event === "partial") {
          callbacks.onPartial?.(parseSseJson<PartialLearningAnalysis>(data));
        }
      },
    },
  ),
  querySelection: (input: SelectionQueryInput, signal?: AbortSignal) => request<SelectionQueryResponse>(
    "/api/learning/selection-query",
    {
      method: "POST",
      body: JSON.stringify(input),
      signal,
      timeoutMs: AI_REQUEST_TIMEOUT_MS,
    },
  ),
  querySelectionStream: (
    input: SelectionQueryInput,
    callbacks: { onDelta?: (text: string) => void },
    signal?: AbortSignal,
  ): Promise<SelectionQueryResponse> => streamCoreSseResult<SelectionQueryResponse>(
    "/api/learning/selection-query/stream",
    {
      method: "POST",
      body: JSON.stringify(input),
      signal,
      timeoutMs: AI_REQUEST_TIMEOUT_MS,
    },
    {
      missingResultDetail: "Selection query stream ended without a completed result",
      onEvent: ({ event, data }) => {
        if (event === "delta") {
          const parsed = parseSseJson<{ text?: string }>(data);
          if (parsed.text) callbacks.onDelta?.(parsed.text);
        }
      },
    },
  ),
  generateLearningDraft: (itemId: number, input: LearningDraftInput) => request<LearningItem>(
    `/api/learning/items/${itemId}/draft`,
    { method: "POST", body: JSON.stringify(input) },
  ),
  prepareFillBlank: (
    itemId: number,
    input: FillBlankPrepareInput,
    signal?: AbortSignal,
  ) => request<FillBlankPrepareResponse>(
    `/api/learning/items/${itemId}/fill-blank/prepare`,
    {
      method: "POST",
      body: JSON.stringify(input),
      signal,
      timeoutMs: AI_REQUEST_TIMEOUT_MS,
    },
  ),
  generateFillBlankDraft: (
    itemId: number,
    input: FillBlankGenerateInput,
    signal?: AbortSignal,
  ) => request<LearningItem>(
    `/api/learning/items/${itemId}/fill-blank/generate`,
    {
      method: "POST",
      body: JSON.stringify(input),
      signal,
      timeoutMs: AI_REQUEST_TIMEOUT_MS,
    },
  ),
  exportLearningItem: (itemId: number, input?: LearningExportInput) => request<LearningItem>(
    `/api/learning/items/${itemId}/export`,
    {
      method: "POST",
      body: input ? JSON.stringify(input) : undefined,
    },
  ),
};
