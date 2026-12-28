import { request } from "../core-client/transport.ts";
import type {
  RubyAnnotateRequestItem,
  RubyAnnotateResponse,
  RubyAssetStatus,
  RubyAssetsListResponse,
} from "../shared/protocol/ruby.ts";

export const JA_SUDACHI_ASSET_ID = "ja-sudachi";

export function annotateRubyBatch(
  items: RubyAnnotateRequestItem[],
  options?: { ignoreEnabledGate?: boolean; signal?: AbortSignal },
): Promise<RubyAnnotateResponse> {
  return request<RubyAnnotateResponse>("/api/ruby/annotate", {
    method: "POST",
    body: JSON.stringify({
      items,
      ignore_enabled_gate: Boolean(options?.ignoreEnabledGate),
    }),
    signal: options?.signal,
  });
}

export function getRubyAssets(signal?: AbortSignal): Promise<RubyAssetsListResponse> {
  return request<RubyAssetsListResponse>("/api/ruby/assets", { signal });
}

export function downloadRubyAsset(id = JA_SUDACHI_ASSET_ID): Promise<RubyAssetStatus> {
  return request<RubyAssetStatus>(`/api/ruby/assets/${encodeURIComponent(id)}/download`, {
    method: "POST",
  });
}

export function cancelRubyAssetDownload(id = JA_SUDACHI_ASSET_ID): Promise<RubyAssetStatus> {
  return request<RubyAssetStatus>(`/api/ruby/assets/${encodeURIComponent(id)}/cancel`, {
    method: "POST",
  });
}

export function deleteRubyAsset(id = JA_SUDACHI_ASSET_ID): Promise<RubyAssetStatus> {
  return request<RubyAssetStatus>(`/api/ruby/assets/${encodeURIComponent(id)}`, {
    method: "DELETE",
  });
}
