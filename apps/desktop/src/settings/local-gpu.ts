import { useCallback, useEffect, useState } from "react";
import type { TFunction } from "i18next";

import { request } from "../core-client/transport";
import type { DropdownOption } from "../shared/ui/DropdownField";

export type GpuKind = "integrated" | "discrete" | "other";

export interface GpuDevice {
  id: string;
  backend: "vulkan" | "metal" | "directml";
  index: number;
  name: string;
  kind: GpuKind;
  vram_total_mib: number | null;
  vram_free_mib: number | null;
  raw_label: string;
}

export interface GpuInventory {
  vulkan: GpuDevice[];
  directml: GpuDevice[];
  vulkan_probed?: boolean;
}

export const FOLLOW_GLOBAL_GPU_VALUE = "__global__";

const EMPTY_INVENTORY: GpuInventory = { vulkan: [], directml: [], vulkan_probed: false };

interface LocalGpuStoreState {
  inventory: GpuInventory;
  loading: boolean;
}

let storeState: LocalGpuStoreState = { inventory: EMPTY_INVENTORY, loading: true };
let cachedInventory: GpuInventory | null = null;
let inflightInventory: Promise<GpuInventory> | null = null;
let requestVersion = 0;
let lastRuntimeAvailable: boolean | null = null;
const storeListeners = new Set<(state: LocalGpuStoreState) => void>();

function publishState(patch: Partial<LocalGpuStoreState>) {
  storeState = { ...storeState, ...patch };
  for (const listener of storeListeners) listener(storeState);
}

function isInventoryProbed(inventory: GpuInventory | null): boolean {
  if (!inventory) return false;
  return inventory.vulkan_probed ?? inventory.vulkan.length > 0;
}

export function resetLocalGpuInventory(): void {
  requestVersion += 1;
  cachedInventory = null;
  inflightInventory = null;
  lastRuntimeAvailable = null;
  publishState({ inventory: EMPTY_INVENTORY, loading: true });
}

export const localGpuApi = {
  list: (refresh = false): Promise<GpuInventory> => request<GpuInventory>(
    refresh ? "/api/local-models/gpus?refresh=true" : "/api/local-models/gpus",
  ),
};

export function loadLocalGpuInventory(refresh = false): Promise<GpuInventory> {
  if (!refresh && isInventoryProbed(cachedInventory)) {
    return Promise.resolve(cachedInventory!);
  }
  if (!refresh && inflightInventory) return inflightInventory;
  const version = ++requestVersion;
  publishState({ loading: true });
  const promise = localGpuApi.list(refresh)
    .then((next) => {
      if (version === requestVersion) {
        const merged = !isInventoryProbed(next) && cachedInventory && cachedInventory.vulkan.length > 0
          ? { ...next, vulkan: cachedInventory.vulkan, vulkan_probed: true }
          : next;
        cachedInventory = merged;
        publishState({ inventory: merged, loading: false });
        return merged;
      }
      return inflightInventory ?? Promise.resolve(cachedInventory ?? next);
    })
    .catch((error) => {
      if (version === requestVersion) {
        publishState({ loading: false });
      }
      throw error;
    })
    .finally(() => {
      if (version === requestVersion && inflightInventory === promise) {
        inflightInventory = null;
      }
    });
  inflightInventory = promise;
  return promise;
}

export function notifyLocalRuntimeAvailable(available: boolean): void {
  const transitionedToAvailable = lastRuntimeAvailable === false && available;
  lastRuntimeAvailable = available;
  if (available && (transitionedToAvailable || (cachedInventory !== null && !isInventoryProbed(cachedInventory)))) {
    void loadLocalGpuInventory(true).catch(() => undefined);
  }
}

export function useLocalGpuInventory() {
  const [state, setState] = useState<LocalGpuStoreState>(storeState);

  const refresh = useCallback(async (force = true) => {
    try {
      await loadLocalGpuInventory(force);
    } catch {
      // Non-fatal: dropdown still offers auto selection.
    }
  }, []);

  useEffect(() => {
    storeListeners.add(setState);
    setState(storeState);
    void loadLocalGpuInventory(false).catch(() => undefined);
    return () => {
      storeListeners.delete(setState);
    };
  }, []);

  return { inventory: state.inventory, loading: state.loading, refresh };
}

function formatMib(mib: number | null): string | null {
  if (!mib || mib <= 0) return null;
  return mib >= 1024 ? `${(mib / 1024).toFixed(1)} GB` : `${mib} MB`;
}

export function buildGpuSelectOptions(
  devices: GpuDevice[],
  t: TFunction,
  options?: {
    includeFollowGlobal?: boolean;
    globalPreference?: string;
    currentValue?: string | null;
  },
): DropdownOption[] {
  const result: DropdownOption[] = [];

  if (options?.includeFollowGlobal) {
    result.push({
      value: FOLLOW_GLOBAL_GPU_VALUE,
      label: t("settings.localGpu.followGlobal"),
      description: options.globalPreference
        ? formatGpuPreferenceLabel(options.globalPreference, t)
        : undefined,
    });
  }

  result.push({
    value: "auto",
    label: t("settings.localGpu.options.auto"),
  });

  const seenValues = new Set<string>();
  for (const device of devices) {
    const value = `gpu:${device.name}`;
    if (seenValues.has(value)) continue;
    seenValues.add(value);
    const kindLabel = t(`settings.localGpu.kinds.${device.kind}`);
    const vram = formatMib(device.vram_total_mib);
    result.push({
      value,
      label: device.name,
      description: vram ? `${kindLabel} · ${vram}` : kindLabel,
    });
  }

  const current = options?.currentValue;
  if (
    current
    && current !== FOLLOW_GLOBAL_GPU_VALUE
    && current !== "auto"
    && !seenValues.has(current)
  ) {
    const name = current.startsWith("gpu:") ? current.slice(4) : current;
    result.push({
      value: current,
      label: `${name} · ${t("common.unavailable")}`,
    });
  }

  return result;
}

export function formatGpuPreferenceLabel(
  preference: string,
  t: TFunction,
): string {
  if (preference === "auto") return t("settings.localGpu.options.auto");
  return preference.startsWith("gpu:") ? preference.slice(4) : preference;
}

export function localGpuBackendLabel(devices: GpuDevice[], preferMetal = false): string {
  const isMetal = devices.some((device) => device.backend === "metal")
    || (devices.length === 0 && preferMetal);
  return isMetal ? "GPU (Metal)" : "GPU (Vulkan)";
}
