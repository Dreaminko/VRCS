import { DEFAULT_FEATURE_SETTINGS } from "../src/settings/feature-availability.ts";
import test from "node:test";
import assert from "node:assert/strict";

import {
  createAnkiOptions,
  createRecognitionSourceOptions,
  deriveAnkiFieldIssues,
  recognitionSourceValue,
  resolveAutoPrefilledAnkiFields,
  selectRecognitionSource,
} from "../src/settings/settings-derived.ts";
import { DEFAULT_OCR_SETTINGS, DEFAULT_VR_OVERLAY_SETTINGS } from "../src/settings/vr-overlay-settings.ts";
import type { ApiProfileView, ProviderDefinition } from "../src/providers/types.ts";
import type { AnkiStatus } from "../src/anki/types.ts";
import { DEFAULT_VISION_SETTINGS } from "../src/settings/vision-settings.ts";
import {
  applyModelDefaults,
  translationPromptBackend,
  translationSelectionReady,
} from "../src/settings/model-selection.ts";
import { targetLanguageCodes } from "../src/settings/translation/language-settings.ts";
import type { Settings } from "../src/settings/types.ts";

const settings: Settings = {
  schema_version: 55,
  model_defaults: {
    text: { profile_id: null, model: "" },
    translation: { profile_id: null, model: "" },
    vision: { profile_id: null, model: "" },
  },
  learning_ai: { profile_id: null, model: "", use_default_model: true, thinking_enabled: false },
  vrchat_chatbox: { enabled: false },
  vrchat_context: {
    include_in_asr_context: false,
    include_in_translation_context: false,
    include_world_name: true,
  },
  conversation_titles: { auto_generate: false, profile_id: null, model: "", output_language: "auto" },
  features: { ...DEFAULT_FEATURE_SETTINGS },
  server: { host: "127.0.0.1", port: 8766 },
  storage: {
    database_path: "data/vrcs.db",
    model_directory: "models/asr",
    subtitle_history_max_bytes: 100 * 1024 * 1024,
    model_download_source: "auto",
  },
  audio: {
    sample_rate: 16_000,
    output: { mode: "system", device_id: null, trigger_threshold_dbfs: -45 },
    microphone: { mode: "default", device_id: null, trigger_threshold_dbfs: -45 },
  },
  vad: { endpointing: "silence", silence_seconds: 0.4, max_speech_seconds: 6 },
  asr: { backend: "qwen_local_managed", speaker_languages: [], microphone_languages: [], managed_qwen: { package_id: "qwen3-asr-0.6b-q8_0", device: "auto" }, active_profile_id: null, service_settings: {} },
  translation: { mode: "disabled", speaker_targets: [{ target_language: "zh-Hans", profile_id: null, model: "gpt-5-mini", thinking_enabled: false }], microphone_targets: [{ target_language: "en", profile_id: null, model: "gpt-5-mini", thinking_enabled: false }], prompt: { system_prompt: "", context_enabled: false, include_speaker: true, include_microphone: true, include_chatbox: true, max_messages: 5, max_chars: 4000 } },
  local_translation: { device: "cpu" },
  language_presets: [],
  glossary: { llm_enabled: true, asr_enabled: true, sources: [] },
  osc: { enabled: false, port: 9000, mute_sync_enabled: true, preserve_original_text: true, translation_strategy: "preferred_only" },
  unitext: { enabled: false, port: 9000, tier: "auto", interval_ms: 150, include_microphone: true, include_speaker: true, preserve_original_text: true, show_player_id: true, mute_sync_enabled: true, clear_after_seconds: 30 },
  dictionary: { selection_lookup_enabled: true },
  anki: {
    enabled: true,
    port: 8765,
    deck: "VRCS",
    model: "Basic",
    front_field: "Front",
    back_field: "Back",
  },
  external_api: { enabled: false, host: "127.0.0.1", port: 8767, require_token: false },
  vrcx: { enabled: false, port: 22500, include_in_llm_context: false, include_in_asr_context: false },
  vr_overlay: DEFAULT_VR_OVERLAY_SETTINGS,
  ocr: DEFAULT_OCR_SETTINGS,
  vision: DEFAULT_VISION_SETTINGS,
};

const ankiStatus: AnkiStatus = {
  connected: true,
  version: 6,
  decks: ["Default", "VRCS"],
  models: ["Basic", "Japanese"],
  fields: ["Front", "Back", "Reading"],
  configuration_valid: true,
  error_code: null,
  status_code: "ready",
  params: {},
  detail: "",
  message: "",
};

function profile(id: string, provider: string, enabled: ApiProfileView["enabled_capabilities"]): ApiProfileView {
  return {
    id,
    name: id,
    provider,
    enabled_capabilities: enabled,
    provider_display_name: provider,
    active: false,
    translation_active: false,
    credential: { configured: true, stored_configured: true, environment_override: false, storage_available: true, reason_code: null, source: "credential_manager" },
    capabilities: {
      supports_streaming: false,
      supports_model_listing: false,
      requires_api_key: true,
      is_local: false,
      supports_context: false,
      supports_translation: enabled.includes("text_translation"),
      supports_asr: enabled.includes("speech_to_text"),
      supports_text_generation: enabled.includes("text_generation"),
      supports_image_understanding: enabled.includes("image_understanding"),
      supports_custom_translation_language: false,
      supported_languages: [],
    },
    support_levels: { asr: null, translation: null },
  };
}

const definitions: ProviderDefinition[] = [
  {
    id: "alpha",
    display_name: "Alpha",
    category: "cloud_provider",
    connection: { base_url: { mode: "fixed", default: "https://alpha.example" }, auth_modes: ["bearer"], default_auth_mode: "bearer", fields: [] },
    services: [
      { id: "alpha-live", display_name: "Alpha Live", capabilities: ["speech_to_text"], adapter: "alpha", recognition_transport: "realtime_stream", partial_results: true, models: ["alpha-1"], model_listing: false, supports_context: true },
      { id: "alpha-batch", display_name: "Alpha Batch", capabilities: ["speech_to_text"], adapter: "alpha", recognition_transport: "segmented_upload", partial_results: false, models: ["alpha-2"], model_listing: false, supports_context: false },
    ],
    support_levels: { asr: "native", translation: null },
    capabilities: { supports_streaming: true, supports_model_listing: false, requires_api_key: true, is_local: false, supports_context: true, supports_translation: false, supports_asr: true, supports_text_generation: false, supports_image_understanding: false, supports_custom_translation_language: false, supported_languages: [] },
  },
];

const profiles = [
  profile("alpha-profile", "alpha", ["speech_to_text"]),
  profile("translation-profile", "alpha", ["text_translation"]),
];


test("recognition source selects a profile and service atomically", () => {
  const selected = selectRecognitionSource(settings.asr, "alpha-profile", profiles, definitions);
  assert.equal(selected.active_profile_id, "alpha-profile");
  assert.equal(selected.backend, "alpha-live");
  assert.equal(selected.service_settings["alpha-live"]?.model, "alpha-1");
  assert.equal(recognitionSourceValue(selected), "alpha-profile");

  assert.deepEqual(
    selectRecognitionSource(selected, "translation-profile", profiles, definitions),
    selected,
  );

  const local = selectRecognitionSource(selected, "managed_qwen", profiles, definitions);
  assert.equal(local.backend, "qwen_local_managed");
  assert.equal(local.active_profile_id, null);
  assert.equal(recognitionSourceValue(local), "managed_qwen");
});

test("translation readiness accepts local PLaMo with an API-capable fallback", () => {
  assert.equal(translationSelectionReady({
    backend: "plamo_local",
    profile_id: null,
    model: "plamo-3-translate-0.8b-q4_k_m",
  }, profiles), true);
  assert.equal(translationSelectionReady({
    backend: "plamo_local",
    profile_id: null,
    model: "another-model",
  }, profiles), false);
  assert.equal(translationSelectionReady({
    backend: "api",
    profile_id: "translation-profile",
    model: "api-model",
  }, profiles), true);
});

test("local translation defaults replace unsupported inherited target languages", () => {
  const local = applyModelDefaults({
    ...settings,
    translation: {
      ...settings.translation,
      model_selection: {
        backend: "plamo_local",
        profile_id: null,
        model: "plamo-3-translate-0.8b-q4_k_m",
        use_default_model: false,
      },
      speaker_targets: [{
        target_language: "pt-BR",
        profile_id: null,
        model: "",
        thinking_enabled: false,
        use_default_model: true,
      }],
    },
  });

  assert.equal(local.translation.speaker_targets[0].backend, "plamo_local");
  assert.equal(local.translation.speaker_targets[0].target_language, "ja");
});

test("live ASR keeps its first target language when local translation owns later routes", () => {
  const local = settings.translation.speaker_targets[0];
  const next = applyModelDefaults({
    ...settings,
    asr: { ...settings.asr, backend: "gemini_live_translate" },
    translation: {
      ...settings.translation,
      model_selection: {
        backend: "plamo_local",
        profile_id: null,
        model: "plamo-3-translate-0.8b-q4_k_m",
        use_default_model: false,
      },
      speaker_targets: [
        { ...local, target_language: "pt-BR", use_default_model: true },
        { ...local, target_language: "yue-Hant", use_default_model: true },
      ],
    },
  });

  assert.equal(next.translation.speaker_targets[0].target_language, "pt-BR");
  assert.equal(next.translation.speaker_targets[1].target_language, "ja");
});

test("live service language choices take priority over a local route backend", () => {
  const target = {
    target_language: "pt-BR",
    backend: "plamo_local" as const,
    profile_id: null,
    model: "plamo-3-translate-0.8b-q4_k_m",
    thinking_enabled: false,
  };

  assert.equal(
    targetLanguageCodes(target, [], profiles, "gemini_live_translate").includes("pt-BR"),
    true,
  );
});

test("API-only task bindings do not send a translation backend field", () => {
  const resolved = applyModelDefaults(settings);

  assert.equal("backend" in resolved.conversation_titles, false);
  assert.equal("backend" in resolved.vision, false);
  assert.equal("backend" in resolved.learning_ai, false);
  assert.equal(resolved.translation.model_selection?.backend, "api");
});

test("mixed translation routes keep the shared API prompt editor visible", () => {
  assert.equal(translationPromptBackend([
    { backend: "plamo_local" },
    { backend: "api" },
  ]), "api");
  assert.equal(translationPromptBackend([
    { backend: "plamo_local" },
    { backend: "plamo_local" },
  ]), "plamo_local");
});


test("Anki options retain current values and prevent duplicate field mapping", () => {
  const options = createAnkiOptions(ankiStatus, settings.anki);

  assert.deepEqual(options.decks, ["VRCS", "Default"]);
  assert.deepEqual(options.models.map((option) => option.value), ["Basic", "Japanese"]);
  assert.deepEqual(options.frontFields.map((option) => option.value), ["Front", "Reading"]);
  assert.deepEqual(options.backFields.map((option) => option.value), ["Back", "Reading"]);
});

test("Anki options omit empty or nonexistent values when connected, flag issues, and auto-prefill localized fields", () => {
  const frenchStatus: AnkiStatus = {
    connected: true,
    version: 6,
    decks: ["Par défaut"],
    models: ["Basique", "Texte à trous"],
    fields: [],
    configuration_valid: false,
    error_code: "unconfigured",
    status_code: "anki.unconfigured",
    params: {},
    detail: "",
    message: "",
  };

  // Fresh unconfigured defaults produce clean option lists without empty strings and flag unselected issues.
  const emptyAnki = { enabled: true, port: 8765, deck: "", model: "", front_field: "", back_field: "" };
  const emptyOptions = createAnkiOptions(frenchStatus, emptyAnki);
  assert.deepEqual(emptyOptions.decks, ["Par défaut"]);
  assert.deepEqual(emptyOptions.models.map((o) => o.value), ["Basique", "Texte à trous"]);
  assert.deepEqual(emptyOptions.frontFields, []);
  assert.deepEqual(emptyOptions.backFields, []);
  assert.deepEqual(deriveAnkiFieldIssues(frenchStatus, emptyAnki), {
    deck: { kind: "unselected" },
    model: { kind: "unselected" },
    front_field: { kind: "unselected" },
    back_field: { kind: "unselected" },
  });

  // Legacy English "VRCS" / "Basic" values on a French Anki system are omitted from dropdown options and flagged as missing.
  const legacyOptions = createAnkiOptions(frenchStatus, settings.anki);
  assert.deepEqual(legacyOptions.decks, ["Par défaut"]);
  assert.deepEqual(legacyOptions.models.map((o) => o.value), ["Basique", "Texte à trous"]);
  assert.deepEqual(legacyOptions.frontFields, []);
  assert.deepEqual(legacyOptions.backFields, []);
  assert.deepEqual(deriveAnkiFieldIssues(frenchStatus, settings.anki), {
    deck: { kind: "missing", value: "VRCS" },
    model: { kind: "missing", value: "Basic" },
    front_field: { kind: "unselected" },
    back_field: { kind: "unselected" },
  });

  // Selecting "Basique" loads ["Recto", "Verso"] and auto-prefills the first two fields cleanly.
  const frenchBasiqueStatus: AnkiStatus = {
    ...frenchStatus,
    fields: ["Recto", "Verso"],
  };
  const prefilled = resolveAutoPrefilledAnkiFields(
    { ...emptyAnki, deck: "Par défaut", model: "Basique" },
    frenchBasiqueStatus,
  );
  assert.deepEqual(prefilled, { front_field: "Recto", back_field: "Verso" });

  // Once prefilled, no further auto-prefill is triggered and all field issues clear.
  const readyAnki = { ...emptyAnki, deck: "Par défaut", model: "Basique", ...prefilled! };
  assert.equal(resolveAutoPrefilledAnkiFields(readyAnki, frenchBasiqueStatus), null);
  assert.deepEqual(deriveAnkiFieldIssues(frenchBasiqueStatus, readyAnki), {
    deck: null,
    model: null,
    front_field: null,
    back_field: null,
  });
});

test("createRecognitionSourceOptions aligns profile display and unavailable fallback", () => {
  const labels = {
    managedQwen: "Local Qwen ASR",
    qwenUnavailable: "Qwen unavailable",
    selectApiProfile: "Select an API profile",
    unavailable: "Unavailable",
  };
  const customProfile: ApiProfileView = {
    ...profile("custom-asr", "openai", ["speech_to_text"]),
    name: "Work OpenAI",
    provider_display_name: "OpenAI",
  };
  const presetProfile: ApiProfileView = {
    ...profile("preset-groq", "groq", ["speech_to_text"]),
    name: "  groq  ",
    provider_display_name: "Groq",
  };
  const translationOnly: ApiProfileView = {
    ...profile("tx-only", "deepl", ["text_translation"]),
    name: "DeepL Translate",
    provider_display_name: "DeepL",
  };
  const allProfiles = [customProfile, presetProfile, translationOnly];

  const supported = createRecognitionSourceOptions({
    asr: { ...settings.asr, backend: "qwen_local_managed", active_profile_id: null },
    apiProfiles: allProfiles,
    qwenSupported: true,
    labels,
  });
  assert.deepEqual(supported, [
    { value: "managed_qwen", label: "Local Qwen ASR", disabled: false, description: undefined },
    { value: "custom-asr", label: "Work OpenAI", description: "OpenAI" },
    { value: "preset-groq", label: "  groq  ", description: undefined },
  ]);

  const unsupported = createRecognitionSourceOptions({
    asr: { ...settings.asr, backend: "openai_realtime", active_profile_id: null },
    apiProfiles: allProfiles,
    qwenSupported: false,
    labels,
  });
  assert.deepEqual(unsupported[0], { value: "", label: "Select an API profile" });
  assert.deepEqual(unsupported[1], {
    value: "managed_qwen",
    label: "Local Qwen ASR",
    disabled: true,
    description: "Qwen unavailable",
  });

  const missingProfile = createRecognitionSourceOptions({
    asr: { ...settings.asr, backend: "openai_realtime", active_profile_id: "deleted-id" },
    apiProfiles: allProfiles,
    qwenSupported: true,
    labels,
  });
  assert.deepEqual(missingProfile.at(-1), {
    value: "deleted-id",
    label: "deleted-id",
    description: "Unavailable",
  });

  const ineligibleProfile = createRecognitionSourceOptions({
    asr: { ...settings.asr, backend: "openai_realtime", active_profile_id: "tx-only" },
    apiProfiles: allProfiles,
    qwenSupported: true,
    labels,
  });
  assert.deepEqual(ineligibleProfile.at(-1), {
    value: "tx-only",
    label: "DeepL Translate",
    description: "Unavailable",
  });
});
