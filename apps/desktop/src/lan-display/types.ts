import type { JaRubyScript } from "../shared/protocol/ruby.ts";

export type LanLocale = "zh-CN" | "zh-Hant" | "ja-JP" | "en-US";
export type LanTheme = "dark" | "oled" | "light";
export type LanFontScale = "sm" | "md" | "lg" | "xl";
export type LanDisplayMode = "translation_first" | "translation_only" | "original_first";
export type CompactScrollMode = "fit" | "scroll";
export type ConnectionStatus = "connecting" | "connected" | "disconnected";
export type ActivePanel = "view" | "translation" | null;
export type ChatSendMode = "original" | "translation" | "bilingual";
export type ChatOutputTarget = "osc" | "unitext" | "both";
export type TranslationMode = "automatic" | "manual" | "disabled";

export interface LanDisplayPrefs {
  locale: LanLocale;
  theme: LanTheme;
  scale: LanFontScale;
  displayMode: LanDisplayMode;
  showPartials: boolean;
  rubyEnabled: boolean | null;
  rubyScript: JaRubyScript | null;
  targetFilter: string;
  showSpeaker: boolean;
  showMic: boolean;
  showChatbox: boolean;
  compactFontSize: number;
  compactScrollMode: CompactScrollMode;
}

export interface CaptureStateSnapshot {
  capture_requested: boolean;
  capture_running: boolean;
  microphone_capture_state: string;
}

export interface EffectivePermissions {
  allow_chatbox_send: boolean;
  allow_translation_control: boolean;
}

export interface HostConfig {
  show_partials: boolean;
  show_translation_partials: boolean;
  include_speaker: boolean;
  include_microphone: boolean;
  include_chatbox: boolean;
  effective_permissions: EffectivePermissions;
}

export interface LanRubySnapshot {
  enabled: boolean;
  surface_enabled: boolean;
  dictionary_ready: boolean;
  font_scale: number;
  script: JaRubyScript;
}

export interface SpeakerInfo {
  id?: string | null;
  index?: number | null;
  display_name?: string | null;
}

export interface TranslationSourceGroup {
  subtitle_ids?: number[];
}

export interface SubtitleTranslationItem {
  target_language: string;
  text: string;
  source_language?: string | null;
  source_group?: TranslationSourceGroup | null;
}

export interface LanSubtitle {
  id?: number | null;
  utterance_id?: string | null;
  source?: string | null;
  text: string;
  language?: string | null;
  detected_language?: string | null;
  created_at?: string | null;
  speaker?: SpeakerInfo | null;
  translations?: SubtitleTranslationItem[];
}

export interface PartialSubtitleEntry {
  utterance_id: string;
  source_utterance_id: string;
  source: string;
  text: string;
  language: string | null;
  translation?: string;
  target_language?: string;
  speaker: SpeakerInfo | null;
}

export interface VisibleTranslation {
  target_language: string;
  text: string;
  streaming: boolean;
  groupCount: number;
}

export interface ChatboxPreferences {
  follow_translation_settings?: boolean;
  target_language?: string | null;
  send_mode?: ChatSendMode;
  output_target?: ChatOutputTarget;
  overflow_policy?: string;
}

export interface VrchatMuteStatus {
  muted?: boolean;
}

export interface ChatboxStateSnapshot {
  osc_enabled?: boolean;
  unitext_feature_enabled?: boolean;
  unitext_enabled?: boolean;
  player_name?: string | null;
  message_format?: string | null;
  custom_format?: string | null;
  osc_overflow_policy?: string | null;
  vrchat_mute_status?: VrchatMuteStatus | null;
  preferences?: ChatboxPreferences | null;
}

export interface ChatboxPreviewResponse {
  text?: string;
  chunks?: string[];
  char_count: number;
  limit?: number | null;
  over_limit?: boolean;
  truncated?: boolean;
  sendable?: boolean;
}

export interface TranslationTargetConfig {
  target_language: string;
  use_default_model: boolean;
  backend: string;
  profile_id?: string | null;
  model?: string;
  model_by_profile?: Record<string, string>;
  thinking_enabled?: boolean;
  reasoning_control?: unknown;
}

export interface TranslationProfileOption {
  id: string;
  name: string;
  default_model?: string | null;
  requires_model?: boolean;
  supported_languages?: string[];
}

export interface LanguagePresetSummary {
  id: string;
  name: string;
  speaker_targets?: TranslationTargetConfig[];
  microphone_targets?: TranslationTargetConfig[];
}

export interface LanguageSessionInfo {
  kind: "global" | "preset";
  preset_id?: string | null;
  preset_name?: string | null;
}

export interface TranslationStateSnapshot {
  revision?: string;
  translation_mode?: TranslationMode;
  speaker_targets?: TranslationTargetConfig[];
  microphone_targets?: TranslationTargetConfig[];
  speaker_recognition_languages?: string[];
  microphone_recognition_languages?: string[];
  supported_translation_languages?: string[];
  plamo_supported_languages?: string[];
  plamo_ready?: boolean;
  plamo_model_id?: string | null;
  translation_profiles?: TranslationProfileOption[];
  language_presets?: LanguagePresetSummary[];
  language_session?: LanguageSessionInfo | null;
  osc?: {
    enabled?: boolean;
    preserve_original_text?: boolean;
  };
  unitext?: {
    feature_enabled?: boolean;
    enabled?: boolean;
  };
}

export interface ControlSnapshotPayload {
  host_config?: HostConfig;
  capture_state?: CaptureStateSnapshot;
  ruby?: LanRubySnapshot;
  translation_state?: TranslationStateSnapshot;
  chatbox_state?: ChatboxStateSnapshot;
}

export interface BootstrapResponse extends ControlSnapshotPayload {
  conversation_id?: string | null;
  subtitles?: LanSubtitle[];
  has_more?: boolean;
  next_before_id?: number | null;
}

export interface RecentChatEntry {
  original: string;
  translation: string;
}

export interface ChatDraftState {
  initialized: boolean;
  original: string;
  translation: string;
  translationOrigin: { provider: string; model: string | null } | null;
  sourceLanguage: string | null;
  followTranslationSettings: boolean;
  customTargetLanguage: string;
  sendMode: ChatSendMode;
  outputTarget: ChatOutputTarget;
  overflowPolicy: string;
  translationBasis: { original: string; targetLanguage: string } | null;
  preview: ChatboxPreviewResponse | null;
  busyStage: "translate" | "send" | null;
  error: string;
  recent: RecentChatEntry[];
}

export interface TranslationDraftState {
  translation_mode: TranslationMode;
  speaker_targets: TranslationTargetConfig[];
  microphone_targets: TranslationTargetConfig[];
  osc_enabled: boolean;
  osc_preserve_original: boolean;
  unitext_enabled: boolean;
  new_preset_name: string;
}

export type PendingTransDiscardAction =
  | { kind: "close" }
  | { kind: "switch"; mode: "global" | "preset"; presetId?: string };

export interface ToastMessage {
  text: string;
  tone: "normal" | "error";
}

export const FOLLOW_TRANSLATION_VALUE = "__follow_translation__";

export const DEFAULT_HOST_CONFIG: HostConfig = {
  show_partials: true,
  show_translation_partials: true,
  include_speaker: true,
  include_microphone: true,
  include_chatbox: true,
  effective_permissions: {
    allow_chatbox_send: false,
    allow_translation_control: false,
  },
};

export const DEFAULT_CAPTURE_STATE: CaptureStateSnapshot = {
  capture_requested: false,
  capture_running: false,
  microphone_capture_state: "stopped",
};

export const DEFAULT_LAN_RUBY: LanRubySnapshot = {
  enabled: false,
  surface_enabled: true,
  dictionary_ready: false,
  font_scale: 0.55,
  script: "hiragana",
};

export const INITIAL_CHAT_DRAFT: ChatDraftState = {
  initialized: false,
  original: "",
  translation: "",
  translationOrigin: null,
  sourceLanguage: null,
  followTranslationSettings: true,
  customTargetLanguage: "en",
  sendMode: "bilingual",
  outputTarget: "both",
  overflowPolicy: "split",
  translationBasis: null,
  preview: null,
  busyStage: null,
  error: "",
  recent: [],
};
