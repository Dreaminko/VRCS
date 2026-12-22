import type {
  ApiCapability,
  ApiProfile,
  ApiProfileView,
  ProviderCategory,
  ProviderConnectionField,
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

export function connectionFieldValue(
  profile: ApiProfile,
  field: ProviderConnectionField,
): string | number | boolean {
  const value = profile[field.id];
  if (typeof value === "string" || typeof value === "number" || typeof value === "boolean") {
    return value;
  }
  return field.default ?? "";
}

export function providerDetail(profile: ApiProfile, definition: ProviderDefinition | undefined): string {
  const parts: string[] = [];
  if (definition?.connection.base_url.mode === "editable" && profile.base_url) parts.push(profile.base_url);
  for (const field of definition?.connection.fields ?? []) {
    const value = connectionFieldValue(profile, field);
    if (value === "" || value === false) continue;
    const option = field.options?.find((item) => item.value === String(value));
    parts.push(option?.label ?? String(value));
  }
  return parts.join(" · ");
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
