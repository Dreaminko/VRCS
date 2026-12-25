import { ApiError } from "../core-client/api-error";
import { request, streamCoreSse } from "../core-client/transport";
import type {
  CommandExecuteRequest,
  CommandExecuteResponse,
  CommandPlanRequest,
  CommandPlanResponse,
  CommandPlanStreamStage,
} from "./command-ai-types";

export {
  MAX_AI_SESSION_HISTORY_TURNS,
  applyLiveToolDone,
  applyLiveToolStart,
  buildCommandHistory,
  extractCommandAiError,
  readNavigatePageParams,
  readNavigateSettingsParams,
  readOpenConversationParams,
  readOpenLearningItemParams,
  readOpenSubtitleParams,
  type AnkiCardPreview,
  type AutomationActionPreview,
  type ChatboxActionPreview,
  type CommandActionKind,
  type CommandExecuteRequest,
  type CommandExecuteResponse,
  type CommandHistoryTurn,
  type CommandPlanRequest,
  type CommandPlanResponse,
  type CommandPlanStreamStage,
  type CommandReference,
  type CommandToolTrace,
  type LearningItemPreview,
  type LiveToolActivity,
  type PlannedCommandAction,
  type PresetPreview,
  type SearchAiActionStatus,
  type SearchAiTurn,
  type SettingsDiffChange,
  type SettingsPreview,
} from "./command-ai-types";

const SEARCH_AI_TIMEOUT_MS = 120_000;

export interface CommandPlanStreamCallbacks {
  onStage?: (stage: CommandPlanStreamStage) => void;
  onToolStart?: (event: { callId: string; tool: string }) => void;
  onToolDone?: (event: { callId: string; tool: string; ok: boolean; count?: number | null }) => void;
  onPartialReply?: (reply: string) => void;
}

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

export const commandAiApi = {
  plan(input: CommandPlanRequest, signal?: AbortSignal): Promise<CommandPlanResponse> {
    return request<CommandPlanResponse>("/api/search/ai/plan", {
      method: "POST",
      body: JSON.stringify(input),
      signal,
      timeoutMs: SEARCH_AI_TIMEOUT_MS,
    });
  },

  async planStream(
    input: CommandPlanRequest,
    callbacks: CommandPlanStreamCallbacks,
    signal?: AbortSignal,
  ): Promise<CommandPlanResponse> {
    let doneResponse: CommandPlanResponse | null = null;
    await streamCoreSse(
      "/api/search/ai/plan/stream",
      {
        method: "POST",
        body: JSON.stringify(input),
        signal,
        timeoutMs: SEARCH_AI_TIMEOUT_MS,
      },
      ({ event, data }) => {
        if (event === "stage") {
          const parsed = parseSseJson<{ stage?: CommandPlanStreamStage }>(data);
          if (parsed.stage) callbacks.onStage?.(parsed.stage);
        } else if (event === "tool_start") {
          const parsed = parseSseJson<{ call_id?: string; tool?: string }>(data);
          if (parsed.call_id && parsed.tool) {
            callbacks.onToolStart?.({ callId: parsed.call_id, tool: parsed.tool });
          }
        } else if (event === "tool_done") {
          const parsed = parseSseJson<{
            call_id?: string;
            tool?: string;
            ok?: boolean;
            count?: number | null;
          }>(data);
          if (parsed.call_id && parsed.tool) {
            callbacks.onToolDone?.({
              callId: parsed.call_id,
              tool: parsed.tool,
              ok: Boolean(parsed.ok),
              count: parsed.count ?? null,
            });
          }
        } else if (event === "partial") {
          const parsed = parseSseJson<{ reply?: string }>(data);
          if (typeof parsed.reply === "string") {
            callbacks.onPartialReply?.(parsed.reply);
          }
        } else if (event === "done") {
          doneResponse = parseSseJson<CommandPlanResponse>(data);
        } else if (event === "error") {
          throw parseStreamError(data);
        }
      },
    );
    if (!doneResponse) {
      throw new ApiError({
        code: "http.unexpected_response",
        detail: "Search AI stream ended without a completed result",
        status: 502,
      });
    }
    return doneResponse;
  },

  execute(input: CommandExecuteRequest, signal?: AbortSignal): Promise<CommandExecuteResponse> {
    return request<CommandExecuteResponse>("/api/search/ai/execute", {
      method: "POST",
      body: JSON.stringify(input),
      signal,
    });
  },
};
