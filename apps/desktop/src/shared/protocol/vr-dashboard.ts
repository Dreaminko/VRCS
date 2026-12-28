import type { Settings } from "./settings";

export type VrOverlayDisplayKind = "headset" | "wrist";
export type VrOverlayPositionField = "offset_x_m" | "offset_y_m" | "offset_z_m" | "distance_m" | "pitch_deg" | "yaw_deg" | "roll_deg";
export type VrOverlayAppearanceField = "width_m" | "opacity" | "font_size_px";

export type VrDashboardAction =
  | "toggle_master"
  | "toggle_capture"
  | "toggle_network_capture"
  | "toggle_headset"
  | "headset_width_down"
  | "headset_width_up"
  | "headset_opacity_down"
  | "headset_opacity_up"
  | "preview_headset"
  | "toggle_headset_ruby"
  | "toggle_wrist"
  | "toggle_wrist_follow_view"
  | "toggle_wrist_menu"
  | "wrist_width_down"
  | "wrist_width_up"
  | "wrist_opacity_down"
  | "wrist_opacity_up"
  | "preview_wrist"
  | "toggle_wrist_ruby"
  | "toggle_vision"
  | "toggle_ocr"
  | "toggle_ocr_gesture"
  | "open_ocr_bindings"
  | "toggle_osc"
  | "toggle_osc_original"
  | "toggle_osc_mute_sync"
  | "toggle_unitext"
  | "toggle_unitext_include_microphone"
  | "toggle_unitext_mute_sync"
  | "toggle_unitext_include_speaker"
  | "toggle_unitext_preserve_original"
  | { set_display_content: string }
  | { set_wrist_hand: string }
  | { set_osc_strategy: string }
  | { toggle_recognition_language: { group: "speaker" | "microphone"; value: string } }
  | { prioritize_recognition_language: { group: "speaker" | "microphone"; index: number } }
  | { clear_recognition_languages: "speaker" | "microphone" }
  | { set_translation_mode: string }
  | { set_target_language: { group: "speaker" | "microphone"; index: number; value: string } }
  | { add_target: "speaker" | "microphone" }
  | { delete_target: { group: "speaker" | "microphone"; index: number } }
  | { move_target: { group: "speaker" | "microphone"; index: number; offset: number } }
  | { save_language_preset: string }
  | { apply_language_preset: string }
  | { delete_language_preset: string }
  | { adjust_display_position: { kind: VrOverlayDisplayKind; field: VrOverlayPositionField; direction: number; coarse?: boolean } }
  | { adjust_display_appearance: { kind: VrOverlayDisplayKind; field: VrOverlayAppearanceField; direction: number; coarse?: boolean } }
  | { adjust_wrist_menu_opacity: { direction: number; coarse?: boolean } }
  | { reset_display_position: VrOverlayDisplayKind };

export function hasUniTextPortConflict(settings: Settings): boolean {
  const inbound = settings.osc.inbound;
  return Boolean(
    settings.features.osc_inbound
    && inbound?.enabled
    && (settings.unitext.port === inbound.port || inbound.port === 9001),
  );
}
