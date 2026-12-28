import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

import type { VrOverlayStatus } from "./types";
import type {
  VrDashboardAction,
  VrOverlayAppearanceField,
  VrOverlayPositionField,
} from "../shared/protocol/vr-dashboard";

export type VrOverlayKind = "headset" | "wrist";

export const VR_OVERLAY_STATUS_EVENT = "vr-overlay-status-changed";
export const VR_DASHBOARD_ACTION_EVENT = "vr-dashboard-action";

export interface VrDashboardChoice {
  value: string;
  options: Array<{ value: string; label: string }>;
}

export interface VrDashboardRecognitionChoice {
  summary: string;
  selected: Array<{ value: string; label: string; can_prioritize?: boolean }>;
  options: Array<{ value: string; label: string }>;
  max_selected: number;
  note?: string | null;
  note_is_warning?: boolean;
}

export interface VrDashboardUniText {
  enabled: boolean;
  include_microphone: boolean;
  mute_sync: boolean;
  include_speaker: boolean;
  preserve_original: boolean;
  port_conflict: boolean;
  endpoint: string;
}

export interface VrDashboardNumberField {
  field: VrOverlayPositionField;
  label: string;
  value: string;
  can_decrease: boolean;
  can_increase: boolean;
}

export interface VrDashboardAppearanceField {
  field: VrOverlayAppearanceField;
  label: string;
  value: string;
  can_decrease: boolean;
  can_increase: boolean;
}

export interface VrDashboardViewModel {
  locale?: string;
  player_audio_notice?: import("../capture/player-audio-vr").PlayerAudioPrompt | null;
  caption_visibility?: { hidden_tracks: readonly string[]; hidden_source_languages: readonly string[] };
  max_visible_players?: number | null;
  caption_notice?: import("../capture/player-audio-notice").PlayerAudioNotice | null;
  labels: {
    captions?: { me: string; other: string };
    ocr_progress: Record<string, string>;
    wrist_reader: Record<string, string>;
    title: string;
    subtitle: string;
    master: string;
    capture_start: string;
    capture_stop: string;
    network_capture_start?: string;
    network_capture_stop?: string;
    headset: string;
    wrist: string;
    ocr: string;
    vision: string;
    content: string;
    hand: string;
    width: string;
    opacity: string;
    position: string;
    rotation: string;
    reset_position: string;
    recenter_dialogue: string;
    attach_dialogue: string;
    gesture: string;
    preview: string;
    ruby?: string;
    bindings: string;
    saving: string;
    saved: string;
    display_tab: string;
    language_tab: string;
    osc_tab: string;
    osc_title?: string;
    recognition_language: string;
    speaker_recognition_language?: string;
    microphone_recognition_language?: string;
    recognition_auto?: string;
    translation_mode: string;
    translation_languages: string;
    speaker_language: string;
    microphone_language: string;
    add_target: string;
    presets: string;
    save_preset: string;
    apply_preset: string;
    delete: string;
    osc_original: string;
    osc_enabled: string;
    osc_mute_sync: string;
    osc_strategy: string;
    osc_hint: string;
    unitext_title?: string;
    unitext_include_microphone?: string;
    unitext_mute_sync?: string;
    unitext_include_speaker?: string;
    unitext_preserve_original?: string;
    unitext_port_conflict?: string;
    close: string;
    headset_hint: string;
    tools: string;
    vision_unconfigured: string;
    ocr_unavailable: string;
    hide_preview: string;
    confirm_delete: string;
    delete_hint: string;
    cancel: string;
    position_hint: string;
    rotation_hint: string;
    back?: string;
    preferred?: string;
    master_off_banner?: string;
    recognition_locked?: string;
    translation_off_hint?: string;
    delete_preset_title?: string;
    no_presets?: string;
    anchor_mode?: string;
    anchor_world?: string;
    follow_view?: string;
    wrist_menu?: string;
    layout_edit?: string;
    layout_edit_enter?: string;
    layout_edit_waiting?: string;
    layout_edit_save?: string;
    layout_edit_cancel?: string;
    layout_edit_reset?: string;
    layout_edit_reset_selected?: string;
    layout_edit_auto_level?: string;
    layout_edit_face_head?: string;
    layout_edit_shared_wrist?: string;
  };
  enabled: boolean;
  capture: { running: boolean; available: boolean };
  network_capture?: { visible: boolean; running: boolean; available: boolean };
  content: VrDashboardChoice;
  ocr_available: boolean;
  vision_available: boolean;
  osc_available: boolean;
  unitext_available?: boolean;
  headset: { enabled: boolean; preview_visible: boolean; ruby_enabled?: boolean; width: string; opacity: string; position: VrDashboardNumberField[]; appearance?: VrDashboardAppearanceField[] };
  wrist: { enabled: boolean; anchor_mode: string; follow_view: boolean; hand: VrDashboardChoice; preview_visible: boolean; ruby_enabled?: boolean; width: string; opacity: string; position: VrDashboardNumberField[]; appearance?: VrDashboardAppearanceField[] };
  wrist_menu?: {
    enabled: boolean;
    opacity: string;
    can_decrease_opacity: boolean;
    can_increase_opacity: boolean;
  };
  ocr: { available: boolean; enabled: boolean; backend: string; gesture: boolean };
  vision: { enabled: boolean; configured: boolean; model: string };
  language: {
    speaker_recognition: VrDashboardRecognitionChoice;
    microphone_recognition: VrDashboardRecognitionChoice;
    mode: VrDashboardChoice;
    speaker_targets: VrDashboardChoice[]; microphone_targets: VrDashboardChoice[];
    can_add: boolean; presets: VrDashboardChoice; can_save_preset: boolean;
  };
  osc: { enabled: boolean; original: boolean; mute_sync: boolean; strategy: VrDashboardChoice; endpoint: string };
  unitext: VrDashboardUniText;
  status: string;
  save_state: "idle" | "saving" | "saved" | "error";
  error: string | null;
}

export const UNSUPPORTED_VR_OVERLAY_STATUS: VrOverlayStatus = {
  state: "unsupported",
  requested_backend: "auto",
  backend: null,
  runtime_installed: false,
  hmd_present: false,
  last_connected_at: null,
  reconnect_attempt: 0,
  headset: {
    state: "disabled",
    sample_visible: false,
    last_error_code: null,
  },
  wrist: {
    state: "disabled",
    sample_visible: false,
    bound_role: null,
    tracked_device_available: false,
    last_error_code: null,
  },
  dashboard: { state: "disabled", visible: false, last_error_code: null },
  last_error_detail: null,
  ocr: { state:"disabled",scan_id:0,block_count:0,controller_bound:false,gesture_available:false,layout_limited:false,completed_translations:0,failed_translations:0,timed_out:false,last_error_code:null,last_error:null },
};

export async function getVrOverlayStatus(): Promise<VrOverlayStatus> {
  if (!isTauri()) return UNSUPPORTED_VR_OVERLAY_STATUS;
  return invoke<VrOverlayStatus>("vr_overlay_status");
}

export async function retryVrOverlay(): Promise<void> {
  if (!isTauri()) return;
  await invoke("vr_overlay_retry");
}

export async function placeVrDialogue(mode: "wrist" | "world"): Promise<void> {
  if (!isTauri()) return;
  await invoke("vr_overlay_place_dialogue", { mode });
}

export async function openVrOcrBindings(): Promise<void> {
  if (!isTauri()) return;
  await invoke("vr_ocr_open_bindings");
}

export async function showVrOverlaySample(kind: VrOverlayKind): Promise<void> {
  if (!isTauri()) return;
  await invoke("vr_overlay_show_sample", { kind });
}

export async function hideVrOverlaySample(kind: VrOverlayKind): Promise<void> {
  if (!isTauri()) return;
  await invoke("vr_overlay_hide_sample", { kind });
}

export async function listenVrOverlayStatus(
  onStatus: (status: VrOverlayStatus) => void,
): Promise<UnlistenFn> {
  if (!isTauri()) return () => undefined;
  return listen<VrOverlayStatus>(VR_OVERLAY_STATUS_EVENT, (event) => {
    onStatus(event.payload);
  });
}

export async function updateVrDashboardView(view: VrDashboardViewModel): Promise<void> {
  if (!isTauri()) return;
  await invoke("vr_dashboard_update_view", { view });
}

export async function listenVrDashboardActions(
  onAction: (action: VrDashboardAction) => void,
): Promise<UnlistenFn> {
  if (!isTauri()) return () => undefined;
  return listen<VrDashboardAction>(VR_DASHBOARD_ACTION_EVENT, (event) => {
    onAction(event.payload);
  });
}
