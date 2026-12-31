import { ApiError } from "../core-client/api-error.ts";
import type { ApiSettingsTab } from "../settings/sections/ApiSettingsSection";
import type { SettingsCategory } from "../settings/settings-types";
import type { Page } from "../shared/protocol/lookup";

export type CommandActionKind =
  | "navigate_page"
  | "navigate_settings"
  | "toggle_chatbox"
  | "enter_compact"
  | "open_conversation"
  | "open_subtitle"
  | "open_learning_item"
  | "set_capture"
  | "new_conversation"
  | "apply_language_preset"
  | "update_settings"
  | "send_chatbox"
  | "clear_unitext"
  | "create_learning_item"
  | "add_anki_card"
  | "run_automation"
  | "set_automation_enabled";

export interface SettingsDiffChange {
  path: string;
  before: unknown;
  after: unknown;
}

export interface SettingsPreview {
  change_count: number;
  changes: SettingsDiffChange[];
}

export interface PresetPreview {
  preset_id: string;
  preset_name: string;
}

export interface ChatboxActionPreview {
  rendered_text: string;
  original: string;
  translation?: string | null;
  target_language?: string | null;
  output_target: "osc" | "unitext" | "both";
  char_count: number;
  limit?: number | null;
  over_limit: boolean;
  truncated: boolean;
  chunk_count: number;
}

export interface LearningItemPreview {
  kind: "word" | "sentence" | "excerpt";
  text: string;
  context?: string | null;
  translation?: string | null;
  source_language?: string | null;
  target_language?: string | null;
  subtitle_id?: number | null;
}

export interface AnkiCardPreview {
  front: string;
  back: string;
  reading?: string | null;
  context?: string | null;
  deck: string;
  model: string;
}

export interface AutomationActionPreview {
  id: string;
  name: string;
  icon?: string;
  color?: string;
  enabled?: boolean;
  current_enabled?: boolean;
}

export type CommandReference =
  | {
      kind: "conversation";
      conversation_id: string;
      title: string;
    }
  | {
      kind: "subtitle";
      conversation_id: string;
      subtitle_id: number;
      label: string;
    }
  | {
      kind: "learning_item";
      item_id: number;
      label: string;
    };

export interface CommandToolTrace {
  tool: string;
  ok: boolean;
  count?: number | null;
}

export type CommandPlanStreamStage = "thinking" | "validating";

export interface LiveToolActivity {
  callId: string;
  tool: string;
  status: "running" | "done" | "error";
  count?: number | null;
}

export function applyLiveToolStart(
  current: ReadonlyArray<LiveToolActivity>,
  event: { callId: string; tool: string },
): LiveToolActivity[] {
  if (current.some((item) => item.callId === event.callId)) {
    return [...current];
  }
  return [
    ...current,
    {
      callId: event.callId,
      tool: event.tool,
      status: "running",
      count: null,
    },
  ];
}

export function applyLiveToolDone(
  current: ReadonlyArray<LiveToolActivity>,
  event: { callId: string; tool: string; ok: boolean; count?: number | null },
): LiveToolActivity[] {
  let matched = false;
  const next = current.map((item) => {
    if (item.callId !== event.callId) return item;
    matched = true;
    return {
      ...item,
      tool: event.tool || item.tool,
      status: event.ok ? ("done" as const) : ("error" as const),
      count: event.count ?? null,
    };
  });
  if (!matched) {
    next.push({
      callId: event.callId,
      tool: event.tool,
      status: event.ok ? "done" : "error",
      count: event.count ?? null,
    });
  }
  return next;
}

export interface CommandHistoryTurn {
  role: "user" | "assistant";
  content: string;
}

export type SearchAiActionStatus =
  | "pending"
  | "executing"
  | "executed"
  | "dismissed"
  | "error";

export interface SearchAiTurn {
  id: string;
  role: "user" | "assistant";
  content: string;
  model?: string;
  toolTraces?: CommandToolTrace[];
  references?: CommandReference[];
  action?: PlannedCommandAction | null;
  actionStatus?: SearchAiActionStatus;
  actionError?: string | null;
}

export const MAX_AI_SESSION_HISTORY_TURNS = 6;
export const MAX_AI_SESSION_TURNS = 40;

export function buildCommandHistory(
  turns: ReadonlyArray<Pick<SearchAiTurn, "role" | "content" | "action" | "actionStatus">>,
  maxTurns = MAX_AI_SESSION_HISTORY_TURNS,
): CommandHistoryTurn[] {
  const mapped: CommandHistoryTurn[] = [];
  for (const turn of turns) {
    const trimmed = turn.content.trim();
    if (!trimmed) continue;
    let content = trimmed;
    if (turn.role === "assistant" && turn.action) {
      if (turn.actionStatus === "executed") {
        content = `${trimmed} [Executed: ${turn.action.title}]`;
      } else if (turn.actionStatus === "dismissed") {
        content = `${trimmed} [Cancelled: ${turn.action.title}]`;
      }
    }
    mapped.push({ role: turn.role, content });
  }
  return maxTurns > 0 ? mapped.slice(-maxTurns) : [];
}

export interface PlannedCommandAction {
  kind: CommandActionKind;
  title: string;
  summary?: string | null;
  requires_confirmation: boolean;
  params: Record<string, unknown>;
  preview?:
    | SettingsPreview
    | PresetPreview
    | ChatboxActionPreview
    | LearningItemPreview
    | AnkiCardPreview
    | AutomationActionPreview
    | Record<string, unknown>
    | null;
}

export interface CommandPlanRequest {
  query: string;
  locale?: string;
  current_page?: Page;
  selected_conversation_id?: string;
  history?: CommandHistoryTurn[];
}

export interface CommandPlanResponse {
  reply: string;
  model: string;
  action?: PlannedCommandAction | null;
  references?: CommandReference[];
  tool_traces?: CommandToolTrace[];
}

export interface CommandExecuteRequest {
  kind: CommandActionKind;
  params: Record<string, unknown>;
}

export interface CommandExecuteResponse {
  ok: boolean;
  kind: CommandActionKind;
  result: Record<string, unknown>;
}

export function extractCommandAiError(reason: unknown): { message: string; code?: string } {
  if (reason instanceof ApiError) {
    return { message: reason.message, code: reason.code };
  }
  if (reason instanceof Error) {
    return { message: reason.message };
  }
  return { message: String(reason) };
}

export function readNavigatePageParams(
  params: Record<string, unknown>,
): Page | null {
  const value = params.page;
  if (value === "live" || value === "learning" || value === "automation" || value === "settings") {
    return value;
  }
  return null;
}

export function readNavigateSettingsParams(
  params: Record<string, unknown>,
): { category: SettingsCategory; apiTab?: ApiSettingsTab; highlightText?: string } | null {
  const category = params.category;
  if (typeof category !== "string" || !category) return null;
  const apiTab = params.api_tab === "models" || params.api_tab === "profiles" || params.api_tab === "local"
    ? params.api_tab
    : undefined;
  const highlightText = typeof params.highlight_text === "string" && params.highlight_text.trim()
    ? params.highlight_text.trim()
    : undefined;
  return {
    category: category as SettingsCategory,
    apiTab,
    highlightText,
  };
}

export function readOpenConversationParams(
  params: Record<string, unknown>,
): string | null {
  const value = params.conversation_id;
  if (typeof value !== "string") return null;
  const trimmed = value.trim();
  return trimmed.length > 0 ? trimmed : null;
}

export function readOpenSubtitleParams(
  params: Record<string, unknown>,
): { conversationId: string; subtitleId: number } | null {
  const cid = readOpenConversationParams(params);
  const sid = params.subtitle_id;
  if (!cid || typeof sid !== "number" || !Number.isInteger(sid) || sid <= 0) {
    return null;
  }
  return { conversationId: cid, subtitleId: sid };
}

export function readOpenLearningItemParams(
  params: Record<string, unknown>,
): number | null {
  const id = params.item_id;
  if (typeof id !== "number" || !Number.isInteger(id) || id <= 0) {
    return null;
  }
  return id;
}
