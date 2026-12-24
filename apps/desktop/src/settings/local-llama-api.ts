import { useEffect, useSyncExternalStore } from "react";

import { request } from "../core-client/transport";
import type { ApiCapability, ApiProfileView, QwenRuntimeStatus } from "../providers/types";

export const MANAGED_LLAMA_PROFILE_ID = "managed_llama_local";

export function isLocalLlamaProfile(
  profile: Pick<ApiProfileView, "id" | "provider"> | undefined,
): boolean {
  return Boolean(
    profile && (
      profile.provider === "llama_local"
      || profile.id === MANAGED_LLAMA_PROFILE_ID
    ),
  );
}

export type LocalTranslationProtocol =
  | "standard_chat"
  | "plamo_pfml3"
  | "translategemma"
  | "index_translate"
  | "hunyuan_mt";

export type LocalTranslationProtocolSetting = "auto" | LocalTranslationProtocol;

export function isDedicatedTranslationProtocol(
  protocol: LocalTranslationProtocol | null | undefined,
): boolean {
  return Boolean(protocol && protocol !== "standard_chat");
}

export interface GgufMetadata {
  name: string | null;
  architecture: string | null;
  file_type: number | null;
  quantization: string | null;
  context_length: number | null;
  has_chat_template: boolean;
  detected_translation_protocol?: LocalTranslationProtocol | null;
  split_no: number | null;
  split_count: number | null;
  is_mmproj: boolean;
}

export interface GgufInspection {
  model_path: string;
  mmproj_path: string | null;
  display_name: string;
  total_bytes: number;
  shard_files: string[];
  metadata: GgufMetadata;
  mmproj_metadata: GgufMetadata | null;
  recommended_ctx_size: number;
  estimated_memory_bytes: number;
}

export interface LocalLlamaOptions {
  device: "auto" | "gpu" | "cpu";
  gpu_device?: string | null;
  gpu_layers: number;
  ctx_size: number;
  parallel: number;
  threads: number | null;
  jinja: boolean;
  reasoning_format: "auto" | "deepseek" | "none";
  request_timeout_ms: number;
  idle_unload_seconds: number;
  translation_protocol?: LocalTranslationProtocolSetting;
}

export interface CustomLocalModelView {
  id: string;
  name: string;
  model_path: string;
  shard_files: string[];
  mmproj_path?: string | null;
  total_bytes: number;
  metadata: GgufMetadata;
  capabilities: ApiCapability[];
  options: LocalLlamaOptions;
  imported_at: string;
  status: "ready" | "missing";
  effective_translation_protocol?: LocalTranslationProtocol;
}

export interface LocalLlamaRuntimeState {
  status: "not_loaded" | "loading" | "ready" | "error";
  active_model_id: string | null;
  device: "cpu" | "gpu" | null;
  device_name?: string | null;
  fallback: string | null;
  runtime_available: boolean;
  gpu_devices: string[];
  error: string | null;
  installation: QwenRuntimeStatus["installation"];
}

export interface LocalLlamaModelsState {
  runtime: LocalLlamaRuntimeState;
  models: CustomLocalModelView[];
}

export interface ImportLocalModelInput {
  model_path: string;
  mmproj_path?: string | null;
  name?: string;
  capabilities?: ApiCapability[];
  options?: LocalLlamaOptions;
}

export interface UpdateLocalModelInput {
  name?: string;
  model_path?: string;
  mmproj_path?: string | null;
  capabilities?: ApiCapability[];
  options?: LocalLlamaOptions;
}

export interface LocalLlamaTestResult {
  ok: boolean;
  latency_ms: number;
  output_preview: string;
  device: "cpu" | "gpu" | null;
  device_name?: string | null;
  fallback: string | null;
}

export const localLlamaApi = {
  status: () => request<LocalLlamaModelsState>("/api/local-models/llama"),
  inspect: (
    model_path: string,
    mmproj_path?: string | null,
    signal?: AbortSignal,
  ) => request<GgufInspection>(
    "/api/local-models/llama/inspect",
    {
      method: "POST",
      body: JSON.stringify({
        model_path,
        ...(mmproj_path?.trim() ? { mmproj_path: mmproj_path.trim() } : {}),
      }),
      signal,
    },
  ),
  importModel: (input: ImportLocalModelInput) => request<{ model: CustomLocalModelView; state: LocalLlamaModelsState }>(
    "/api/local-models/llama/import",
    { method: "POST", body: JSON.stringify(input) },
  ),
  updateModel: (id: string, patch: UpdateLocalModelInput) => request<{ model: CustomLocalModelView; state: LocalLlamaModelsState }>(
    `/api/local-models/llama/${encodeURIComponent(id)}`,
    { method: "PATCH", body: JSON.stringify(patch) },
  ),
  deleteModel: (id: string) => request<{ deleted: boolean; state: LocalLlamaModelsState }>(
    `/api/local-models/llama/${encodeURIComponent(id)}`,
    { method: "DELETE" },
  ),
  loadModel: (id: string) => request<LocalLlamaModelsState>(
    `/api/local-models/llama/${encodeURIComponent(id)}/load`,
    { method: "POST", timeoutMs: 130_000 },
  ),
  unloadModel: () => request<LocalLlamaModelsState>(
    "/api/local-models/llama/unload",
    { method: "POST" },
  ),
  testModel: (id: string) => request<LocalLlamaTestResult>(
    `/api/local-models/llama/${encodeURIComponent(id)}/test`,
    { method: "POST", timeoutMs: 180_000 },
  ),
};

export function formatLocalPath(raw: string): string {
  const trimmed = raw.trim();
  if (!trimmed.startsWith("\\\\?\\")) return trimmed;
  const rest = trimmed.slice(4);
  if (rest.startsWith("UNC\\")) return `\\\\${rest.slice(4)}`;
  if (/^[A-Za-z]:\\/.test(rest)) return rest;
  return trimmed;
}

export function splitLocalPath(raw: string): { dir: string; file: string; full: string } {
  const full = formatLocalPath(raw);
  const sep = Math.max(full.lastIndexOf("\\"), full.lastIndexOf("/"));
  if (sep < 0) return { dir: "", file: full, full };
  return {
    dir: full.slice(0, sep + 1),
    file: full.slice(sep + 1),
    full,
  };
}

export function localLlamaModelsForCapability(
  models: CustomLocalModelView[],
  capability: ApiCapability,
): CustomLocalModelView[] {
  return models.filter((model) => (
    model.capabilities.includes(capability)
    && (capability !== "image_understanding" || Boolean(model.mmproj_path))
  ));
}

interface LocalLlamaStoreState {
  models: CustomLocalModelView[];
  loading: boolean;
}

let storeState: LocalLlamaStoreState = { models: [], loading: true };
let storeLoaded = false;
let storeFailed = false;
let storeRequestVersion = 0;
let storePending: Promise<CustomLocalModelView[]> | undefined;
const storeListeners = new Set<() => void>();

function publishStore(patch: Partial<LocalLlamaStoreState>) {
  storeState = { ...storeState, ...patch };
  storeListeners.forEach((listener) => listener());
}

function subscribeStore(listener: () => void) {
  storeListeners.add(listener);
  return () => {
    storeListeners.delete(listener);
  };
}

export function refreshLocalLlamaModels(force = false): Promise<CustomLocalModelView[]> {
  if (!force && storePending) return storePending;
  if (!force && storeLoaded && !storeFailed) return Promise.resolve(storeState.models);
  const version = ++storeRequestVersion;
  publishStore({ loading: !storeLoaded });
  storePending = localLlamaApi.status().then(
    (state) => {
      if (version !== storeRequestVersion) return state.models;
      storeLoaded = true;
      storeFailed = false;
      publishStore({ models: state.models, loading: false });
      return state.models;
    },
    (error: unknown) => {
      if (version === storeRequestVersion) {
        storeFailed = true;
        publishStore({ loading: false });
      }
      throw error;
    },
  ).finally(() => {
    if (version === storeRequestVersion) storePending = undefined;
  });
  return storePending;
}

export function useLocalLlamaModels(enabled = true) {
  const snapshot = useSyncExternalStore(subscribeStore, () => storeState);
  useEffect(() => {
    if (enabled) void refreshLocalLlamaModels().catch(() => undefined);
  }, [enabled]);
  return {
    ...snapshot,
    refresh: () => refreshLocalLlamaModels(true),
  };
}
