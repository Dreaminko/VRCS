import type {
  ModelSelection,
  ReasoningSetting,
  TranslationTargetSettings,
} from "../shared/protocol/models";
import type { UniTextTier } from "../shared/protocol/runtime";

export type {
  LanPairingPinEvent,
  LanPairingPinEventReason,
  LanPairingPinSource,
  LanPairingPinStatus,
  OscInboundRuntimeStatus,
  OscRuntimeStatus,
  UniTextRuntimeStatus,
  UniTextTier,
  VrchatMuteStatus,
} from "../shared/protocol/runtime";

export interface ExternalApiSettings {
  enabled: boolean;
  host: string;
  port: number;
  require_token: boolean;
}

export interface ExternalApiRuntimeStatus {
  state: "disabled" | "running" | "failed";
  address: string | null;
  error: string | null;
}

export interface McpPermissionsSettings {
  allow_read: boolean;
  allow_learning_write: boolean;
  allow_chatbox_send: boolean;
  allow_runtime_control: boolean;
  allow_settings_write: boolean;
}

export interface McpSettings {
  enabled: boolean;
  host: string;
  port: number;
  require_token: boolean;
  permissions: McpPermissionsSettings;
}

export interface McpRuntimeStatus {
  state: "disabled" | "running" | "failed";
  address: string | null;
  active_sessions: number;
  active_tools: number;
  error: string | null;
}

export interface LanServerExportsSettings {
  asr_qwen: boolean;
  translation_plamo: boolean;
  llm_llama: boolean;
}

export interface LanServerSettings {
  enabled: boolean;
  host: string;
  port: number;
  node_name: string;
  mdns_enabled: boolean;
  allow_private_networks_only: boolean;
  exports: LanServerExportsSettings;
}

export interface LanServerRuntimeStatus {
  state: "disabled" | "running" | "failed";
  address: string | null;
  lan_addresses: string[];
  cert_fingerprint: string | null;
  mdns_active: boolean;
  active_requests: number;
  error: string | null;
}

export interface DiscoveredLanServer {
  name: string;
  host: string;
  port: number;
  base_url: string;
  tls_cert_sha256: string;
  caps: string[];
}

export interface LanPairRequestResult {
  expires_in_seconds: number;
  node_name: string;
  api_version: number;
}

export interface LanPairClaimResult {
  token: string;
  node_name: string;
  api_version: number;
}

export interface VrcxSettings {
  enabled: boolean;
  port: number;
  include_in_llm_context: boolean;
  include_in_asr_context: boolean;
}

export interface VrcxRuntimeStatus {
  state: "disabled" | "missing_token" | "connecting" | "connected" | "error";
  app_version: string | null;
  protocol: number | null;
  world_name: string | null;
  member_count: number;
  last_updated_at: string | null;
  error: string | null;
}

export type VrOverlayTranslationDisplay = "preferred_only" | "all_languages";
export type VrOverlayBackend = "auto" | "openvr" | "openxr";
export type VrOverlayActiveBackend = Exclude<VrOverlayBackend, "auto">;
export type VrOverlayHand = "left" | "right" | "dominant";
export type VrOverlayControllerHand = "left" | "right";
export type VrOverlayWristMenuItemId =
  | "wrist"
  | "headset"
  | "osc"
  | "ocr_gesture"
  | "players"
  | "network_capture"
  | "capture"
  | "settings"
  | "unitext"
  | "osc_mute_sync"
  | "translation"
  | "ocr"
  | "vision"
  | "layout_edit";

export interface VrOverlayHeadsetSettings {
  enabled: boolean;
  show_partials: boolean;
  show_translation_partials: boolean;
  include_speaker: boolean;
  include_microphone: boolean;
  include_chatbox: boolean;
  offset_x_m: number;
  offset_y_m: number;
  distance_m: number;
  pitch_deg: number;
  yaw_deg: number;
  roll_deg: number;
  width_m: number;
  opacity: number;
  display_seconds: number;
  fade_seconds: number;
  font_size_px: number;
  lines_per_language: number;
  background_opacity: number;
  vr_drag_edit_enabled: boolean;
}

export interface VrOverlayWristSettings {
  anchor_mode: "wrist" | "world";
  follow_view: boolean;
  enabled: boolean;
  hand: VrOverlayHand;
  dominant_hand: VrOverlayControllerHand;
  show_partials: boolean;
  show_translation_partials: boolean;
  include_speaker: boolean;
  include_microphone: boolean;
  include_chatbox: boolean;
  max_entries: number;
  idle_hide_seconds: number;
  offset_x_m: number;
  offset_y_m: number;
  offset_z_m: number;
  pitch_deg: number;
  yaw_deg: number;
  roll_deg: number;
  width_m: number;
  opacity: number;
  font_size_px: number;
  background_opacity: number;
}

export interface VrOverlayWristMenuSettings {
  enabled: boolean;
  hand: VrOverlayControllerHand;
  offset_x_m: number;
  offset_y_m: number;
  offset_z_m: number;
  pitch_deg: number;
  yaw_deg: number;
  roll_deg: number;
  width_m: number;
  opacity?: number;
  items?: VrOverlayWristMenuItemId[];
}

export interface VrOverlaySettings {
  wrist_menu: VrOverlayWristMenuSettings;
  enabled: boolean;
  backend: VrOverlayBackend;
  translation_display: VrOverlayTranslationDisplay;
  headset: VrOverlayHeadsetSettings;
  wrist: VrOverlayWristSettings;
}

export interface OcrVisionModelSettings {
  use_default_model?: boolean;
  profile_id: string | null;
  model: string;
  thinking_enabled: boolean;
  reasoning_control?: ReasoningSetting | null;
}

export interface VrOcrSettings {
  model_selection?: ModelSelection;
  use_vision_model?: boolean;
  vision_model?: OcrVisionModelSettings;
  master_enabled: boolean;
  enabled: boolean;
  desktop_enabled: boolean;
  shortcut: string;
  device: "cpu" | "directml";
  gpu_device?: string | null;
  keep_loaded?: boolean;
  display_mode: "wrist" | "stereo";
  timeout_seconds: number;
  minimum_confidence: number;
  region_fraction: number;
  targets: TranslationTargetSettings[];
  hand_gesture_enabled: boolean;
  display_seconds: number;
  background_opacity: number;
  wrist: VrOcrWristSettings | null;
}

export type VrOcrWristSettings = Pick<VrOverlayWristSettings,
  "hand" | "dominant_hand" | "offset_x_m" | "offset_y_m" | "offset_z_m" |
  "pitch_deg" | "yaw_deg" | "roll_deg" | "width_m" | "opacity" | "font_size_px">;

export interface VrOcrModelStatus {
  state: "missing" | "downloading" | "ready" | "error";
  downloaded_bytes: number;
  total_bytes: number;
  error: string | null;
}

export interface OcrExecutionStatus {
  requested_device: VrOcrSettings["device"];
  active_device: VrOcrSettings["device"] | null;
  active_gpu_name?: string | null;
  fallback_reason: string | null;
}

export type VrOverlayRuntimeState =
  | "unsupported"
  | "disabled"
  | "waiting_runtime"
  | "initializing"
  | "ready"
  | "reconnecting"
  | "error"
  | "shutting_down";

export type VrOverlayResourceState =
  | "disabled"
  | "creating"
  | "ready_hidden"
  | "visible"
  | "fading"
  | "device_unavailable"
  | "recreating"
  | "error";

export interface VrOverlayResourceStatus {
  state: VrOverlayResourceState;
  sample_visible: boolean;
  last_error_code: string | null;
}

export interface VrOverlayWristStatus extends VrOverlayResourceStatus {
  bound_role: VrOverlayControllerHand | null;
  tracked_device_available: boolean;
}

export interface VrDashboardStatus {
  state: VrOverlayResourceState;
  visible: boolean;
  last_error_code: string | null;
}

export interface VrOverlayStatus {
  state: VrOverlayRuntimeState;
  requested_backend: VrOverlayBackend;
  backend: VrOverlayActiveBackend | null;
  runtime_installed: boolean;
  hmd_present: boolean;
  last_connected_at: string | null;
  reconnect_attempt: number;
  headset: VrOverlayResourceStatus;
  wrist: VrOverlayWristStatus;
  ocr: VrOcrStatus;
  dashboard: VrDashboardStatus;
  last_error_detail: string | null;
}

export interface VrOcrStatus {
  state: "disabled" | "waiting_vr" | "ready" | "unbound" | "capturing"
    | "selecting" | "waiting_hands" | "loading_model" | "recognizing" | "translating" | "recognized" | "visible" | "invalid" | "error"
    | "no_text" | "low_confidence" | "source_visible" | "partial_visible" | "translation_failed" | "timed_out";
  scan_id: number;
  block_count: number;
  controller_bound: boolean;
  gesture_available: boolean;
  layout_limited: boolean;
  completed_translations: number;
  failed_translations: number;
  timed_out: boolean;
  wrist_state?: "hidden" | "visible" | "device_unavailable" | "error";
  wrist_error?: string | null;
  progress?: {
    scan_id: number;
    status: string;
    detail: string;
    elapsed_seconds: number;
    stages: ("pending" | "active" | "complete" | "skipped" | "failed")[];
      stage_labels: string[];
    translation_fraction: [number, number] | null;
  } | null;
  progress_error?: string | null;
  last_error_code: string | null;
  last_error: string | null;
}

export interface OscInboundSettings {
  enabled: boolean;
  port: number;
  intercept_chatbox_input: boolean;
  forward_unmatched: boolean;
}

export interface UniTextSettings {
  enabled: boolean;
  port: number;
  tier: UniTextTier;
  interval_ms: number;
  include_microphone: boolean;
  include_speaker: boolean;
  preserve_original_text: boolean;
  show_player_id: boolean;
  mute_sync_enabled: boolean;
  clear_after_seconds: number;
}
