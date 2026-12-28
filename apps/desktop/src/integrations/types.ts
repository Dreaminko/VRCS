import type {
  VrOverlayActiveBackend,
  VrOverlayBackend,
  VrOverlayControllerHand,
  VrOcrSettings,
} from "../shared/protocol/settings";

export type {
  ExternalApiSettings,
  LanDisplayPermissionsSettings,
  LanDisplaySettings,
  LanServerExportsSettings,
  LanServerSettings,
  McpPermissionsSettings,
  McpSettings,
  OcrVisionModelSettings,
  OscInboundSettings,
  UniTextSettings,
  VrOcrSettings,
  VrOcrWristSettings,
  VrOverlayActiveBackend,
  VrOverlayBackend,
  VrOverlayControllerHand,
  VrOverlayHand,
  VrOverlayHeadsetSettings,
  VrOverlaySettings,
  VrOverlayTranslationDisplay,
  VrOverlayWristMenuItemId,
  VrOverlayWristMenuSettings,
  VrOverlayWristSettings,
  VrcxSettings,
} from "../shared/protocol/settings";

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

export interface ExternalApiRuntimeStatus {
  state: "disabled" | "running" | "failed";
  address: string | null;
  error: string | null;
}

export interface McpRuntimeStatus {
  state: "disabled" | "running" | "failed";
  address: string | null;
  active_sessions: number;
  active_tools: number;
  error: string | null;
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

export interface LanDisplayRuntimeStatus {
  state: "disabled" | "running" | "failed";
  address: string | null;
  lan_addresses: string[];
  connected_clients: number;
  access_pin: string | null;
  qr_token: string | null;
  environment_override: boolean;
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

export interface VrcxRuntimeStatus {
  state: "disabled" | "missing_token" | "connecting" | "connected" | "error";
  app_version: string | null;
  protocol: number | null;
  world_name: string | null;
  member_count: number;
  last_updated_at: string | null;
  error: string | null;
}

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
