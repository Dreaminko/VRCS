import {
  parseAutomationWristMenuItemId,
  type VrOverlayWristMenuItemId,
} from "../shared/protocol/settings.ts";
import type {
  OcrVisionModelSettings,
  VrOcrModelStatus,
  VrOcrSettings,
  VrOcrWristSettings,
  VrOverlayHeadsetSettings,
  VrOverlaySettings,
  VrOverlayWristMenuSettings,
  VrOverlayWristSettings,
} from "../integrations/types";
import { profileSupportsCapability } from "../providers/provider-catalog.ts";
import type { ApiProfileView } from "../providers/types";
import { EMPTY_MODEL_BINDING, resolveModelSelection } from "./model-selection.ts";
import type {
  VrOverlayAppearanceField,
  VrOverlayDisplayKind,
  VrOverlayPositionField,
} from "../shared/protocol/vr-dashboard";
import type { ModelBinding, Settings } from "./types";

export type {
  VrOverlayAppearanceField,
  VrOverlayDisplayKind,
  VrOverlayPositionField,
} from "../shared/protocol/vr-dashboard";

export const VR_OVERLAY_POSITION_RANGES = {
  headset: {
    offset_x_m: { min: -2, max: 2, step: 0.01 },
    offset_y_m: { min: -2, max: 2, step: 0.01 },
    distance_m: { min: 0.25, max: 5, step: 0.05 },
    pitch_deg: { min: -90, max: 90, step: 1 },
    yaw_deg: { min: -180, max: 180, step: 1 },
    roll_deg: { min: -180, max: 180, step: 1 },
  },
  wrist: {
    offset_x_m: { min: -0.5, max: 0.5, step: 0.01 },
    offset_y_m: { min: -0.5, max: 0.5, step: 0.01 },
    offset_z_m: { min: -0.5, max: 0.5, step: 0.01 },
    pitch_deg: { min: -180, max: 180, step: 1 },
    yaw_deg: { min: -180, max: 180, step: 1 },
    roll_deg: { min: -180, max: 180, step: 1 },
  },
} as const;

export const VR_OVERLAY_POSITION_SLIDER_RANGES = {
  headset: {
    offset_x_m: { min: -2, max: 2, step: 0.02 },
    offset_y_m: { min: -2, max: 2, step: 0.02 },
    distance_m: { min: 0.25, max: 5, step: 0.05 },
    pitch_deg: { min: -90, max: 90, step: 2 },
    yaw_deg: { min: -180, max: 180, step: 5 },
    roll_deg: { min: -180, max: 180, step: 5 },
  },
  wrist: {
    offset_x_m: { min: -0.5, max: 0.5, step: 0.01 },
    offset_y_m: { min: -0.5, max: 0.5, step: 0.01 },
    offset_z_m: { min: -0.5, max: 0.5, step: 0.01 },
    pitch_deg: { min: -180, max: 180, step: 5 },
    yaw_deg: { min: -180, max: 180, step: 5 },
    roll_deg: { min: -180, max: 180, step: 5 },
  },
} as const;

export const VR_OVERLAY_APPEARANCE_RANGES = {
  headset: {
    width_m: { min: 0.25, max: 3, step: 0.05, coarseStep: 0.15 },
    opacity: { min: 0.1, max: 1, step: 0.05, coarseStep: 0.1 },
    font_size_px: { min: 24, max: 96, step: 1 },
  },
  wrist: {
    width_m: { min: 0.1, max: 1, step: 0.01 },
    opacity: { min: 0.1, max: 1, step: 0.05, coarseStep: 0.1 },
    font_size_px: { min: 18, max: 72, step: 1 },
  },
} as const;

export const VR_OVERLAY_WRIST_MENU_OPACITY_RANGE = {
  min: 0.1,
  max: 1,
  step: 0.05,
  coarseStep: 0.1,
} as const;

export function adjustVrOverlayWristMenuOpacity(
  settings: Settings,
  direction: number,
  coarse = false,
): Settings {
  if (![-1, 1].includes(direction)) return settings;
  const current = settings.vr_overlay.wrist_menu.opacity ?? DEFAULT_VR_OVERLAY_WRIST_MENU_SETTINGS.opacity;
  if (typeof current !== "number" || !Number.isFinite(current)) return settings;
  const step = coarse
    ? VR_OVERLAY_WRIST_MENU_OPACITY_RANGE.coarseStep
    : VR_OVERLAY_WRIST_MENU_OPACITY_RANGE.step;
  const clamped = Math.min(
    VR_OVERLAY_WRIST_MENU_OPACITY_RANGE.max,
    Math.max(VR_OVERLAY_WRIST_MENU_OPACITY_RANGE.min, current + direction * step),
  );
  const value = Math.round(clamped * 100) / 100;
  if (value === current) return settings;
  return patchVrOverlayWristMenu(settings, { opacity: value });
}

function adjustVrOverlayField(
  settings: Settings,
  kind: VrOverlayDisplayKind,
  ranges: Partial<Record<string, { min: number; max: number; step: number; coarseStep?: number }>>,
  field: string,
  direction: number,
  coarse: boolean,
): Settings {
  if ((kind !== "headset" && kind !== "wrist") || ![-1, 1].includes(direction)) return settings;
  const range = ranges[field];
  if (!range) return settings;
  const current = (settings.vr_overlay[kind] as unknown as Record<string, unknown>)[field];
  if (typeof current !== "number" || !Number.isFinite(current)) return settings;
  const step = coarse ? (range.coarseStep ?? range.step * 5) : range.step;
  const clamped = Math.min(range.max, Math.max(range.min, current + direction * step));
  const value = range.step >= 1 ? Math.round(clamped) : Math.round(clamped * 100) / 100;
  if (current === value) return settings;
  return kind === "headset" ? patchVrOverlayHeadset(settings, { [field]: value }) : patchVrOverlayWrist(settings, { [field]: value });
}

export function adjustVrOverlayPosition(settings: Settings, kind: VrOverlayDisplayKind, field: VrOverlayPositionField, direction: number, coarse = false): Settings {
  return adjustVrOverlayField(settings, kind, VR_OVERLAY_POSITION_RANGES[kind], field, direction, coarse);
}

export function adjustVrOverlayAppearance(settings: Settings, kind: VrOverlayDisplayKind, field: VrOverlayAppearanceField, direction: number, coarse = false): Settings {
  return adjustVrOverlayField(settings, kind, VR_OVERLAY_APPEARANCE_RANGES[kind], field, direction, coarse);
}

export function resetVrOverlayPosition(settings: Settings, kind: VrOverlayDisplayKind): Settings {
  if (kind !== "headset" && kind !== "wrist") return settings;
  const defaults = kind === "headset" ? DEFAULT_VR_OVERLAY_HEADSET_SETTINGS : DEFAULT_VR_OVERLAY_WRIST_SETTINGS;
  const patch = Object.fromEntries(Object.keys(VR_OVERLAY_POSITION_RANGES[kind]).map((field) => [field, (defaults as unknown as Record<string, unknown>)[field]]));
  const current = settings.vr_overlay[kind] as unknown as Record<string, unknown>;
  if (Object.entries(patch).every(([field, value]) => current[field] === value)) return settings;
  return kind === "headset" ? patchVrOverlayHeadset(settings, patch) : patchVrOverlayWrist(settings, patch);
}

export const DEFAULT_VR_OVERLAY_HEADSET_SETTINGS: VrOverlayHeadsetSettings = {
  enabled: true,
  show_partials: true,
  show_translation_partials: true,
  include_speaker: true,
  include_microphone: true,
  include_chatbox: false,
  offset_x_m: 0,
  offset_y_m: -0.28,
  distance_m: 1.2,
  pitch_deg: -8,
  yaw_deg: 0,
  roll_deg: 0,
  width_m: 1.2,
  opacity: 0.9,
  display_seconds: 6,
  fade_seconds: 1,
  font_size_px: 54,
  lines_per_language: 2,
  background_opacity: 0.55,
  vr_drag_edit_enabled: false,
};

export const DEFAULT_VR_OVERLAY_WRIST_SETTINGS: VrOverlayWristSettings = {
  anchor_mode: "wrist",
  follow_view: false,
  enabled: true,
  hand: "left",
  dominant_hand: "right",
  show_partials: true,
  show_translation_partials: true,
  include_speaker: true,
  include_microphone: true,
  include_chatbox: false,
  max_entries: 5,
  idle_hide_seconds: 15,
  offset_x_m: 0.03,
  offset_y_m: 0.08,
  offset_z_m: -0.06,
  pitch_deg: -55,
  yaw_deg: 0,
  roll_deg: 0,
  width_m: 0.32,
  opacity: 0.9,
  font_size_px: 32,
  background_opacity: 0.65,
};

export const DEFAULT_OCR_WRIST_SETTINGS: VrOcrWristSettings = {
  hand: "left",
  dominant_hand: "right",
  offset_x_m: 0.03,
  offset_y_m: 0.08,
  offset_z_m: -0.06,
  pitch_deg: -55,
  yaw_deg: 0,
  roll_deg: 0,
  width_m: 0.32,
  opacity: 0.9,
  font_size_px: 32,
};

export const DEFAULT_OCR_VISION_MODEL: OcrVisionModelSettings = {
  use_default_model: true,
  profile_id: null,
  model: "",
  thinking_enabled: false,
  reasoning_control: null,
};

export const DEFAULT_OCR_SETTINGS: VrOcrSettings = {
  master_enabled: true,
  enabled: false,
  desktop_enabled: false,
  shortcut: "Ctrl+Alt+O",
  device: "cpu",
  keep_loaded: false,
  display_mode: "stereo",
  timeout_seconds: 30,
  minimum_confidence: 0.6,
  region_fraction: 0.6,
  use_vision_model: false,
  vision_model: { ...DEFAULT_OCR_VISION_MODEL },
  targets: [{ target_language: "zh-Hans", profile_id: null, model: "gpt-5-mini", thinking_enabled: false }],
  hand_gesture_enabled: true,
  display_seconds: 15,
  background_opacity: 1,
  wrist: { ...DEFAULT_OCR_WRIST_SETTINGS },
};

export const DEFAULT_WRIST_MENU_ITEMS: readonly VrOverlayWristMenuItemId[] = [
  "wrist",
  "headset",
  "osc",
  "ocr_gesture",
  "players",
  "network_capture",
  "capture",
  "settings",
];

export const ALL_WRIST_MENU_ITEMS: readonly VrOverlayWristMenuItemId[] = [
  ...DEFAULT_WRIST_MENU_ITEMS,
  "unitext",
  "osc_mute_sync",
  "translation",
  "ocr",
  "vision",
  "layout_edit",
];

export const MAX_WRIST_MENU_ITEMS = 10;

const WRIST_MENU_ITEM_SET = new Set<string>(ALL_WRIST_MENU_ITEMS);

export function isValidWristMenuItemId(id: string): id is VrOverlayWristMenuItemId {
  return WRIST_MENU_ITEM_SET.has(id) || parseAutomationWristMenuItemId(id) !== null;
}

export const DEFAULT_VR_OVERLAY_WRIST_MENU_SETTINGS: VrOverlayWristMenuSettings = {
  enabled: false,
  hand: "left",
  offset_x_m: 0,
  offset_y_m: 0.06,
  offset_z_m: 0.18,
  pitch_deg: -90,
  yaw_deg: 0,
  roll_deg: 0,
  width_m: 0.225,
  opacity: 1,
  items: [...DEFAULT_WRIST_MENU_ITEMS],
};

export const DEFAULT_VR_OVERLAY_SETTINGS: VrOverlaySettings = {
  wrist_menu: { ...DEFAULT_VR_OVERLAY_WRIST_MENU_SETTINGS },
  enabled: false,
  backend: "auto",
  translation_display: "all_languages",
  headset: { ...DEFAULT_VR_OVERLAY_HEADSET_SETTINGS },
  wrist: { ...DEFAULT_VR_OVERLAY_WRIST_SETTINGS },
};

export type OcrReadinessIssue =
  | "loading"
  | "model_status_error"
  | "local_model_missing"
  | "local_model_downloading"
  | "local_model_error"
  | "vision_model_missing"
  | null;

export function isOcrReady(
  modelState?: VrOcrModelStatus["state"],
): boolean {
  return modelState === "ready";
}

export function isOcrModeReady(
  config: VrOcrSettings,
  modelState: VrOcrModelStatus["state"] | undefined,
  profiles: ApiProfileView[],
  visionDefault: ModelBinding = EMPTY_MODEL_BINDING,
): boolean {
  if (!config.use_vision_model) {
    return isOcrReady(modelState);
  }
  const resolved = resolveModelSelection(
    { ...(config.vision_model ?? DEFAULT_OCR_VISION_MODEL), use_default_model: config.vision_model?.use_default_model ?? true },
    visionDefault,
  );
  const profile = profiles.find((item) => item.id === resolved.profile_id);
  return Boolean(profile && profileSupportsCapability(profile, "image_understanding") && resolved.model.trim());
}

export function diagnoseOcrReadiness({
  config,
  models,
  loading,
  error,
  profiles,
  visionDefault = EMPTY_MODEL_BINDING,
}: {
  config: VrOcrSettings;
  models: VrOcrModelStatus | null;
  loading: boolean;
  error: string;
  profiles: ApiProfileView[];
  visionDefault?: ModelBinding;
}): OcrReadinessIssue {
  if (config.use_vision_model) {
    return isOcrModeReady(config, models?.state, profiles, visionDefault)
      ? null
      : "vision_model_missing";
  }
  if (models?.state === "ready") {
    return null;
  }
  if (!models) {
    if (loading) return "loading";
    if (error.trim()) return "model_status_error";
    return "local_model_missing";
  }
  if (models.state === "downloading") {
    return "local_model_downloading";
  }
  if (models.state === "error") {
    return "local_model_error";
  }
  return "local_model_missing";
}

export function ocrModelDownloadProgressPercent(models: VrOcrModelStatus | null): number {
  if (!models || !models.total_bytes || models.total_bytes <= 0) {
    return 0;
  }
  const ratio = Math.min(1, Math.max(0, models.downloaded_bytes / models.total_bytes));
  return Math.round(ratio * 100);
}

export function patchVrOverlay(
  settings: Settings,
  patch: Partial<VrOverlaySettings>,
): Settings {
  return {
    ...settings,
    vr_overlay: { ...settings.vr_overlay, ...patch },
  };
}

export function patchVrOverlayHeadset(
  settings: Settings,
  patch: Partial<VrOverlayHeadsetSettings>,
): Settings {
  return patchVrOverlay(settings, {
    headset: { ...settings.vr_overlay.headset, ...patch },
  });
}

export function patchVrOverlayWrist(
  settings: Settings,
  patch: Partial<VrOverlayWristSettings>,
): Settings {
  return patchVrOverlay(settings, {
    wrist: { ...settings.vr_overlay.wrist, ...patch },
  });
}

export function normalizeWristMenuItems(
  items?: readonly VrOverlayWristMenuItemId[] | null,
): VrOverlayWristMenuItemId[] {
  if (!Array.isArray(items)) return [...DEFAULT_WRIST_MENU_ITEMS];
  const seen = new Set<VrOverlayWristMenuItemId>();
  const result: VrOverlayWristMenuItemId[] = [];
  for (const id of items) {
    if (typeof id === "string" && isValidWristMenuItemId(id) && !seen.has(id)) {
      seen.add(id);
      result.push(id);
      if (result.length >= MAX_WRIST_MENU_ITEMS) break;
    }
  }
  return result.length > 0 ? result : [...DEFAULT_WRIST_MENU_ITEMS];
}

export function patchVrOverlayWristMenu(
  settings: Settings,
  patch: Partial<VrOverlayWristMenuSettings>,
): Settings {
  return patchVrOverlay(settings, {
    wrist_menu: { ...settings.vr_overlay.wrist_menu, ...patch },
  });
}

export function insertWristMenuItem(
  items: readonly VrOverlayWristMenuItemId[],
  id: VrOverlayWristMenuItemId,
  index = items.length,
): VrOverlayWristMenuItemId[] {
  if (!isValidWristMenuItemId(id) || items.includes(id) || items.length >= MAX_WRIST_MENU_ITEMS) {
    return [...items];
  }
  const next = [...items];
  const clamped = Math.max(0, Math.min(index, next.length));
  next.splice(clamped, 0, id);
  return next;
}

export function removeWristMenuItem(
  items: readonly VrOverlayWristMenuItemId[],
  id: VrOverlayWristMenuItemId,
): VrOverlayWristMenuItemId[] {
  if (items.length <= 1 || !items.includes(id)) return [...items];
  return items.filter((item) => item !== id);
}

export function moveWristMenuItem(
  items: readonly VrOverlayWristMenuItemId[],
  id: VrOverlayWristMenuItemId,
  toIndex: number,
): VrOverlayWristMenuItemId[] {
  const from = items.indexOf(id);
  if (from === -1) return [...items];
  const clamped = Math.max(0, Math.min(toIndex, items.length - 1));
  if (from === clamped) return [...items];
  const next = [...items];
  const [moved] = next.splice(from, 1);
  next.splice(clamped, 0, moved);
  return next;
}

export function setVrOverlayHeadsetDisplaySeconds(
  settings: Settings,
  displaySeconds: number,
): Settings {
  return patchVrOverlayHeadset(settings, {
    display_seconds: displaySeconds,
    fade_seconds: Math.min(settings.vr_overlay.headset.fade_seconds, displaySeconds),
  });
}

export function resetVrOverlayHeadset(settings: Settings): Settings {
  return patchVrOverlay(settings, {
    headset: { ...DEFAULT_VR_OVERLAY_HEADSET_SETTINGS },
  });
}

export function resetVrOverlayWrist(settings: Settings): Settings {
  return patchVrOverlay(settings, {
    wrist: { ...DEFAULT_VR_OVERLAY_WRIST_SETTINGS },
  });
}

export function patchOcr(settings: Settings, patch: Partial<VrOcrSettings>): Settings {
  return { ...settings, ocr: { ...settings.ocr, ...patch } };
}
