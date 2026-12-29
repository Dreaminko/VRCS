import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { providersApi } from "../../providers/api";
import { localizedError } from "../../shared/app-utils";
import type { ApiProfileView, ApiModelCatalog } from "../../providers/types";

const EMPTY_CATALOG: ApiModelCatalog = { models: [], model_details: {} };
const EMPTY_SCOPED_CATALOG = { scope: "", value: EMPTY_CATALOG };

interface SharedProfileCatalogEntry {
  profileId: string;
  value: ApiModelCatalog | null;
  error: unknown;
  loading: boolean;
  version: number;
  pending: Promise<ApiModelCatalog> | null;
  listeners: Set<() => void>;
}

const sharedProfileCatalogs = new Map<string, SharedProfileCatalogEntry>();

export function getActiveSharedProfileCatalogCount(): number {
  return sharedProfileCatalogs.size;
}

export function profileModelCatalogScope(
  profile: ApiProfileView | undefined,
  enabled: boolean,
): string {
  if (!enabled || !profile) return "";
  const { usages: _usages, side_effects: _sideEffects, ...identity } = profile;
  return JSON.stringify(identity);
}

function notifySharedListeners(entry: SharedProfileCatalogEntry) {
  for (const listener of entry.listeners) {
    listener();
  }
}

function fetchSharedProfileCatalog(
  scope: string,
  entry: SharedProfileCatalogEntry,
  force: boolean,
): Promise<ApiModelCatalog> {
  if (!force && entry.pending) return entry.pending;
  if (!force && entry.value !== null && entry.error === null) {
    return Promise.resolve(entry.value);
  }
  const version = ++entry.version;
  entry.loading = true;
  entry.error = null;
  notifySharedListeners(entry);
  const requestPromise = providersApi.apiProfileModels(entry.profileId, { refresh: force }).then(
    (value) => {
      if (sharedProfileCatalogs.get(scope) === entry && entry.version === version) {
        entry.value = value;
        entry.error = null;
        entry.loading = false;
        notifySharedListeners(entry);
      }
      return value;
    },
    (reason: unknown) => {
      if (sharedProfileCatalogs.get(scope) === entry && entry.version === version) {
        entry.value = EMPTY_CATALOG;
        entry.error = reason;
        entry.loading = false;
        notifySharedListeners(entry);
      }
      throw reason;
    },
  ).finally(() => {
    if (entry.pending === requestPromise) {
      entry.pending = null;
      if (entry.listeners.size === 0 && sharedProfileCatalogs.get(scope) === entry) {
        sharedProfileCatalogs.delete(scope);
      }
    }
  });
  entry.pending = requestPromise;
  return requestPromise;
}

export function useProfileModels(
  profile: ApiProfileView | undefined,
  enabled: boolean,
  loadModels = providersApi.apiProfileModels,
) {
  const { t } = useTranslation();
  const scope = profileModelCatalogScope(profile, enabled);
  const useSharedCache = loadModels === providersApi.apiProfileModels;
  const [catalog, setCatalog] = useState(EMPTY_SCOPED_CATALOG);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState("");
  const [, setSharedTick] = useState(0);
  const request = useRef(0);

  const load = useCallback(async (profileId: string) => {
    return loadModels(profileId);
  }, [loadModels]);

  const refresh = useCallback(async (force = true) => {
    if (!profile || !enabled || !scope) {
      setLoading(false);
      return;
    }
    if (useSharedCache) {
      let entry = sharedProfileCatalogs.get(scope);
      if (!entry) {
        entry = {
          profileId: profile.id,
          value: null,
          error: null,
          loading: false,
          version: 0,
          pending: null,
          listeners: new Set(),
        };
        sharedProfileCatalogs.set(scope, entry);
      }
      await fetchSharedProfileCatalog(scope, entry, force).catch(() => undefined);
      return;
    }
    const currentRequest = ++request.current;
    setLoading(true);
    setError("");
    try {
      const value = await loadModels(profile.id, { refresh: force });
      if (currentRequest === request.current) {
        setCatalog({ scope, value });
      }
    } catch (reason) {
      if (currentRequest === request.current) {
        setCatalog({ scope, value: EMPTY_CATALOG });
        setError(localizedError(reason, t, "errors.apiProfiles.models"));
      }
    } finally {
      if (currentRequest === request.current) setLoading(false);
    }
  }, [enabled, loadModels, profile, scope, t, useSharedCache]);

  useEffect(() => {
    if (!enabled || !scope || !profile) {
      setLoading(false);
      setError("");
      setCatalog((current) => (current.scope === "" ? current : EMPTY_SCOPED_CATALOG));
      return;
    }
    if (useSharedCache) {
      let entry = sharedProfileCatalogs.get(scope);
      if (!entry) {
        entry = {
          profileId: profile.id,
          value: null,
          error: null,
          loading: false,
          version: 0,
          pending: null,
          listeners: new Set(),
        };
        sharedProfileCatalogs.set(scope, entry);
      }
      const onChange = () => setSharedTick((tick) => tick + 1);
      entry.listeners.add(onChange);
      if (entry.value === null && !entry.pending) {
        void fetchSharedProfileCatalog(scope, entry, false).catch(() => undefined);
      } else {
        onChange();
      }
      return () => {
        entry.listeners.delete(onChange);
        if (entry.listeners.size === 0 && !entry.pending && sharedProfileCatalogs.get(scope) === entry) {
          sharedProfileCatalogs.delete(scope);
        }
      };
    }
    if (catalog.scope !== scope) void refresh(false);
    return () => { request.current += 1; };
  }, [catalog.scope, enabled, profile, refresh, scope, useSharedCache]);

  if (useSharedCache) {
    const entry = scope ? sharedProfileCatalogs.get(scope) : undefined;
    const value = entry?.value ?? EMPTY_CATALOG;
    const scopePending = enabled && Boolean(profile) && (!entry || (entry.value === null && entry.error === null));
    return {
      models: value.models,
      modelDetails: value.model_details ?? {},
      loading: Boolean(scopePending || entry?.loading),
      error: !scopePending && enabled && entry?.error
        ? localizedError(entry.error, t, "errors.apiProfiles.models")
        : "",
      refresh,
      load,
    };
  }

  const value = catalog.scope === scope ? catalog.value : EMPTY_CATALOG;
  const scopePending = enabled && Boolean(profile) && catalog.scope !== scope;
  return {
    models: value.models,
    modelDetails: value.model_details ?? {},
    loading: scopePending || loading,
    error: scopePending || !enabled ? "" : error,
    refresh,
    load,
  };
}
