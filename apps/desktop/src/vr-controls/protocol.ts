export type ControlAction =
  | { set_wrist_enabled: boolean }
  | { set_headset_enabled: boolean }
  | { set_osc_enabled: boolean }
  | { set_capture_running: boolean }
  | { set_ocr_gesture_enabled: boolean }
  | { set_network_capture_running: boolean }
  | { set_unitext_enabled: boolean }
  | { set_osc_mute_sync_enabled: boolean }
  | { set_auto_translation_enabled: boolean }
  | { set_ocr_enabled: boolean }
  | { set_vision_enabled: boolean }
  | { run_automation: string };

export type ControlSource = "dashboard" | "wrist_menu" | "dev_preview";

export interface ControlRequest {
  owner_epoch: number;
  request_id: number;
  base_revision: number;
  source: ControlSource;
  action: ControlAction;
}

export interface ControlItem {
  requested: boolean;
  effective: boolean;
  available: boolean;
  busy: boolean;
  label: string;
  reason: string | null;
  hidden?: boolean;
}

export interface AutomationControlItem {
  id: string;
  label: string;
  icon: string;
  available: boolean;
  busy: boolean;
  reason: string | null;
  hidden?: boolean;
}

export interface ControlSnapshot {
  owner_epoch: number;
  revision: number;
  items: ControlItem[];
  automations?: AutomationControlItem[];
  dark: boolean;
  labels: Record<string, string>;
}

export interface PlacementRequest { owner_epoch: number; id: number; mode: "wrist" | "world"; follow_view: boolean }

export interface LayoutEditCommitRequest {
  owner_epoch: number;
  id: number;
  headset?: {
    offset_x_m: number;
    offset_y_m: number;
    distance_m: number;
    pitch_deg: number;
    yaw_deg: number;
    roll_deg: number;
    width_m: number;
  };
  wrist?: {
    offset_x_m: number;
    offset_y_m: number;
    offset_z_m: number;
    pitch_deg: number;
    yaw_deg: number;
    roll_deg: number;
    width_m: number;
  };
  wrist_menu?: {
    offset_x_m: number;
    offset_y_m: number;
    offset_z_m: number;
    pitch_deg: number;
    yaw_deg: number;
    roll_deg: number;
    width_m: number;
  };
}
