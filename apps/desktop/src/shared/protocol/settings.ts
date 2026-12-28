import type {
  GlossarySource,
  LanguagePreset,
  ModelBinding,
  ModelSelection,
  OscTranslationStrategy,
  ReasoningSetting,
  TranslationSettings,
  TranslationTargetSettings,
} from "./models";
import type { UniTextTier } from "./runtime";

export type {
  GlossaryLocalSource,
  GlossarySource,
  GlossarySourceStatus,
  GlossarySubscriptionSource,
  LanguagePreset,
  ModelBinding,
  ModelSelection,
  OscTranslationStrategy,
  TranslationBackend,
  TranslationPromptSettings,
  TranslationSettings,
  TranslationTargetSettings,
} from "./models";

export interface AnkiSettings {
  enabled: boolean;
  port: number;
  deck: string;
  model: string;
  front_field: string;
  back_field: string;
}

export interface AudioOutputSettings {
  mode: "system" | "vrchat" | "vrchat_players" | "disabled";
  device_id: number | null;
  device_key?: string | null;
  trigger_threshold_dbfs: number;
  player_audio?: PlayerAudioSettings;
}

export interface PlayerAudioSettings {
  enabled?: boolean;
  enhanced_capture_mode?: boolean;
  pagefile_drive: string;
  opus_library_path: string;
  max_players: number;
  max_visible_players?: number;
  proximity?: PlayerProximitySettings;
  view_priority?: PlayerViewPrioritySettings;
  selected_user_names?: Record<string, string>;
  /** Per-player source rules keyed by stable VRChat user IDs. */
  source_overrides?: Record<string, PlayerSourceOverride>;
  /** `allowlist` keeps both sources off until enabled; `everyone` keeps both on until disabled. */
  source_mode?: PlayerSourceMode;
}

export type PlayerSourceMode = "everyone" | "allowlist";

export interface PlayerSourceOverride {
  chatbox_disabled: boolean;
  voice_disabled: boolean;
}

export interface PlayerProximitySettings {
  enabled: boolean;
  radius_m: number;
}

export interface PlayerViewPrioritySettings {
  enabled: boolean;
  horizontal_fov_deg: number;
}

export interface MicrophoneSettings {
  mode: "default" | "device" | "disabled";
  device_id: number | null;
  device_key?: string | null;
  trigger_threshold_dbfs: number;
}

export interface VadSettings {
  endpointing: "silence" | "smart_turn";
  silence_seconds: number;
  max_speech_seconds: number;
}

export type ChatboxMessageFormat =
  | "original_newline_translation"
  | "translation_newline_original"
  | "slash_separated"
  | "custom";

export interface ExternalApiSettings {
  enabled: boolean;
  host: string;
  port: number;
  require_token: boolean;
}

export interface McpPermissionsSettings {
  allow_read: boolean;
  allow_learning_write: boolean;
  allow_automation_write?: boolean;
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

export interface LanDisplayPermissionsSettings {
  allow_chatbox_send: boolean;
  allow_translation_control: boolean;
}

export interface LanDisplaySettings {
  enabled: boolean;
  host: string;
  port: number;
  require_auth: boolean;
  allow_private_networks_only: boolean;
  show_partials: boolean;
  show_translation_partials: boolean;
  include_speaker: boolean;
  include_microphone: boolean;
  include_chatbox: boolean;
  history_limit: number;
  permissions: LanDisplayPermissionsSettings;
}

export interface VrcxSettings {
  enabled: boolean;
  port: number;
  include_in_llm_context: boolean;
  include_in_asr_context: boolean;
}

export type VrOverlayTranslationDisplay = "preferred_only" | "all_languages";
export type VrOverlayBackend = "auto" | "openvr" | "openxr";
export type VrOverlayActiveBackend = Exclude<VrOverlayBackend, "auto">;
export type VrOverlayHand = "left" | "right" | "dominant";
export type VrOverlayControllerHand = "left" | "right";
export const AUTOMATION_WRIST_MENU_PREFIX = "automation:" as const;
export type AutomationWristMenuItemId = `${typeof AUTOMATION_WRIST_MENU_PREFIX}${string}`;

export type BuiltinVrOverlayWristMenuItemId =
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

export type VrOverlayWristMenuItemId =
  | BuiltinVrOverlayWristMenuItemId
  | AutomationWristMenuItemId;

const AUTOMATION_WRIST_ID_PATTERN = /^[A-Za-z0-9._-]{1,128}$/;

export function isValidAutomationWristMenuId(id: string): boolean {
  return AUTOMATION_WRIST_ID_PATTERN.test(id);
}

export function makeAutomationWristMenuItemId(automationId: string): AutomationWristMenuItemId {
  return `${AUTOMATION_WRIST_MENU_PREFIX}${automationId}`;
}

export function parseAutomationWristMenuItemId(itemId: string): string | null {
  if (!itemId.startsWith(AUTOMATION_WRIST_MENU_PREFIX)) return null;
  const raw = itemId.slice(AUTOMATION_WRIST_MENU_PREFIX.length);
  return isValidAutomationWristMenuId(raw) ? raw : null;
}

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

export type VrOcrWristSettings = Pick<VrOverlayWristSettings,
  "hand" | "dominant_hand" | "offset_x_m" | "offset_y_m" | "offset_z_m" |
  "pitch_deg" | "yaw_deg" | "roll_deg" | "width_m" | "opacity" | "font_size_px">;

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

export function isUnitextEffectivelyEnabled(
  settings: {
    features?: Partial<Pick<FeatureSettings, "unitext">> | null;
    unitext?: Partial<Pick<UniTextSettings, "enabled">> | null;
  } | null | undefined,
): boolean {
  return Boolean(settings?.features?.unitext !== false && settings?.unitext?.enabled);
}

export interface RecognitionServiceSettings {
  model: string;
  context: string;
}

export interface AsrSettings {
  backend: string;
  speaker_languages: string[];
  microphone_languages: string[];
  managed_qwen: {
    package_id: string;
    device: "auto" | "cpu" | "gpu";
    gpu_device?: string | null;
    keep_loaded?: boolean;
  };
  active_profile_id: string | null;
  service_settings: Record<string, RecognitionServiceSettings>;
}

export type ModelDownloadSource = "auto" | "official" | "mirror";

export type {
  JaRubyLanguageSettings,
  JaRubyScript,
  RubyAnkiExportMode,
  RubyLanguagesSettings,
  RubySettings,
  RubySurfacesSettings,
} from "./ruby";
import type { RubySettings } from "./ruby";

export interface Settings {
  schema_version: 57;
  model_defaults: ModelDefaults;
  learning_ai: LearningAiSettings;
  vrchat_chatbox: VrchatChatboxConfig;
  vrchat_context: VrchatContextConfig;
  vrchat_player_id?: string;
  conversation_titles: ConversationTitleSettings;
  features: FeatureSettings;
  server: {
    host: string;
    port: number;
  };
  storage: {
    database_path: string;
    model_directory: string;
    subtitle_history_max_bytes: number;
    model_download_source: ModelDownloadSource;
  };
  audio: {
    sample_rate: number;
    output: AudioOutputSettings;
    microphone: MicrophoneSettings;
  };
  vad: VadSettings;
  asr: AsrSettings;
  translation: TranslationSettings;
  local_inference?: {
    gpu_preference: string;
  };
  local_translation: {
    device: "cpu" | "auto" | "gpu";
    gpu_device?: string | null;
  };
  language_presets: LanguagePreset[];
  glossary: GlossarySettings;
  osc: {
    enabled: boolean;
    port: number;
    mute_sync_enabled: boolean;
    preserve_original_text: boolean;
    translation_strategy: OscTranslationStrategy;
    message_format?: ChatboxMessageFormat;
    custom_format?: string | null;
    overflow_policy?: "smart_truncate" | "split";
    chunk_interval_seconds?: number;
    inbound?: OscInboundSettings;
  };
  unitext: UniTextSettings;
  dictionary: {
    selection_lookup_enabled: boolean;
  };
  anki: AnkiSettings;
  external_api: ExternalApiSettings;
  mcp?: McpSettings;
  lan_server?: LanServerSettings;
  lan_display?: LanDisplaySettings;
  vrcx: VrcxSettings;
  vr_overlay: VrOverlaySettings;
  ocr: VrOcrSettings;
  vision: VisionSettings;
  ruby?: RubySettings;
}

export interface VrchatChatboxConfig {
  enabled: boolean;
}

export interface VrchatContextConfig {
  include_in_asr_context: boolean;
  include_in_translation_context: boolean;
  include_world_name: boolean;
}

export interface ConversationTitleSettings {
  use_default_model?: boolean;
  auto_generate: boolean;
  auto_generate_summary?: boolean;
  include_player_names?: boolean;
  profile_id: string | null;
  model: string;
  output_language: string;
}

export interface FeatureSettings {
  glossary: boolean;
  learning: boolean;
  automation: boolean;
  anki: boolean;
  vrcx: boolean;
  ocr: boolean;
  visual_question_answering: boolean;
  vr_overlay: boolean;
  osc_inbound: boolean;
  unitext: boolean;
  external_api: boolean;
  mcp: boolean;
  lan_server: boolean;
  lan_display: boolean;
}

export type FeatureKey = keyof FeatureSettings;

export type VisionDisplayMode = "wrist" | "world";

export interface VisionSettings {
  use_default_model?: boolean;
  enabled: boolean;
  vr_enabled: boolean;
  display_mode: VisionDisplayMode;
  desktop_enabled: boolean;
  desktop_shortcut: string;
  profile_id: string | null;
  model: string;
  thinking_enabled: boolean;
  reasoning_control?: ReasoningSetting | null;
  answer_language: string;
  system_prompt: string;
  max_capture_seconds: number;
  asr_finalize_timeout_ms: number;
  request_timeout_seconds: number;
  max_output_tokens: number;
  image_max_edge: number;
  image_max_bytes: number;
  display_seconds: number;
  wrist: VrOcrWristSettings | null;
}

export interface ModelDefaults {
  text: ModelBinding;
  translation: ModelBinding;
  vision: ModelBinding;
}

export interface LearningAiSettings extends ModelSelection {
  thinking_enabled: boolean;
  reasoning_control?: ReasoningSetting | null;
}

export type GlossaryCategory = "person" | "world" | "game" | "custom";

export interface GlossaryEntry {
  source: string;
  target?: string | null;
  source_lang?: string | null;
  aliases?: string[];
  targets?: Record<string, string>;
  keep_original?: boolean;
  bidirectional?: boolean;
  category: GlossaryCategory;
  case_sensitive: boolean;
  note?: string | null;
}

export interface GlossarySettings {
  llm_enabled: boolean;
  asr_enabled: boolean;
  sources: GlossarySource[];
}

export interface GlossaryEntryOmission {
  index: number;
  reason: "shadowed" | "limit";
  shadowed_by?: string | null;
}

export interface TranslationPromptPreview {
  format?: "api" | "pfml3";
  instructions: string;
  prompt?: string;
  context_message_count: number;
  context_char_count: number;
}

export interface LocalTranslationModelStatus {
  id: "plamo-3-translate-0.8b-q4_k_m";
  revision: string;
  bytes: number;
  sha256: string;
  license: string;
  license_url: string;
  license_accepted: boolean;
  status: "not_downloaded" | "downloading" | "verifying" | "installed" | "corrupt" | "error";
  downloaded_bytes: number;
  total_bytes: number;
  progress: number;
  error: string | null;
}

export interface LocalTranslationRuntimeStatus {
  status: "not_loaded" | "loading" | "ready" | "error";
  device: "cpu" | "gpu";
  device_name?: string | null;
  fallback?: string | null;
  model: "plamo-3-translate-0.8b-q4_k_m";
  runtime_available: boolean;
  error: string | null;
}

export interface LocalTranslationStatus {
  model: LocalTranslationModelStatus;
  runtime: LocalTranslationRuntimeStatus;
  languages: string[];
  license: {
    name: string;
    url: string;
    attribution: string;
  };
}
