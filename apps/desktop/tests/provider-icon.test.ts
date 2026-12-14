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

import { providerIcon } from "../src/providers/provider-icon.ts";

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
