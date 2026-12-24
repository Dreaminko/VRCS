import type {
  ApiCapability,
  ApiProfileView,
  ProviderCategory,
  ProviderDefinition,
  ProviderServiceDefinition,
} from "./types";

export const PROVIDER_CATEGORY_ORDER: readonly ProviderCategory[] = [
  "cloud_provider",
  "local_service",
  "custom_protocol",
];

export function providerDefinition(
  definitions: ProviderDefinition[],
  providerId: string,
): ProviderDefinition | undefined {
  return definitions.find((definition) => definition.id === providerId);
}

export function providerServicesWithCapability(
  definition: ProviderDefinition | undefined,
  capability: ApiCapability,
): ProviderServiceDefinition[] {
  return definition?.services.filter((service) => service.capabilities.includes(capability)) ?? [];
}

export function providerCapabilities(definition: ProviderDefinition | undefined): ApiCapability[] {
  return [...new Set(definition?.services.flatMap((service) => service.capabilities) ?? [])];
}

export function defaultEnabledCapabilities(definition: ProviderDefinition | undefined): ApiCapability[] {
  const available = providerCapabilities(definition);
  if (!definition) return [];
  if (definition.default_enabled_capabilities?.length) {
    return definition.default_enabled_capabilities.filter((capability) => available.includes(capability));
  }
  if (definition.id === "groq") {
    const preferred: ApiCapability[] = ["text_generation", "text_translation", "image_understanding", "speech_to_text"];
    return preferred.filter((capability) => available.includes(capability));
  }
  if (definition.category === "custom_protocol") {
    return available.filter((capability) => capability !== "speech_to_text");
  }
  return available;
}

export function profileEnabledCapabilities(profile: ApiProfileView): ApiCapability[] {
  return profile.enabled_capabilities;
}

export function profileSupportsCapability(
  profile: ApiProfileView,
  capability: ApiCapability,
): boolean {
  return (!profile.status || profile.status === "ready") && profile.enabled_capabilities.includes(capability);
}

export function groupedProviderOptions(
  definitions: ProviderDefinition[],
  categoryLabels: Record<ProviderCategory, string>,
) {
  return [...definitions]
    .sort((left, right) => {
      const category = PROVIDER_CATEGORY_ORDER.indexOf(left.category)
        - PROVIDER_CATEGORY_ORDER.indexOf(right.category);
      return category || left.display_name.localeCompare(right.display_name);
    })
    .map((definition) => ({
      value: definition.id,
      label: definition.display_name,
      group: categoryLabels[definition.category],
    }));
}

export function isAlibabaChinaMainland(provider?: string, region?: string): boolean {
  return region === "china_beijing"
    || region === "cn-beijing"
    || (provider === "alibaba_token_plan" && region !== "singapore");
}
