import assert from "node:assert/strict";
import test from "node:test";
import {
  AlibabaCloudColor,
  BilibiliIndexMono,
  DeepLColor,
  DeepSeekColor,
  GeminiColor,
  GroqMono,
  LmStudioMono,
  MicrosoftColor,
  OllamaMono,
  OpenAIMono,
  OpenRouterColor,
  QwenColor,
  XiaomiMiMoMono,
} from "../src/providers/provider-icon-marks.ts";

import {
  localModelIcon,
  providerIcon,
  providerIconFallbackInitial,
} from "../src/providers/provider-icon.ts";

const providerIcons = [
  ["openai", OpenAIMono],
  ["gemini", GeminiColor],
  ["groq", GroqMono],
  ["deepseek", DeepSeekColor],
  ["mimo", XiaomiMiMoMono],
  ["index_translate", BilibiliIndexMono],
  ["openrouter", OpenRouterColor],
  ["alibaba_cloud", AlibabaCloudColor],
  ["alibaba_token_plan", AlibabaCloudColor],
  ["qwen_ai", QwenColor],
  ["qwen_cloud", QwenColor],
  ["qwen_local", QwenColor],
  ["lm_studio", LmStudioMono],
  ["ollama", OllamaMono],
  ["deepl", DeepLColor],
  ["microsoft_translator", MicrosoftColor],
] as const;

test("catalog providers resolve to their local SVG icon mark", () => {
  for (const [provider, icon] of providerIcons) {
    assert.equal(providerIcon({ provider }), icon, provider);
  }
});

test("providers without a brand mark use the initial fallback", () => {
  for (const provider of ["openai_compatible", "custom", ""]) {
    assert.equal(providerIcon({ provider }), null, provider);
  }
});

test("local model icons resolve known model families and return null otherwise", () => {
  assert.equal(localModelIcon({ architecture: "qwen3" }), QwenColor);
  assert.equal(localModelIcon({ name: "Qwen3-VL-4B-Instruct" }), QwenColor);
  assert.equal(localModelIcon({ name: "DeepSeek-R1-Distill" }), DeepSeekColor);
  assert.equal(localModelIcon({ protocol: "index_translate" }), BilibiliIndexMono);
  assert.equal(localModelIcon({ name: "Index-Translate-1.5B" }), BilibiliIndexMono);
  assert.equal(localModelIcon({ name: "Xiaomi-MiMo-7B" }), XiaomiMiMoMono);
  assert.equal(localModelIcon({ architecture: "gpt-oss" }), OpenAIMono);
  assert.equal(localModelIcon({ name: "gpt_oss_20b" }), OpenAIMono);
  assert.equal(localModelIcon({ name: "PLaMo 3 Translate 0.8B", protocol: "plamo_pfml3" }), null);
  assert.equal(localModelIcon({ name: "Llama-3.2-3B", architecture: "llama" }), null);
  assert.equal(localModelIcon({ name: "Gemma-3-4B", architecture: "gemma3" }), null);
  assert.equal(localModelIcon({}), null);
});

test("providerIconFallbackInitial extracts uppercased first character or ?", () => {
  assert.equal(providerIconFallbackInitial("custom"), "C");
  assert.equal(providerIconFallbackInitial("  openAI  "), "O");
  assert.equal(providerIconFallbackInitial(""), "?");
  assert.equal(providerIconFallbackInitial("   "), "?");
});
