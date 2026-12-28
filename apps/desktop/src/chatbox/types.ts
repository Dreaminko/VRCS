import type { ChatboxMessageFormat } from "../shared/protocol/settings";
export type { ChatboxMessageFormat } from "../shared/protocol/settings";

export type ChatboxSendMode = "original" | "translation" | "bilingual";
export type ChatboxOutputTarget = "osc" | "unitext" | "both";
export type ChatboxOverflowPolicy = "block" | "smart_truncate" | "split";

export interface ChatboxTranslationOrigin {
  provider: string;
  model: string | null;
}

export interface ChatboxComposeInput {
  original: string;
  translation: string | null;
  translation_origin: ChatboxTranslationOrigin | null;
  source_language: string | null;
  target_language: string | null;
  send_mode: ChatboxSendMode;
  output_target?: ChatboxOutputTarget;
  message_format: ChatboxMessageFormat;
  custom_format: string | null;
  overflow_policy: ChatboxOverflowPolicy;
}

export interface ChatboxPreview {
  text: string;
  char_count: number;
  limit: number | null;
  over_limit: boolean;
  truncated: boolean;
  sendable: boolean;
  chunks?: string[];
}

export interface ChatboxMessage {
  id: number;
  source: "manual" | "microphone" | "resend" | "osc_inbound" | "lan_display" | "mcp";
  original: string;
  translation: string | null;
  source_language: string | null;
  target_language: string | null;
  send_mode: ChatboxSendMode;
  message_format: ChatboxMessageFormat;
  custom_format: string | null;
  rendered_text: string;
  char_count: number;
  truncated: boolean;
  status: "sent" | "failed";
  error_code: string | null;
  error_detail: string | null;
  resent_from_id: number | null;
  created_at: string;
  sent_at: string | null;
}
