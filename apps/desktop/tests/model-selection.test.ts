import assert from "node:assert/strict";
import test from "node:test";
import {
  applyModelDefaults,
  defaultBindingNeedsModel,
  isModelSelectionDirty,
  learningModelSelection,
  profileProviderDescription,
} from "../src/settings/model-selection.ts";
import type { ApiProfileView } from "../src/providers/types.ts";
import type { Settings } from "../src/settings/types.ts";
import { selectVisionModel, visionModels } from "../src/settings/vision-settings.ts";

const binding = (model: string, use_default_model = true) => ({ profile_id: "profile", model, use_default_model });
function settings(): Settings {
  return {
    asr: { backend: "qwen_realtime" },
    model_defaults: {
      text: binding("text"),
      translation: binding("translation"),
      vision: binding("image"),
    },
    language_presets: [],
    translation: {
      model_selection: binding("old"),
      speaker_targets: [{ ...binding("old"), target_language: "en" }],
      microphone_targets: [{ ...binding("custom", false), target_language: "ja" }],
    },
    ocr: { model_selection: binding("old"), targets: [{ ...binding("old"), target_language: "zh-Hans" }] },
    conversation_titles: binding("old"), vision: binding("old"),
    learning_ai: { ...binding("old"), thinking_enabled: false },
  } as unknown as Settings;
}

test("resolves defaults through task selections and shares them with every target", () => {
  const original = settings();
  const result = applyModelDefaults(original);
  assert.equal(result.translation.speaker_targets[0].model, "translation");
  assert.equal(result.translation.speaker_targets[0].use_default_model, true);
  assert.equal(result.translation.microphone_targets[0].model, "translation");
  assert.equal(result.translation.microphone_targets[0].use_default_model, true);
  assert.equal(result.ocr.targets[0].model, "translation");
  assert.equal(result.conversation_titles.model, "text");
  assert.equal(result.vision.model, "image");
  assert.equal(result.learning_ai.model, "text");
  assert.equal(original.vision.model, "old");
  result.model_defaults = { ...result.model_defaults, text: binding("new") };
  const updated = applyModelDefaults(result);
  assert.equal(updated.learning_ai.model, "new");
  assert.equal(updated.ocr.targets[0].model, "translation");
  assert.equal(updated.translation.speaker_targets[0].model, "translation");
  updated.model_defaults = { ...updated.model_defaults, translation: binding("translation-two") };
  const translated = applyModelDefaults(updated);
  assert.equal(translated.ocr.targets[0].model, "translation-two");
  assert.equal(translated.translation.speaker_targets[0].model, "translation-two");
  assert.equal(translated.translation.microphone_targets[0].model, "translation-two");
});

test("missing legacy inheritance flags preserve saved choices and learning uses Core", () => {
  const original = settings();
  delete original.vision.use_default_model;
  original.learning_ai = { ...binding("learning", false), thinking_enabled: true };
  assert.equal(applyModelDefaults(original).vision.model, "old");
  assert.equal(learningModelSelection(original).model, "learning");
  assert.equal(learningModelSelection(original).thinking_enabled, true);
});

test("inherited local translation disables thinking", () => {
  const original = settings();
  original.translation.model_selection = {
    backend: "plamo_local",
    profile_id: null,
    model: "plamo-3-translate-0.8b-q4_k_m",
    use_default_model: false,
  };
  original.translation.speaker_targets[0] = {
    ...original.translation.speaker_targets[0],
    backend: "api",
    profile_id: "profile",
    model: "old",
    use_default_model: true,
    thinking_enabled: true,
    reasoning_control: { type: "effort", value: "high" },
  };

  const resolved = applyModelDefaults(original).translation.speaker_targets[0];

  assert.equal(resolved.backend, "plamo_local");
  assert.equal(resolved.thinking_enabled, false);
  assert.equal(resolved.reasoning_control, null);
});

test("defaultBindingNeedsModel buffers incomplete API profile switches across capabilities", () => {
  const profiles: ApiProfileView[] = [
    {
      id: "llm",
      name: "LLM",
      provider: "openai_compatible",
      provider_display_name: "OpenAI Compatible",
      enabled_capabilities: ["text_generation", "text_translation", "image_understanding"],
      credential: { configured: true },
      capabilities: {
        supports_model_listing: true,
        supports_text_generation: true,
        supported_languages: [],
      },
    } as unknown as ApiProfileView,
    {
      id: "translator",
      name: "Translator",
      provider: "deepl",
      provider_display_name: "DeepL",
      enabled_capabilities: ["text_translation"],
      credential: { configured: true },
      capabilities: {
        supports_model_listing: false,
        supports_text_generation: false,
        supported_languages: ["en", "ja"],
      },
    } as unknown as ApiProfileView,
  ];

  assert.equal(
    defaultBindingNeedsModel("text_generation", { backend: "api", profile_id: "llm", model: "" }, profiles),
    true,
  );
  assert.equal(
    defaultBindingNeedsModel("text_generation", { backend: "api", profile_id: "llm", model: "gpt-4o" }, profiles),
    false,
  );
  assert.equal(
    defaultBindingNeedsModel("text_generation", { backend: "api", profile_id: null, model: "" }, profiles),
    false,
  );
  assert.equal(
    defaultBindingNeedsModel("image_understanding", { backend: "api", profile_id: "llm", model: "  " }, profiles),
    true,
  );
  assert.equal(
    defaultBindingNeedsModel("text_translation", { backend: "api", profile_id: "translator", model: "" }, profiles),
    false,
  );
  assert.equal(
    defaultBindingNeedsModel("text_translation", { backend: "plamo_local", profile_id: null, model: "plamo-3-translate-0.8b-q4_k_m" }, profiles),
    false,
  );
  assert.equal(
    defaultBindingNeedsModel("text_generation", { backend: "api", profile_id: "managed_llama_local", model: "" }, profiles),
    true,
  );
  assert.equal(
    defaultBindingNeedsModel("text_translation", { backend: "api", profile_id: "managed_llama_local", model: "   " }, profiles),
    true,
  );
  assert.equal(
    defaultBindingNeedsModel("image_understanding", { backend: "api", profile_id: "managed_llama_local", model: "" }, profiles),
    true,
  );
  assert.equal(
    defaultBindingNeedsModel("text_generation", { backend: "api", profile_id: "managed_llama_local", model: "qwen3-4b" }, profiles),
    false,
  );
  assert.equal(
    defaultBindingNeedsModel("image_understanding", { backend: "api", profile_id: "managed_llama_local", model: "qwen3-vl" }, profiles),
    false,
  );
});

test("profileProviderDescription omits duplicate provider preset names", () => {
  assert.equal(
    profileProviderDescription({ name: "OpenAI", provider_display_name: "OpenAI" }),
    undefined,
  );
  assert.equal(
    profileProviderDescription({ name: "openai", provider_display_name: "OpenAI" }),
    undefined,
  );
  assert.equal(
    profileProviderDescription({ name: "  OpenAI  ", provider_display_name: " OpenAI " }),
    undefined,
  );
  assert.equal(
    profileProviderDescription({ name: "My Profile", provider_display_name: "   " }),
    undefined,
  );
  assert.equal(
    profileProviderDescription({ name: "Work Account", provider_display_name: " OpenAI " }),
    "OpenAI",
  );
});

test("isModelSelectionDirty detects source, binding, thinking, and reasoning edits", () => {
  const fallback = { backend: "api" as const, profile_id: "p1", model: "gpt-4o" };
  const inherited: {
    backend: "api" | "plamo_local";
    profile_id: string | null;
    model: string;
    use_default_model: boolean;
    thinking_enabled: boolean;
    reasoning_control: { type: "effort"; value: string } | { type: "budget_tokens"; value: number } | null;
  } = {
    backend: "api",
    profile_id: null,
    model: "",
    use_default_model: true,
    thinking_enabled: false,
    reasoning_control: null,
  };

  assert.equal(isModelSelectionDirty(inherited, { ...inherited }, fallback), false);
  assert.equal(
    isModelSelectionDirty(inherited, { ...inherited, use_default_model: false, profile_id: "p1", model: "gpt-4o" }, fallback),
    true,
  );
  assert.equal(
    isModelSelectionDirty(inherited, { ...inherited, thinking_enabled: true }, fallback),
    true,
  );
  assert.equal(
    isModelSelectionDirty(
      inherited,
      { ...inherited, profile_id: fallback.profile_id, model: fallback.model, reasoning_control: { type: "effort", value: "high" } },
      fallback,
    ),
    true,
  );

  const independent = {
    backend: "api" as const,
    profile_id: "p1",
    model: "gpt-4o",
    use_default_model: false,
    thinking_enabled: true,
    reasoning_control: { type: "effort" as const, value: "medium" },
  };
  assert.equal(
    isModelSelectionDirty(
      independent,
      { ...independent, reasoning_control: { type: "effort", value: "medium" } },
      fallback,
    ),
    false,
  );
  assert.equal(
    isModelSelectionDirty(independent, { ...independent, model: "gpt-4.1" }, fallback),
    true,
  );
  assert.equal(
    isModelSelectionDirty(independent, { ...independent, profile_id: "p2" }, fallback),
    true,
  );
  assert.equal(
    isModelSelectionDirty(
      independent,
      { ...independent, reasoning_control: { type: "effort", value: "high" } },
      fallback,
    ),
    true,
  );
});

test("selectVisionModel picks the first model with verified image input and text output modalities", () => {
  const catalog = {
    models: ["", "text-only", "image-gen", "unverified-model", "vision-one", "vision-two"],
    model_details: {
      "text-only": { input_modalities: ["text"], output_modalities: ["text"] },
      "image-gen": { input_modalities: ["image"], output_modalities: ["image"] },
      "vision-one": { input_modalities: ["text", "image"], output_modalities: ["text"] },
      "vision-two": { input_modalities: ["image"], output_modalities: ["text"] },
    },
  };

  assert.equal(selectVisionModel(catalog.models, catalog.model_details), "vision-one");
  assert.equal(
    selectVisionModel(visionModels("openai", catalog), catalog.model_details),
    "vision-one",
  );
});

test("selectVisionModel does not auto-select unverified openai_compatible catalogs without modality metadata", () => {
  const unverifiedCatalog = {
    models: ["gpt-4o-mini", "llama-3.1-8b"],
    model_details: {},
  };

  assert.deepEqual(visionModels("openai_compatible", unverifiedCatalog), ["gpt-4o-mini", "llama-3.1-8b"]);
  assert.equal(
    selectVisionModel(visionModels("openai_compatible", unverifiedCatalog), unverifiedCatalog.model_details),
    undefined,
  );

  const partialMetadataCatalog = {
    models: ["missing-output", "missing-input"],
    model_details: {
      "missing-output": { input_modalities: ["image"] },
      "missing-input": { output_modalities: ["text"] },
    },
  };
  assert.equal(
    selectVisionModel(partialMetadataCatalog.models, partialMetadataCatalog.model_details),
    undefined,
  );

  const verifiedOpenAiCompatible = {
    models: ["text-first", "vl-verified"],
    model_details: {
      "text-first": { input_modalities: ["text"], output_modalities: ["text"] },
      "vl-verified": { input_modalities: ["text", "image"], output_modalities: ["text"] },
    },
  };
  assert.equal(
    selectVisionModel(visionModels("openai_compatible", verifiedOpenAiCompatible), verifiedOpenAiCompatible.model_details),
    "vl-verified",
  );
});
