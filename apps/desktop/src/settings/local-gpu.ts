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
}

export const FOLLOW_GLOBAL_GPU_VALUE = "__global__";

const EMPTY_INVENTORY: GpuInventory = { vulkan: [], directml: [] };

let cachedInventory: GpuInventory | null = null;
let inflightInventory: Promise<GpuInventory> | null = null;

export const localGpuApi = {
  list: (refresh = false): Promise<GpuInventory> => request<GpuInventory>(
    refresh ? "/api/local-models/gpus?refresh=true" : "/api/local-models/gpus",
  ),
};

export function loadLocalGpuInventory(refresh = false): Promise<GpuInventory> {
  if (!refresh && cachedInventory) return Promise.resolve(cachedInventory);
  if (!refresh && inflightInventory) return inflightInventory;
  const promise = localGpuApi.list(refresh)
    .then((next) => {
      cachedInventory = next;
      return next;
    })
    .finally(() => {
      if (inflightInventory === promise) inflightInventory = null;
    });
  inflightInventory = promise;
  return promise;
}

export function useLocalGpuInventory() {
  const [inventory, setInventory] = useState<GpuInventory>(cachedInventory ?? EMPTY_INVENTORY);
  const [loading, setLoading] = useState(cachedInventory === null);

  const refresh = useCallback(async (force = true) => {
    setLoading(true);
    try {
      const next = await loadLocalGpuInventory(force);
      setInventory(next);
    } catch {
      // Non-fatal: dropdown still offers auto selection.
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    let active = true;
    void loadLocalGpuInventory(false)
      .then((next) => {
        if (active) setInventory(next);
      })
      .catch(() => undefined)
      .finally(() => {
        if (active) setLoading(false);
      });
    return () => {
      active = false;
    };
  }, []);

  return { inventory, loading, refresh };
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
