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

export interface LocalModelIconInput {
  name?: string | null;
  architecture?: string | null;
  protocol?: string | null;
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

export function localModelIcon({
  name,
  architecture,
  protocol,
}: LocalModelIconInput): ProviderIconComponent | null {
  const normalizedProtocol = (protocol ?? "").trim().toLowerCase();
  const normalizedArch = (architecture ?? "").trim().toLowerCase();
  const normalizedName = (name ?? "").trim().toLowerCase();
  if (
    normalizedProtocol === "index_translate"
    || normalizedName.includes("index-translate")
    || normalizedName.includes("index_translate")
  ) {
    return BilibiliIndexMono;
  }
  if (normalizedArch.includes("qwen") || normalizedName.includes("qwen")) {
    return QwenColor;
  }
  if (normalizedArch.includes("deepseek") || normalizedName.includes("deepseek")) {
    return DeepSeekColor;
  }
  if (normalizedArch.includes("mimo") || normalizedName.includes("mimo")) {
    return XiaomiMiMoMono;
  }
  if (
    normalizedArch.includes("gpt-oss")
    || normalizedArch.includes("gpt_oss")
    || normalizedName.includes("gpt-oss")
    || normalizedName.includes("gpt_oss")
  ) {
    return OpenAIMono;
  }
  return null;
}

export function providerIconFallbackInitial(label: string): string {
  return label.trim().charAt(0).toUpperCase() || "?";
}
