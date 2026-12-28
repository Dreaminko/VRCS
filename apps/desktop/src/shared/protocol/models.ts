export type ApiProvider = string;

export type ReasoningSetting =
  | { type: "effort"; value: string }
  | { type: "budget_tokens"; value: number };

export type TranslationBackend = "api" | "plamo_local";

export interface ModelBinding {
  backend?: TranslationBackend;
  profile_id: string | null;
  model: string;
}

export interface ModelSelection extends ModelBinding {
  use_default_model?: boolean;
}

export interface TranslationTargetSettings {
  use_default_model?: boolean;
  target_language: string;
  backend?: TranslationBackend;
  profile_id: string | null;
  model: string;
  model_by_profile?: Record<string, string>;
  thinking_enabled: boolean;
  reasoning_control?: ReasoningSetting | null;
}

export interface TranslationPromptSettings {
  system_prompt: string;
  cache_optimization_enabled?: boolean;
  context_enabled: boolean;
  include_speaker: boolean;
  include_microphone: boolean;
  include_chatbox: boolean;
  max_messages: number;
  max_chars: number;
}

export interface TranslationSettings {
  model_selection?: ModelSelection;
  mode: "disabled" | "manual" | "automatic";
  speaker_targets: TranslationTargetSettings[];
  microphone_targets: TranslationTargetSettings[];
  prompt: TranslationPromptSettings;
}

export type OscTranslationStrategy = "preferred_only" | "round_robin" | "all_languages";

export interface LanguagePreset {
  id: string;
  name: string;
  speaker_recognition_languages: string[];
  microphone_recognition_languages: string[];
  translation_mode: TranslationSettings["mode"];
  speaker_targets: TranslationTargetSettings[];
  microphone_targets: TranslationTargetSettings[];
  osc_translation_strategy: OscTranslationStrategy;
}

export interface GlossaryLocalSource {
  id: string;
  type: "local";
  name: string;
  enabled: boolean;
}

export interface GlossarySubscriptionSource {
  id: string;
  type: "subscription";
  url: string;
  display_name: string | null;
  enabled: boolean;
}

export type GlossarySource = GlossaryLocalSource | GlossarySubscriptionSource;

export interface GlossarySourceStatus {
  id: string;
  type: GlossarySource["type"];
  name: string;
  enabled: boolean;
  url: string | null;
  state: string;
  entry_count: number;
  effective_entry_count: number;
  omitted_entry_count: number;
  last_attempt_at: string | null;
  last_success_at: string | null;
  error_code: string | null;
  detail: string | null;
}
