import { request } from "../core-client/transport";
import type { CredentialStatus } from "../shared/protocol/credentials";
import type {
  DiscoveredLanServer,
  ExternalApiRuntimeStatus,
  LanDisplayRuntimeStatus,
  LanPairClaimResult,
  LanPairRequestResult,
  LanPairingPinStatus,
  LanServerRuntimeStatus,
  McpRuntimeStatus,
  VrcxRuntimeStatus,
} from "./types";

export const integrationsApi = {
  externalApiTokenStatus: () => request<CredentialStatus>("/api/external-api/token"),
  externalApiRuntimeStatus: () => request<ExternalApiRuntimeStatus>("/api/external-api/status"),
  saveExternalApiToken: (token: string) => request<CredentialStatus>(
    "/api/external-api/token",
    { method: "PUT", body: JSON.stringify({ token }) },
  ),
  deleteExternalApiToken: () => request<CredentialStatus>(
    "/api/external-api/token",
    { method: "DELETE" },
  ),
  mcpTokenStatus: () => request<CredentialStatus>("/api/mcp/token"),
  mcpRuntimeStatus: () => request<McpRuntimeStatus>("/api/mcp/status"),
  saveMcpToken: (token: string) => request<CredentialStatus>(
    "/api/mcp/token",
    { method: "PUT", body: JSON.stringify({ token }) },
  ),
  deleteMcpToken: () => request<CredentialStatus>(
    "/api/mcp/token",
    { method: "DELETE" },
  ),
  lanServerTokenStatus: () => request<CredentialStatus>("/api/lan-server/token"),
  lanServerRuntimeStatus: () => request<LanServerRuntimeStatus>("/api/lan-server/status"),
  saveLanServerToken: (token: string) => request<CredentialStatus>(
    "/api/lan-server/token",
    { method: "PUT", body: JSON.stringify({ token }) },
  ),
  deleteLanServerToken: () => request<CredentialStatus>(
    "/api/lan-server/token",
    { method: "DELETE" },
  ),
  lanServerPairPinStatus: () => request<LanPairingPinStatus>("/api/lan-server/pair-pin"),
  createLanServerPairPin: () => request<LanPairingPinStatus>(
    "/api/lan-server/pair-pin",
    { method: "POST" },
  ),
  cancelLanServerPairPin: () => request<LanPairingPinStatus>(
    "/api/lan-server/pair-pin",
    { method: "DELETE" },
  ),
  discoverLanServers: () => request<DiscoveredLanServer[]>("/api/lan-client/discover"),
  requestLanServerPairPin: (input: {
    base_url: string;
    tls_cert_sha256: string;
    client_name?: string;
  }) => request<LanPairRequestResult>(
    "/api/lan-client/pair/request",
    { method: "POST", body: JSON.stringify(input) },
  ),
  pairLanServerWithPin: (input: {
    base_url: string;
    tls_cert_sha256: string;
    pin: string;
  }) => request<LanPairClaimResult>(
    "/api/lan-client/pair",
    { method: "POST", body: JSON.stringify(input) },
  ),
  lanDisplayRuntimeStatus: () => request<LanDisplayRuntimeStatus>("/api/lan-display/status"),
  resetLanDisplayAuth: () => request<LanDisplayRuntimeStatus>(
    "/api/lan-display/reset-auth",
    { method: "POST" },
  ),
  vrcxTokenStatus: () => request<CredentialStatus>("/api/vrcx/token"),
  vrcxRuntimeStatus: () => request<VrcxRuntimeStatus>("/api/vrcx/status"),
  saveVrcxToken: (token: string) => request<CredentialStatus>(
    "/api/vrcx/token",
    { method: "PUT", body: JSON.stringify({ token }) },
  ),
  deleteVrcxToken: () => request<CredentialStatus>(
    "/api/vrcx/token",
    { method: "DELETE" },
  ),
  testVrcx: () => request<VrcxRuntimeStatus>("/api/vrcx/test", { method: "POST" }),
  testOsc: () => request<{ queued: boolean }>("/api/osc/test", { method: "POST" }),
  testUniText: () => request<{ queued: boolean }>("/api/unitext/test", { method: "POST" }),
  clearUniText: () => request<{ cleared: boolean }>("/api/unitext/clear", { method: "POST" }),
};
