export type TriggerType =
  | "condition.matched"
  | "vrchat.world_entered"
  | "vrchat.world_left"
  | "vrchat.mute_changed"
  | "manual";

export interface TriggerConfig {
  type: TriggerType;
  cooldown_ms: number;
  stop_propagation_on_match: boolean;
  combinator?: ConditionCombinator;
  conditions?: Condition[];
}

export type ConditionCombinator = "all" | "any";

export type ConditionField =
  | "world_name"
  | "previous_world_name"
  | "world_region"
  | "instance_access"
  | "member_names"
  | "member_count"
  | "active_member_count"
  | "world_duration_seconds"
  | "muted"
  | "vrchat_running"
  | "capture_running"
  | "osc_enabled"
  | "unitext_enabled"
  | "vr_overlay_headset_visible"
  | "vr_overlay_wrist_visible"
  | "active_preset_id"
  | "language_session_kind"
  | "translation_mode"
  | "last_detected_language"
  | "current_hour"
  | "day_of_week";

export type ConditionOperator =
  | "contains"
  | "not_contains"
  | "contains_any"
  | "not_contains_any"
  | "equals"
  | "not_equals"
  | "starts_with"
  | "ends_with"
  | "matches_regex"
  | "is_empty"
  | "is_not_empty"
  | "in_list"
  | "not_in_list"
  | "gt"
  | "gte"
  | "lt"
  | "lte"
  | "between"
  | "is_true"
  | "is_false";

export type ConditionValue = string | string[] | number | [number, number] | boolean | null;

export interface Condition {
  field: ConditionField;
  operator: ConditionOperator;
  value: ConditionValue;
  case_sensitive: boolean;
}

export type NotifyTone = "info" | "success" | "warning";
export type NotifyChannel = "in_app" | "system" | "both";
export type UnitextAction = "enable" | "disable" | "clear";
export type OscValueType = "bool" | "int" | "float";
export type VrOverlayTarget = "headset" | "wrist" | "both";

export type AutomationBlock =
  | {
      id: string;
      type: "if_else";
      disabled?: boolean;
      combinator: ConditionCombinator;
      conditions: Condition[];
      then_blocks: AutomationBlock[];
      else_blocks: AutomationBlock[];
    }
  | {
      id: string;
      type: "wait";
      disabled?: boolean;
      seconds: number;
    }
  | {
      id: string;
      type: "stop";
      disabled?: boolean;
      stop_matching?: boolean;
    }
  | {
      id: string;
      type: "apply_language_preset";
      disabled?: boolean;
      preset_id: string;
    }
  | {
      id: string;
      type: "set_language_override";
      disabled?: boolean;
      speaker_recognition_languages?: string[] | null;
      microphone_recognition_languages?: string[] | null;
      translation_mode?: "disabled" | "manual" | "automatic" | null;
      speaker_target_language?: string | null;
      microphone_target_language?: string | null;
      osc_translation_strategy?: "preferred_only" | "all_languages" | "round_robin" | null;
    }
  | {
      id: string;
      type: "reset_language_global";
      disabled?: boolean;
    }
  | {
      id: string;
      type: "set_osc_enabled";
      disabled?: boolean;
      enabled: boolean;
    }
  | {
      id: string;
      type: "send_chatbox";
      disabled?: boolean;
      text: string;
    }
  | {
      id: string;
      type: "set_capture_running";
      disabled?: boolean;
      running: boolean;
    }
  | {
      id: string;
      type: "create_conversation";
      disabled?: boolean;
      title_template: string;
    }
  | {
      id: string;
      type: "set_unitext";
      disabled?: boolean;
      action: UnitextAction;
    }
  | {
      id: string;
      type: "set_glossary_source_enabled";
      disabled?: boolean;
      source_id: string;
      enabled: boolean;
    }
  | {
      id: string;
      type: "send_osc_parameter";
      disabled?: boolean;
      parameter: string;
      value_type: OscValueType;
      value: string;
    }
  | {
      id: string;
      type: "set_vr_overlay_visible";
      disabled?: boolean;
      target: VrOverlayTarget;
      visible: boolean;
    }
  | {
      id: string;
      type: "notify";
      disabled?: boolean;
      title?: string;
      message: string;
      tone: NotifyTone;
      channel?: NotifyChannel;
    };

export type AutomationBlockType = AutomationBlock["type"];

export type AutomationColor = "blue" | "teal" | "green" | "amber" | "purple" | "rose";
export type AutomationIcon =
  | "workflow"
  | "globe"
  | "languages"
  | "mic"
  | "zap"
  | "layers"
  | "bell";

export interface AutomationFlow {
  id: string;
  trigger: TriggerConfig;
  blocks: AutomationBlock[];
  x: number;
  y: number;
  disabled?: boolean;
}

export interface AutomationDefinition {
  format_version: number;
  trigger: TriggerConfig;
  blocks: AutomationBlock[];
  flows?: AutomationFlow[];
  notify_on_success?: boolean;
}

export interface AutomationRule {
  id: string;
  name: string;
  icon: AutomationIcon | string;
  color: AutomationColor | string;
  enabled: boolean;
  sort_order: number;
  definition: AutomationDefinition;
  created_at: string;
  updated_at: string;
}

export interface AutomationInput {
  name: string;
  icon: string;
  color: string;
  enabled: boolean;
  definition: AutomationDefinition;
}

export interface AutomationContext {
  trigger_type: TriggerType;
  world_name: string | null;
  previous_world_name: string | null;
  world_region: string | null;
  instance_access: string | null;
  member_names: string[];
  muted: boolean | null;
  member_count: number;
  active_member_count: number;
  world_duration_seconds: number;
  vrchat_running: boolean;
  capture_running: boolean;
  osc_enabled: boolean;
  unitext_enabled: boolean;
  vr_overlay_headset_visible: boolean;
  vr_overlay_wrist_visible: boolean;
  active_preset_id: string | null;
  language_session_kind: string;
  translation_mode: string;
  last_detected_language: string | null;
  current_hour: number;
  day_of_week: string;
}

export type TraceStatus =
  | "matched"
  | "executed"
  | "skipped"
  | "disabled"
  | "stopped"
  | "failed";

export interface BlockTrace {
  block_id: string;
  block_type: string;
  status: TraceStatus;
  detail?: string;
}

export interface AutomationRunRecord {
  id: string;
  automation_id: string;
  trigger_type: TriggerType;
  status: "succeeded" | "skipped" | "cancelled" | "failed";
  dry_run: boolean;
  context: AutomationContext;
  trace: BlockTrace[];
  error?: string | null;
  started_at: string;
  finished_at: string;
}

export interface AutomationUndoInfo {
  automation_name: string;
  created_at: string;
}

export interface AutomationListResponse {
  automations: AutomationRule[];
  paused: boolean;
  undo: AutomationUndoInfo | null;
  context: AutomationContext;
}

export interface AutomationTestInput {
  trigger_type?: TriggerType;
  world_name?: string;
  previous_world_name?: string;
  world_region?: string;
  instance_access?: string;
  member_names?: string[];
  muted?: boolean;
  member_count?: number;
  active_member_count?: number;
  world_duration_seconds?: number;
  vrchat_running?: boolean;
  capture_running?: boolean;
  osc_enabled?: boolean;
  unitext_enabled?: boolean;
  vr_overlay_headset_visible?: boolean;
  vr_overlay_wrist_visible?: boolean;
  active_preset_id?: string | null;
  language_session_kind?: string;
  translation_mode?: string;
  last_detected_language?: string;
  current_hour?: number;
  day_of_week?: string;
  all_flows?: boolean;
  draft?: AutomationInput;
}

export interface AutomationAiChatMessage {
  role: "user" | "assistant";
  content: string;
}

export interface AutomationAiChatRequest {
  messages: AutomationAiChatMessage[];
  current_draft?: AutomationInput;
  locale?: string;
}

export interface AutomationAiChatResponse {
  reply: string;
  summary?: string | null;
  draft?: AutomationInput | null;
  model: string;
}
