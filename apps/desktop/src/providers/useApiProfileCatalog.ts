import { useEffect } from "react";

import { createExternalStore, useStoreValue } from "../shared/external-store";
import { providersApi } from "./api";
import type { ApiProfileView, ProviderDefinition } from "./types";

interface ApiProfileCatalog {
  profiles: ApiProfileView[];
  providerDefinitions: ProviderDefinition[];
  loading: boolean;
  error: unknown;
}

const catalogStore = createExternalStore<ApiProfileCatalog>({
  profiles: [],
  providerDefinitions: [],
  loading: true,
  error: null,
});
let loaded = false;
let requestVersion = 0;
let pending: Promise<void> | undefined;
let definitions: Promise<ProviderDefinition[]> | undefined;

function publish(patch: Partial<ApiProfileCatalog>) {
  catalogStore.update((current) => ({ ...current, ...patch }));
}

export function refreshApiProfileCatalog(force = false): Promise<void> {
  if (!force && pending) return pending;
  const catalog = catalogStore.get();
  const hasCredentialError = catalog.profiles.some((profile) => profile.status === "credential_error");
  if (!force && loaded && !catalog.error && !hasCredentialError) return Promise.resolve();
  const version = ++requestVersion;
  definitions ??= providersApi.providers().then((response) => response.providers).catch((reason) => {
    definitions = undefined;
    throw reason;
  });
  publish({ loading: !loaded, error: null });
  pending = Promise.all([providersApi.apiProfiles(), definitions]).then(
    ([response, providerDefinitions]) => {
      if (version !== requestVersion) return;
      loaded = true;
      publish({ profiles: response.profiles, providerDefinitions, loading: false, error: null });
    },
    (error: unknown) => {
      if (version === requestVersion) publish({ loading: false, error });
      throw error;
    },
  ).finally(() => {
    if (version === requestVersion) pending = undefined;
  });
  return pending;
}

export function useApiProfileCatalog(enabled = true): ApiProfileCatalog {
  const snapshot = useStoreValue(catalogStore);
  useEffect(() => {
    if (enabled) void refreshApiProfileCatalog().catch(() => undefined);
  }, [enabled]);
  return snapshot;
}
