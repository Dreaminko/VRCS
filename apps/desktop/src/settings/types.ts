import type { AnkiSettings } from "../anki/types";
import type { AudioOutputSettings, MicrophoneSettings, VadSettings } from "../capture/types";
import type { ChatboxMessageFormat } from "../chatbox/types";
import type {
  ExternalApiSettings,
  LanServerSettings,
  McpSettings,
  OscInboundSettings,
  UniTextSettings,
  VrOverlaySettings,
  VrOcrSettings,
  VrcxSettings,
} from "../integrations/types";
import type { AsrSettings } from "../providers/types";
import type {
  GlossarySource,
  LanguagePreset,
  ModelBinding,
  ModelSelection,
  OscTranslationStrategy,
  ReasoningSetting,
  TranslationSettings,
} from "../shared/protocol/models";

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
} from "../shared/protocol/models";

export type ModelDownloadSource = "auto" | "official" | "mirror";

export interface Settings {
  schema_version: 54;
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
  vrcx: VrcxSettings;
  vr_overlay: VrOverlaySettings;
  ocr: VrOcrSettings;
  vision: VisionSettings;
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
  wrist: import("../integrations/types").VrOcrWristSettings | null;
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
