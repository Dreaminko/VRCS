import assert from "node:assert/strict";
import test from "node:test";

import {
  selectTranslationModel,
  switchTranslationBackend,
  switchTranslationProfile,
  translationModels,
  updateTranslationModel,
} from "../src/translation/translation-model-selection.ts";
import type { ApiProfileView } from "../src/providers/types.ts";
import type { TranslationTargetSettings } from "../src/settings/types.ts";

test("OpenRouter prefers non-reasoning translations and preserves saved selections", () => {
  const models = ["openai/gpt-5-mini", "google/gemini-2.5-flash", "openai/gpt-4o-mini"];
  assert.equal(selectTranslationModel("openrouter", models, ""), "openai/gpt-4o-mini");
  assert.equal(selectTranslationModel("openrouter", models, "openai/gpt-5-mini"), "openai/gpt-5-mini");
});

test("MiMo prefers Flash then Pro and excludes speech models", () => {
  const models = ["mimo-v2.5-asr", "mimo-v2.5-tts", "mimo-v2.6-pro-ultraspeed", "mimo-v2.6-pro", "mimo-v2.6-flash"];
  assert.equal(selectTranslationModel("mimo", models, ""), "mimo-v2.6-flash");
  assert.equal(selectTranslationModel("mimo", models.slice(0, -1), ""), "mimo-v2.6-pro");
  assert.equal(selectTranslationModel("mimo", models, "mimo-v2.6-pro"), "mimo-v2.6-pro");
  assert.equal(selectTranslationModel("mimo", ["mimo-v2.5-asr", "mimo-v2.5-tts"], ""), undefined);
});

test("Index-Translate prefers 35B flagship and skips audio-only models", () => {
  const models = ["Index-Echo-S2TT-2B", "Index-Translate-2B", "Index-Translate-9B", "Index-Translate-35B-A3B"];
  const details = {
    "Index-Echo-S2TT-2B": { input_modalities: ["audio"], output_modalities: ["text"] },
    "Index-Translate-2B": { input_modalities: ["text"], output_modalities: ["text"] },
    "Index-Translate-9B": { input_modalities: ["text"], output_modalities: ["text"] },
    "Index-Translate-35B-A3B": { input_modalities: ["text", "image"], output_modalities: ["text"] },
  };
  assert.equal(selectTranslationModel("index_translate", models, "", details), "Index-Translate-35B-A3B");
  assert.equal(selectTranslationModel("index_translate", ["Index-Echo-S2TT-2B"], "", details), undefined);
});

test("explicit text modalities override name heuristics and exclude audio-only inputs", () => {
  assert.equal(selectTranslationModel("openai", ["whisper", "image-chat"], "", {
    whisper: { input_modalities: ["audio"], output_modalities: ["text"] },
    "image-chat": { input_modalities: ["text", "image"], output_modalities: ["text"] },
  }), "image-chat");
});

function profile(provider: string, supportsModelListing = true): ApiProfileView {
  return {
    id: provider,
    name: provider,
    provider,
    enabled_capabilities: ["text_generation", "text_translation"],
    provider_display_name: provider,
    active: false,
    translation_active: true,
    credential: {
      configured: true,
      stored_configured: true,
      environment_override: false,
      storage_available: true,
      reason_code: null,
      source: "credential_manager",
    },
    capabilities: {
      supports_streaming: true,
      supports_model_listing: supportsModelListing,
      requires_api_key: true,
      is_local: false,
      supports_context: true,
      supports_translation: true,
      supports_asr: false,
      supports_text_generation: true,
      supports_image_understanding: false,
      supports_custom_translation_language: true,
      supported_languages: [],
    },
    support_levels: { asr: null, translation: "native" },
  };
}

test("profile switching reuses a valid model and otherwise prefers the provider default", () => {
  assert.equal(
    selectTranslationModel("deepseek", ["deepseek-v4-pro", "deepseek-v4-flash"], "deepseek-v4-pro"),
    "deepseek-v4-pro",
  );
  assert.equal(
    selectTranslationModel("deepseek", ["deepseek-v4-pro", "deepseek-v4-flash"], "gpt-5-mini"),
    "deepseek-v4-flash",
  );
});

test("automatic selection skips obvious non-text models", () => {
  assert.equal(
    selectTranslationModel(
      "openai",
      ["text-embedding-3-small", "gpt-5-mini", "gpt-4.1-mini"],
      "text-embedding-3-small",
    ),
    "gpt-4.1-mini",
  );
  assert.equal(
    selectTranslationModel("groq", ["whisper-large-v3", "openai/gpt-oss-120b"], ""),
    "openai/gpt-oss-120b",
  );
  assert.equal(
    selectTranslationModel("gemini", ["text-embedding-004", "gemini-2.5-flash"], ""),
    "gemini-2.5-flash",
  );
  assert.equal(
    selectTranslationModel("alibaba_cloud", ["text-embedding-v4", "qwen3.8-max"], ""),
    "qwen3.8-max",
  );
  assert.equal(
    selectTranslationModel(
      "alibaba_token_plan",
      ["qwen-audio-3.0-asr-flash", "qwen3.7-plus", "qwen3.6-flash"],
      "",
    ),
    "qwen3.6-flash",
  );
});

test("switching away and back restores each profile's last model after saving", () => {
  const original: TranslationTargetSettings = {
    target_language: "ja", profile_id: "deepseek", model: "deepseek-v4-pro", thinking_enabled: false,
  };
  let target = switchTranslationProfile(original, profile("openai"), ["gpt-4.1-mini", "gpt-5-mini"]);
  assert.equal(target.model, "gpt-4.1-mini");
  target = updateTranslationModel(target, "gpt-5-mini");
  target = JSON.parse(JSON.stringify(target));
  target = switchTranslationProfile(target, profile("deepseek"), ["deepseek-v4-flash", "deepseek-v4-pro"]);
  assert.equal(target.model, "deepseek-v4-pro");
  target = switchTranslationProfile(target, profile("openai"), ["gpt-4.1-mini", "gpt-5-mini"]);
  assert.equal(target.model, "gpt-5-mini");
  assert.equal(original.model, "deepseek-v4-pro");
  assert.equal(original.model_by_profile, undefined);
});

test("switching to local translation remembers the active API model", () => {
  const original: TranslationTargetSettings = {
    target_language: "ja",
    backend: "api",
    profile_id: "openai",
    model: "gpt-5-mini",
    thinking_enabled: false,
  };
  const local = switchTranslationBackend(original, "plamo_local");
  const api = switchTranslationBackend(local, "api");
  const restored = switchTranslationProfile(api, profile("openai"));

  assert.equal(local.profile_id, null);
  assert.equal(restored.profile_id, "openai");
  assert.equal(restored.model, "gpt-5-mini");
});

test("local catalogs exclude embedding models and empty model names", () => {
  const models = [" ", "nomic-embed-text", "canopylabs/orpheus-v1", "qwen3:8b"];
  assert.deepEqual(translationModels(models), ["qwen3:8b"]);
  assert.equal(selectTranslationModel("ollama", models, "gpt-5-mini"), "qwen3:8b");
});

test("new compatible profiles use their own catalog or wait for a model selection", () => {
  const target: TranslationTargetSettings = {
    target_language: "en", profile_id: "openai", model: "gpt-5-mini", thinking_enabled: false,
  };
  for (const provider of ["openai_compatible", "ollama", "lm_studio"]) {
    assert.equal(switchTranslationProfile(target, profile(provider)).model, "", provider);
    assert.equal(switchTranslationProfile(target, profile(provider), ["qwen3:8b"]).model, "qwen3:8b", provider);
  }
});

test("manual models survive unavailable catalogs and profiles of the same provider stay separate", () => {
  const first = { ...profile("openai_compatible"), id: "custom-one" };
  const second = { ...first, id: "custom-two" };
  let target: TranslationTargetSettings = {
    target_language: "en", profile_id: first.id, model: "manual-one", thinking_enabled: false,
  };
  target = switchTranslationProfile(target, second);
  target = updateTranslationModel(target, "manual-two");
  target = switchTranslationProfile(target, first);
  assert.equal(target.model, "manual-one");
  target = switchTranslationProfile(target, second);
  assert.equal(target.model, "manual-two");
});

test("translation routes keep independent model choices for the same profile", () => {
  const first: TranslationTargetSettings = {
    target_language: "en", profile_id: "deepseek", model: "deepseek-v4-pro", thinking_enabled: false,
  };
  const second = { ...first, model: "deepseek-v4-flash" };
  const next = profile("openai");
  const firstAway = switchTranslationProfile(first, next, ["gpt-5-mini"]);
  const secondAway = switchTranslationProfile(second, next, ["gpt-5-mini"]);
  assert.equal(switchTranslationProfile(firstAway, profile("deepseek")).model, "deepseek-v4-pro");
  assert.equal(switchTranslationProfile(secondAway, profile("deepseek")).model, "deepseek-v4-flash");
});
