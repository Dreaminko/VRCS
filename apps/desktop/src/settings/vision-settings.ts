import type { ApiModelCatalog, ApiModelDetails, ApiProfile } from "../providers/types";
import type { Settings, VisionSettings } from "./types";
import { DEFAULT_OCR_WRIST_SETTINGS } from "./vr-overlay-settings.ts";

export const DEFAULT_VISION_SETTINGS: VisionSettings = {
  enabled: false,
  vr_enabled: true,
  display_mode: "world",
  desktop_enabled: false,
  desktop_shortcut: "Ctrl+Alt+V",
  profile_id: null,
  model: "",
  thinking_enabled: false,
  answer_language: "zh-Hans",
  system_prompt: "Answer the user's question about the image concisely. Use the requested answer language. If the image does not provide enough information, say so. Do not invent details.",
  max_capture_seconds: 30,
  asr_finalize_timeout_ms: 10000,
  request_timeout_seconds: 60,
  max_output_tokens: 0,
  image_max_edge: 2048,
  image_max_bytes: 4194304,
  display_seconds: 30,
  wrist: { ...DEFAULT_OCR_WRIST_SETTINGS },
};

export const VISION_LIMITS = {
  max_capture_seconds: { min: 5, max: 120, step: 5 },
  asr_finalize_timeout_ms: { min: 1000, max: 120000, step: 1000 },
  request_timeout_seconds: { min: 10, max: 600, step: 10 },
  max_output_tokens: { min: 0, max: 32768, step: 2048 },
  display_seconds: { min: 5, max: 120, step: 5 },
} as const;

// Protocol support does not guarantee that the selected model accepts images.
export function supportsVision(profile: ApiProfile): boolean {
  return profile.enabled_capabilities.includes("image_understanding");
}

export function visionModels(provider: string | undefined, catalog: ApiModelCatalog): string[] {
  if (provider === "openai_compatible") return catalog.models;
  return catalog.models.filter((model) => {
    const details = catalog.model_details?.[model];
    return (!details?.input_modalities?.length || details.input_modalities.includes("image"))
      && (!details?.output_modalities?.length || details.output_modalities.includes("text"));
  });
}

export function selectVisionModel(
  models: readonly string[],
  modelDetails: Record<string, ApiModelDetails> = {},
): string | undefined {
  return models.find((model) => {
    if (!model.trim()) return false;
    const details = modelDetails[model];
    return Boolean(
      details?.input_modalities?.includes("image")
      && details?.output_modalities?.includes("text"),
    );
  });
}

export function patchVision(settings: Settings, patch: Partial<VisionSettings>): Settings {
  return { ...settings, vision: { ...settings.vision, ...patch } };
}
