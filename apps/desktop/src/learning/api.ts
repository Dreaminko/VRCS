import { ApiError } from "../core-client/api-error";
import { request, streamCoreSse } from "../core-client/transport";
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

function parseSseJson<T>(data: string): T {
  try {
    return JSON.parse(data) as T;
  } catch (error) {
    throw new ApiError({
      code: "http.unexpected_response",
      detail: error instanceof Error ? error.message : "Malformed streaming payload",
      status: 502,
    });
  }
}

function parseStreamError(data: string): ApiError {
  const payload = parseSseJson<{ code?: string; message?: string; params?: Record<string, unknown> }>(data);
  return new ApiError({
    code: payload.code || "http.unexpected_response",
    detail: payload.message || "Streaming request failed",
    params: payload.params,
    status: 502,
  });
}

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
  analyzeLearningItemStream: async (
    itemId: number,
    input: LearningAnalysisInput,
    callbacks: {
      onStage?: (stage: LearningAnalysisStreamStage) => void;
      onPartial?: (partial: PartialLearningAnalysis) => void;
    },
    signal?: AbortSignal,
  ): Promise<LearningItem> => {
    let doneItem: LearningItem | null = null;
    await streamCoreSse(
      `/api/learning/items/${itemId}/analysis/stream`,
      {
        method: "POST",
        body: JSON.stringify(input),
        signal,
        timeoutMs: AI_REQUEST_TIMEOUT_MS,
      },
      ({ event, data }) => {
        if (event === "stage") {
          const parsed = parseSseJson<{ stage?: LearningAnalysisStreamStage }>(data);
          if (parsed.stage) callbacks.onStage?.(parsed.stage);
        } else if (event === "partial") {
          callbacks.onPartial?.(parseSseJson<PartialLearningAnalysis>(data));
        } else if (event === "done") {
          doneItem = parseSseJson<LearningItem>(data);
        } else if (event === "error") {
          throw parseStreamError(data);
        }
      },
    );
    if (!doneItem) {
      throw new ApiError({
        code: "http.unexpected_response",
        detail: "Analysis stream ended without a completed result",
        status: 502,
      });
    }
    return doneItem;
  },
  querySelection: (input: SelectionQueryInput, signal?: AbortSignal) => request<SelectionQueryResponse>(
    "/api/learning/selection-query",
    {
      method: "POST",
      body: JSON.stringify(input),
      signal,
      timeoutMs: AI_REQUEST_TIMEOUT_MS,
    },
  ),
  querySelectionStream: async (
    input: SelectionQueryInput,
    callbacks: { onDelta?: (text: string) => void },
    signal?: AbortSignal,
  ): Promise<SelectionQueryResponse> => {
    let doneResponse: SelectionQueryResponse | null = null;
    await streamCoreSse(
      "/api/learning/selection-query/stream",
      {
        method: "POST",
        body: JSON.stringify(input),
        signal,
        timeoutMs: AI_REQUEST_TIMEOUT_MS,
      },
      ({ event, data }) => {
        if (event === "delta") {
          const parsed = parseSseJson<{ text?: string }>(data);
          if (parsed.text) callbacks.onDelta?.(parsed.text);
        } else if (event === "done") {
          doneResponse = parseSseJson<SelectionQueryResponse>(data);
        } else if (event === "error") {
          throw parseStreamError(data);
        }
      },
    );
    if (!doneResponse) {
      throw new ApiError({
        code: "http.unexpected_response",
        detail: "Selection query stream ended without a completed result",
        status: 502,
      });
    }
    return doneResponse;
  },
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
