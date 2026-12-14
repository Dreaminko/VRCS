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
  type ProviderIconComponent,
  QwenColor,
  XiaomiMiMoMono,
} from "./provider-icon-marks.ts";

export interface ProviderIconInput {
  provider: string;
}

// Color marks carry the official brand palette. Mono marks inherit currentColor.
const PROVIDER_ICONS: Record<string, ProviderIconComponent> = {
  openai: OpenAIMono,
  gemini: GeminiColor,
  groq: GroqMono,
  deepseek: DeepSeekColor,
  mimo: XiaomiMiMoMono,
  index_translate: BilibiliIndexMono,
  openrouter: OpenRouterColor,
  alibaba_cloud: AlibabaCloudColor,
  alibaba_token_plan: AlibabaCloudColor,
  qwen_ai: QwenColor,
  qwen_cloud: QwenColor,
  qwen_local: QwenColor,
  lm_studio: LmStudioMono,
  ollama: OllamaMono,
  deepl: DeepLColor,
  microsoft_translator: MicrosoftColor,
};

export function providerIcon({ provider }: ProviderIconInput): ProviderIconComponent | null {
  return PROVIDER_ICONS[provider] ?? null;
}
