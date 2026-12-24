import type {
  LanguagePreset,
  OscTranslationStrategy,
  TranslationSettings,
} from "../shared/protocol/models";
import type {
  AudioDevice,
  OscInboundRuntimeStatus,
  OscRuntimeStatus,
  SpeakerIdentity,
  UniTextRuntimeStatus,
  VrchatMuteStatus,
} from "../shared/protocol/runtime";

export type ConnectionState = "connecting" | "connected" | "disconnected";

export interface Health {
  status: string;
  config_schema?: number;
  capture_running: boolean;
  capture_requested: boolean;
  network_capture_requested?: boolean;
  network_capture_running?: boolean;
  network_capture?: PlayerAudioStatus | null;
  microphone_capture_state: "running" | "stopped" | "paused_vrchat_muted";
  audio_device: AudioDevice | null;
  microphone_device?: AudioDevice | null;
  microphone_test_running?: boolean;
  microphone_test_device?: AudioDevice | null;
  asr_status: string;
  vad_backend: string;
  vad_model_version: string | null;
  last_error: string | null;
  player_audio?: PlayerAudioStatus | null;
  /** Current network player identities, independent of the voice subscription. */
  network_players?: { speaker: SpeakerIdentity; selected: boolean; active: boolean; distance_m?: number }[];
  vrchat_chatbox?: ChatboxStatus | null;
  room_context?: RoomContextStatus | null;
  osc?: OscRuntimeStatus;
  osc_inbound?: OscInboundRuntimeStatus;
  unitext?: UniTextRuntimeStatus;
  vrchat_mute_sync: VrchatMuteStatus;
  language_session?: ActiveLanguageSession;
}

export interface RoomContextStatus {
  availability: "unavailable" | "degraded_log_only" | "ready";
  tier: "none" | "log_only" | "network_chatbox" | "network_player_audio";
  revision: number;
  scope_id: string | null;
  world_name: string | null;
  member_count: number;
  active_member_count: number;
}

export interface ChatboxStatus {
  phase: PlayerAudioStatus["phase"];
  received: number;
  accepted: number;
  duplicates: number;
  dropped: number;
  detail: string | null;
}

export interface PlayerAudioStatus {
  players?: { speaker: SpeakerIdentity; selected: boolean; active: boolean; distance_m?: number }[];
  phase: "waiting_game" | "waiting_world" | "authorizing" | "waiting_traffic" | "waiting_key" | "acquiring_key" | "retrying_key" | "streaming" | "failed" | "stopped";
  captured_packets: number;
  captured_inbound_packets?: number;
  captured_outbound_packets?: number;
  decrypted_packets: number;
  decrypted_inbound_packets?: number;
  decrypted_outbound_packets?: number;
  pcm_frames: number;
  active_players: number;
  dropped_frames: number;
  decode_errors: number;
  proximity?: {
    enabled: boolean;
    local_position: boolean;
    tracked_players: number;
    excluded_packets: number;
    unknown_packets: number;
    view_enabled: boolean;
    local_view: boolean;
    in_view_players: number;
  };
  key_scan?: {
    stage: "paging" | "scanning" | "verified" | "cached";
    scanned_bytes: number;
    total_bytes: number;
    candidates_tested: number;
    elapsed_ms: number;
    scan_elapsed_ms: number;
    workers: number;
  } | null;
  detail: string | null;
  capture_backend?: "npcap" | "sio_rcvall" | "sio_rcvall_fallback" | null;
  capture_backend_note?: string | null;
}

export type ActiveLanguageSession =
  | { kind: "global" }
  | ({ kind: "preset"; preset_id: string; preset_name: string } & LanguageSessionSnapshot)
  | ({ kind: "override" } & LanguageSessionSnapshot);

export interface LanguageSessionSnapshot {
  speaker_recognition_languages: LanguagePreset["speaker_recognition_languages"];
  microphone_recognition_languages: LanguagePreset["microphone_recognition_languages"];
  translation: TranslationSettings;
  osc_translation_strategy: OscTranslationStrategy;
}
