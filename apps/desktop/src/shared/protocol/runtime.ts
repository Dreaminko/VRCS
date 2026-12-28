import type { ApiProvider, GlossarySourceStatus } from "./models";

export interface AudioDevice {
  id: number;
  device_key?: string | null;
  name: string;
  is_default: boolean;
  is_loopback: boolean;
  sample_rate: number;
  channels: number;
}

export interface SpeakerIdentity {
  id: string;
  index: number;
  display_name?: string | null;
  user_id?: string | null;
}

export interface LiveTranscription {
  speaker?: SpeakerIdentity | null;
  type: "partial";
  utterance_id: string;
  /** Local first-seen time, preserved across streaming updates. */
  received_at?: number;
  source_utterance_id?: string | null;
  completed_original?: string | null;
  conversation_preview?: { text: string; translation: string } | null;
  source: "speaker" | "microphone";
  text: string;
  language?: string | null;
  detected_language?: string | null;
  translation?: string;
  target_language?: string;
}

export interface AudioLevel {
  type: "audio_level";
  source: "speaker" | "microphone";
  rms_dbfs: number;
  peak_dbfs: number;
  speech: boolean;
}

export interface SubtitleTranslation {
  source_group?: { subtitle_ids: number[]; text: string };
  text: string;
  source_language: string | null;
  target_language: string;
  provider: ApiProvider | "local";
  model: string | null;
  created_at: string;
}

export interface Subtitle {
  /** Runtime link from the subtitle event; not stored in history. */
  utterance_id?: string;
  speaker?: SpeakerIdentity | null;
  id: number | null;
  text: string;
  language: string | null;
  detected_language?: string | null;
  started_at: number | null;
  ended_at: number | null;
  created_at: string;
  conversation_id?: string | null;
  source?: "speaker" | "microphone" | "chatbox" | "vrchat_chatbox" | "world";
  translations: SubtitleTranslation[];
  translation_partial?: {
    text: string;
    target_language: string;
  };
}

export interface VrchatMuteStatus {
  enabled: boolean;
  connection: "disabled" | "discovering" | "connected" | "unavailable";
  muted: boolean | null;
  last_error: string | null;
}

export interface OscInboundRuntimeStatus {
  enabled: boolean;
  state: "disabled" | "listening" | "error";
  listen_address: string | null;
  received_packets: number;
  intercepted_chatbox_messages: number;
  forwarded_packets: number;
  dropped_messages: number;
  decode_errors: number;
  last_received_at: string | null;
  last_error: string | null;
}

export interface OscRuntimeStatus {
  enabled: boolean;
  target: string;
  status: "disabled" | "ready" | "error";
  last_error: string | null;
  last_sent_at: string | null;
  dropped_messages: number;
  send_gate: "open" | "blocked_vrchat_muted" | "blocked_mute_unknown";
}

export type UniTextTier = "auto" | "lite" | "compact" | "balanced" | "standard" | "turbo";

export interface UniTextRuntimeStatus {
  enabled: boolean;
  status: "disabled" | "discovering" | "not_detected" | "ready" | "error";
  target: string;
  detected_tier: Exclude<UniTextTier, "auto"> | null;
  active_tier: Exclude<UniTextTier, "auto"> | null;
  last_error: string | null;
  last_sent_at: string | null;
}

export interface CoreConversation {
  id: string;
  started_at: string;
  ended_at: string | null;
  automatic_title: string | null;
  summary_title?: string | null;
  summary_icon?: string | null;
  title_generation_status?: "idle" | "pending" | "running" | "ready" | "failed";
  title_generation_error_code?: string | null;
  summary_text?: string | null;
  summary_generation_status?: "idle" | "pending" | "running" | "ready" | "failed";
  summary_generation_error_code?: string | null;
  custom_title: string | null;
  icon: string | null;
  subtitle_count: number;
  updated_at: string;
  active: boolean;
}

export interface ConversationCatalog {
  conversations: CoreConversation[];
}

export type ConversationCatalogEvent =
  | { type: "conversation_catalog"; sequence: number; catalog: ConversationCatalog }
  | { type: "conversation_updated"; sequence: number; conversation: CoreConversation }
  | { type: "conversation_deleted"; sequence: number; id: string };

export type LanPairingPinSource = "local" | "remote";

export type LanPairingPinEventReason =
  | "requested"
  | "created"
  | "claimed"
  | "cancelled"
  | "exhausted"
  | "stopped";

export interface LanPairingPinStatus {
  active: boolean;
  pin: string | null;
  expires_in_seconds: number;
  source?: LanPairingPinSource | null;
  requester_name?: string | null;
  requester_addr?: string | null;
}

export interface LanPairingPinEvent {
  status: LanPairingPinStatus;
  reason: LanPairingPinEventReason;
}

export type AutomationNotifyChannel = "in_app" | "system" | "both";

export interface AutomationExecutedNotification {
  title?: string | null;
  message: string;
  tone: "info" | "success" | "warning";
  channel?: AutomationNotifyChannel;
}

export interface AutomationExecutedEvent {
  automation_id: string;
  automation_name: string;
  status: "succeeded" | "skipped" | "cancelled" | "failed";
  trigger_type: string;
  undo_available: boolean;
  mutated_runtime?: boolean;
  executed_any?: boolean;
  notify_on_success?: boolean;
  notifications: AutomationExecutedNotification[];
  error?: string | null;
  finished_at: string;
}

export type SubtitleStreamMessage =
  | { type: "resync_required" }
  | { type: "settings_updated"; revision: string }
  | { type: "language_session_updated"; language_session: unknown }
  | { type: "automation_executed"; event: AutomationExecutedEvent }
  | { type: "glossary_status_updated"; statuses: GlossarySourceStatus[] }
  | { type: "lan_pairing_pin_updated"; status: LanPairingPinStatus; reason: LanPairingPinEventReason }
  | { type: "lan_active_requests_updated"; active_requests: number }
  | { type: "lan_display_clients_updated"; connected_clients: number }
  | { type: "speaker_updated"; speaker: SpeakerIdentity }
  | { type: "subtitle"; subtitle: Subtitle; utterance_id?: string }
  | { type: "conversation_catalog"; catalog: ConversationCatalog }
  | { type: "conversation_updated"; conversation: CoreConversation }
  | { type: "conversation_deleted"; id: string }
  | (Omit<LiveTranscription, "type"> & { type: "live_translation_updated"; translation: string; target_language: string })
  | LiveTranscription
  | AudioLevel
  | { type: "vrchat_mute_status"; status: VrchatMuteStatus }
  | {
      type: "recognition_cancelled";
      utterance_id: string;
      source: LiveTranscription["source"];
      reason: string;
    }
  | { type: "recognition_reset"; source?: LiveTranscription["source"] }
  | {
      type: "failed";
      utterance_id?: string | null;
      source?: LiveTranscription["source"];
      code?: string;
      detail?: string;
    }
  | { type: "translation_started"; subtitle_id: number; target_language: string; preferred?: boolean }
  | {
      type: "translation_partial";
      subtitle_id: number;
      text: string;
      target_language: string;
      preferred?: boolean;
    }
  | {
      type: "translation_completed";
      subtitle_id: number;
      translation: SubtitleTranslation;
      preferred?: boolean;
    }
  | {
      type: "translations_replaced";
      subtitle_id: number;
      translations: SubtitleTranslation[];
    }
  | {
      type: "translation_failed";
      subtitle_id: number;
      target_language: string;
      preferred?: boolean;
      code?: string;
      detail?: string;
    };
