import type { ApiCapability, ConnectionDiagnostic } from "./types";

export function connectionTestOutcome(
  result: ConnectionDiagnostic,
  capability: ApiCapability,
  requestedModel?: string,
): "passed" | "failed" | "unverified" {
  if (result.ok !== true || result.checks?.some((check) => check.status === "failed")) return "failed";

  // A successful endpoint or catalog check alone does not exercise the capability.
  const terminal = capability === "speech_to_text" ? "recognition" : "completion";
  if (!result.checks?.some((check) => check.name === terminal && check.status === "passed")) {
    return "unverified";
  }
  if (requestedModel !== undefined && (!requestedModel.trim()
    || result.tested_model !== requestedModel.trim() || result.model_source !== "requested")) {
    return "unverified";
  }
  return "passed";
}
