import { request } from "../core-client/transport";
import type {
  CommandExecuteRequest,
  CommandExecuteResponse,
  CommandPlanRequest,
  CommandPlanResponse,
} from "./command-ai-types";

export {
  extractCommandAiError,
  readNavigatePageParams,
  readNavigateSettingsParams,
  type CommandActionKind,
  type CommandExecuteRequest,
  type CommandExecuteResponse,
  type CommandPlanRequest,
  type CommandPlanResponse,
  type PlannedCommandAction,
  type PresetPreview,
  type SettingsDiffChange,
  type SettingsPreview,
} from "./command-ai-types";

export const commandAiApi = {
  plan(input: CommandPlanRequest, signal?: AbortSignal): Promise<CommandPlanResponse> {
    return request<CommandPlanResponse>("/api/search/ai/plan", {
      method: "POST",
      body: JSON.stringify(input),
      signal,
      timeoutMs: 90_000,
    });
  },

  execute(input: CommandExecuteRequest, signal?: AbortSignal): Promise<CommandExecuteResponse> {
    return request<CommandExecuteResponse>("/api/search/ai/execute", {
      method: "POST",
      body: JSON.stringify(input),
      signal,
    });
  },
};
