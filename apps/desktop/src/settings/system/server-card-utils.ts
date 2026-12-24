import type { CredentialStatus } from "../../shared/protocol/credentials";

export type ServerRuntimeStatusState = "disabled" | "running" | "failed";
export type DerivedServerRuntimeState = ServerRuntimeStatusState | "checking";
export type ServerTokenState = "failed" | "checking" | "environment" | "configured" | "missing";

export function isLoopbackAddress(host: string): boolean {
  if (host.includes(":")) {
    if (!/^[\da-f:]+$/i.test(host)) return false;
    try {
      return new URL(`http://[${host}]/`).hostname === "[::1]";
    } catch {
      return false;
    }
  }
  const octets = host.split(".");
  return octets.length === 4 && octets[0] === "127"
    && octets.every((part) => /^(0|[1-9]\d{0,2})$/.test(part) && Number(part) <= 255);
}

export function createRandomToken(): string {
  return Array.from({ length: 2 }, () => crypto.randomUUID().replaceAll("-", "")).join("");
}

export function deriveRuntimeState(
  enabled: boolean,
  runtimeStatus: { state: ServerRuntimeStatusState } | null,
  runtimeStatusError: boolean,
): DerivedServerRuntimeState {
  if (runtimeStatusError) return "failed";
  if (enabled && runtimeStatus?.state === "disabled") return "checking";
  return runtimeStatus?.state ?? "checking";
}

export function deriveTokenState(
  tokenStatus: CredentialStatus | null,
  tokenStatusError: boolean,
): ServerTokenState {
  if (tokenStatusError) return "failed";
  if (tokenStatus === null) return "checking";
  if (tokenStatus.environment_override) return "environment";
  return tokenStatus.configured ? "configured" : "missing";
}
