import type { Settings } from "../shared/protocol/settings";
import { hasUniTextPortConflict } from "../shared/protocol/vr-dashboard.ts";
import type { ControlAction } from "./protocol";

type SettingsAction = ControlAction | { set_anchor_mode: "wrist" | "world" }
  | { set_dialogue_placement: { mode: "wrist" | "world"; follow_view: boolean } };

export function photoGestureControlState(settings: Settings | null): { hidden: boolean; available: boolean } {
  const visionFeature = Boolean(settings?.features.ocr || settings?.features.visual_question_answering);
  const available = Boolean(
    (settings?.features.ocr && settings.ocr?.master_enabled)
    || (settings?.features.visual_question_answering && settings.vision?.enabled),
  );
  return { hidden: !visionFeature, available };
}

export function applyControlAction(settings: Settings, action: SettingsAction): Settings {
  if ("set_capture_running" in action || "set_network_capture_running" in action || "run_automation" in action) {
    return settings;
  }
  if ("set_ocr_gesture_enabled" in action) {
    return settings.ocr.hand_gesture_enabled === action.set_ocr_gesture_enabled ? settings : {
      ...settings, ocr: { ...settings.ocr, hand_gesture_enabled: action.set_ocr_gesture_enabled },
    };
  }
  if ("set_dialogue_placement" in action) {
    const { mode, follow_view } = action.set_dialogue_placement;
    const wrist = settings.vr_overlay.wrist;
    return wrist.anchor_mode === mode && wrist.follow_view === follow_view ? settings : {
      ...settings, vr_overlay: { ...settings.vr_overlay, wrist: { ...wrist, anchor_mode: mode, follow_view } },
    };
  }
  if ("set_anchor_mode" in action) return settings.vr_overlay.wrist.anchor_mode === action.set_anchor_mode ? settings : {
    ...settings, vr_overlay: { ...settings.vr_overlay, wrist: { ...settings.vr_overlay.wrist, anchor_mode: action.set_anchor_mode } },
  };
  if ("set_osc_enabled" in action) {
    return settings.osc.enabled === action.set_osc_enabled ? settings : {
      ...settings, osc: { ...settings.osc, enabled: action.set_osc_enabled },
    };
  }
  if ("set_osc_mute_sync_enabled" in action) {
    return settings.osc.mute_sync_enabled === action.set_osc_mute_sync_enabled ? settings : {
      ...settings, osc: { ...settings.osc, mute_sync_enabled: action.set_osc_mute_sync_enabled },
    };
  }
  if ("set_unitext_enabled" in action) {
    if (!settings.features.unitext) return settings;
    if (action.set_unitext_enabled && hasUniTextPortConflict(settings)) return settings;
    return settings.unitext.enabled === action.set_unitext_enabled ? settings : {
      ...settings, unitext: { ...settings.unitext, enabled: action.set_unitext_enabled },
    };
  }
  if ("set_auto_translation_enabled" in action) {
    const nextMode = action.set_auto_translation_enabled ? "automatic" : "disabled";
    return settings.translation.mode === nextMode ? settings : {
      ...settings, translation: { ...settings.translation, mode: nextMode },
    };
  }
  if ("set_ocr_enabled" in action) {
    if (!settings.features.ocr || !settings.ocr.master_enabled) return settings;
    return settings.ocr.enabled === action.set_ocr_enabled ? settings : {
      ...settings, ocr: { ...settings.ocr, enabled: action.set_ocr_enabled },
    };
  }
  if ("set_vision_enabled" in action) {
    if (!settings.features.visual_question_answering || !settings.vision.enabled) return settings;
    return settings.vision.vr_enabled === action.set_vision_enabled ? settings : {
      ...settings, vision: { ...settings.vision, vr_enabled: action.set_vision_enabled },
    };
  }
  const kind = "set_wrist_enabled" in action ? "wrist" : "headset";
  const enabled = "set_wrist_enabled" in action ? action.set_wrist_enabled : action.set_headset_enabled;
  return settings.vr_overlay[kind].enabled === enabled ? settings : {
    ...settings, vr_overlay: {
      ...settings.vr_overlay, [kind]: { ...settings.vr_overlay[kind], enabled },
    },
  };
}

export function createControlExecutor(options: {
  update: (apply: (settings: Settings) => Settings) => Promise<Settings>;
  setCaptureRunning: (target: boolean) => Promise<boolean>;
  setNetworkCaptureRunning?: (target: boolean) => Promise<boolean>;
  runAutomation?: (id: string) => Promise<void>;
}) {
  return (action: SettingsAction): Promise<void> => {
    if ("run_automation" in action) {
      if (!options.runAutomation) return Promise.reject(new Error("Automation action unavailable"));
      return options.runAutomation(action.run_automation);
    }
    if ("set_capture_running" in action) return options.setCaptureRunning(action.set_capture_running).then((ok) => {
      if (!ok) throw new Error("Capture action failed");
    });
    if ("set_network_capture_running" in action) {
      if (!options.setNetworkCaptureRunning) return Promise.reject(new Error("Network capture action unavailable"));
      return options.setNetworkCaptureRunning(action.set_network_capture_running).then((ok) => {
        if (!ok) throw new Error("Network capture action failed");
      });
    }
    return options.update((current) => applyControlAction(current, action)).then((saved) => {
      if (applyControlAction(saved, action) !== saved) throw new Error("Settings action was not applied");
    });
  };
}
