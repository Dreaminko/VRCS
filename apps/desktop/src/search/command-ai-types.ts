import { ApiError } from "../core-client/api-error.ts";
import type { ApiSettingsTab } from "../settings/sections/ApiSettingsSection";
import type { SettingsCategory } from "../settings/settings-types";
import type { Page } from "../shared/protocol/lookup";

export type CommandActionKind =
  | "navigate_page"
  | "navigate_settings"
  | "toggle_chatbox"
  | "enter_compact"
  | "set_capture"
  | "new_conversation"
  | "apply_language_preset"
  | "update_settings";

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

export interface PlannedCommandAction {
  kind: CommandActionKind;
  title: string;
  summary?: string | null;
  requires_confirmation: boolean;
  params: Record<string, unknown>;
  preview?: SettingsPreview | PresetPreview | Record<string, unknown> | null;
}

export interface CommandPlanRequest {
  query: string;
  locale?: string;
  current_page?: Page;
}

export interface CommandPlanResponse {
  reply: string;
  model: string;
  action?: PlannedCommandAction | null;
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
