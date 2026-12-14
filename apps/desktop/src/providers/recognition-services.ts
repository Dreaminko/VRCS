import { profileSupportsCapability, providerDefinition, providerServicesWithCapability } from "./provider-catalog.ts";
import type {
  ApiProfileView,
  AsrSettings,
  ProviderDefinition,
  ProviderServiceDefinition,
  RecognitionSegmentation,
} from "./types";

export const MANAGED_QWEN_RECOGNITION_SOURCE = "managed_qwen";
export const ASR_LANGUAGE_CODES = [
  "zh", "en", "ja", "ko", "yue", "es", "fr", "de", "ru", "pt", "it", "th", "vi", "id",
] as const;
export const MAX_ASR_PREFERRED_LANGUAGES = 4;

const MANAGED_QWEN_MODEL_LABELS: Record<string, string> = {
  "qwen3-asr-0.6b-q8_0": "Qwen3-ASR 0.6B Q8_0",
  "qwen3-asr-1.7b-q8_0": "Qwen3-ASR 1.7B Q8_0",
};

export function managedQwenModelLabel(packageId: string): string {
  return Object.hasOwn(MANAGED_QWEN_MODEL_LABELS, packageId)
    ? MANAGED_QWEN_MODEL_LABELS[packageId]
    : packageId || "Qwen3-ASR";
}

export function recognitionSilenceMinimum(
  backend: string,
  service?: ProviderServiceDefinition,
): number {
  return service?.min_silence_seconds ?? (backend === "fun_asr_realtime" ? 0.2 : 0.1);
}

export function recognitionSegmentation(
  backend: string,
  service?: ProviderServiceDefinition,
): RecognitionSegmentation {
  if (service?.recognition_segmentation) return service.recognition_segmentation;
  if (backend === "fun_asr_realtime") return "server_vad";
  if (service?.is_live_translation ?? Boolean(liveTranslationServiceName(backend))) return "continuous";
  return "local_vad";
}

export function recognitionProfiles(profiles: ApiProfileView[]): ApiProfileView[] {
  return profiles.filter((profile) => profileSupportsCapability(profile, "speech_to_text"));
}

export function recognitionServicesForProfile(
  profile: ApiProfileView | undefined,
  definitions: ProviderDefinition[],
): ProviderServiceDefinition[] {
  if (!profile) return [];
  return providerServicesWithCapability(
    providerDefinition(definitions, profile.provider),
    "speech_to_text",
  );
}

export function recognitionSourceValue(asr: AsrSettings): string {
  if (asr.backend === "qwen_local_managed") return MANAGED_QWEN_RECOGNITION_SOURCE;
  return asr.active_profile_id ?? "";
}

export function selectRecognitionProfile(
  asr: AsrSettings,
  source: string,
  profiles: ApiProfileView[],
  definitions: ProviderDefinition[],
): AsrSettings {
  if (source === MANAGED_QWEN_RECOGNITION_SOURCE) {
    return { ...asr, backend: "qwen_local_managed", active_profile_id: null };
  }

  const profile = recognitionProfiles(profiles).find((item) => item.id === source);
  const services = recognitionServicesForProfile(profile, definitions);
  if (!profile || services.length === 0) return asr;
  const service = services.find((item) => item.id === asr.backend)
    ?? (liveTranslationServiceName(asr.backend)
      ? services.find((item) => item.is_live_translation ?? Boolean(liveTranslationServiceName(item.id)))
      : undefined)
    ?? services[0];
  return selectRecognitionService(
    { ...asr, active_profile_id: profile.id },
    service,
  );
}

export function selectRecognitionService(
  asr: AsrSettings,
  service: ProviderServiceDefinition,
): AsrSettings {
  const current = asr.service_settings[service.id];
  const model = current?.model || service.models[0] || "";
  return {
    ...asr,
    backend: service.id,
    service_settings: {
      ...asr.service_settings,
      [service.id]: {
        model,
        context: current?.context ?? "",
      },
    },
  };
}

export function updateRecognitionServiceSettings(
  asr: AsrSettings,
  serviceId: string,
  update: Partial<{ model: string; context: string }>,
): AsrSettings {
  const current = asr.service_settings[serviceId] ?? { model: "", context: "" };
  return {
    ...asr,
    service_settings: {
      ...asr.service_settings,
      [serviceId]: { ...current, ...update },
    },
  };
}

export function currentRecognitionProfile(
  asr: AsrSettings,
  profiles: ApiProfileView[],
): ApiProfileView | undefined {
  return profiles.find((profile) => profile.id === asr.active_profile_id);
}

export function currentRecognitionService(
  asr: AsrSettings,
  profile: ApiProfileView | undefined,
  definitions: ProviderDefinition[],
): ProviderServiceDefinition | undefined {
  return recognitionServicesForProfile(profile, definitions)
    .find((service) => service.id === asr.backend);
}

export function recognitionEngineLabel(
  asr: AsrSettings,
  profiles: ApiProfileView[],
  definitions: ProviderDefinition[],
): string {
  if (asr.backend === "qwen_local_managed") return managedQwenModelLabel(asr.managed_qwen.package_id);
  const profile = currentRecognitionProfile(asr, profiles);
  return currentRecognitionService(asr, profile, definitions)?.display_name || asr.backend;
}

export function liveTranslationServiceName(serviceId: string | undefined): string | undefined {
  if (serviceId === "qwen_live_translate") return "Qwen Live Translate";
  if (serviceId === "gemini_live_translate") return "Gemini Live Translate";
  if (serviceId === "openai_realtime_translate") return "OpenAI Realtime Translation";
  return undefined;
}
