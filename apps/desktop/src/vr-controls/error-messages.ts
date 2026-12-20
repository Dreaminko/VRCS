import type { TFunction } from "i18next";
import { localizedError } from "../shared/app-utils";
import { ApiError } from "../core-client/api-error";

const PROTOCOL_ERROR_KEYS: Record<string, string> = {
  "State changed; try again": "errors.vrControls.state_changed",
  "Capture action failed": "errors.vrControls.capture_failed",
  "Network capture action unavailable": "errors.vrControls.network_unavailable",
  "Network capture action failed": "errors.vrControls.network_failed",
  "Settings action was not applied": "errors.vrControls.settings_not_applied",
  "Player display is unavailable": "errors.vrControls.player_display_unavailable",
  "Distance limit is invalid": "errors.vrControls.distance_invalid",
  "Player processing is unavailable": "errors.vrControls.player_processing_unavailable",
  "Distance filtering is unavailable": "errors.vrControls.distance_unavailable",
  "Distance filter was not applied": "errors.vrControls.distance_not_applied",
  "Horizontal view is invalid": "errors.vrControls.fov_invalid",
  "View priority is unavailable": "errors.vrControls.view_priority_unavailable",
  "View priority was not applied": "errors.vrControls.view_priority_not_applied",
  "Player source mode is invalid": "errors.vrControls.source_mode_invalid",
  "Player source mode was not applied": "errors.vrControls.source_mode_not_applied",
  "Unhide the player before enabling voice": "errors.vrControls.unhide_before_voice",
  "Player source setting was not applied": "errors.vrControls.player_source_not_applied",
  "Player track is unavailable": "errors.vrControls.player_track_unavailable",
  "Player identity is unavailable": "errors.vrControls.player_identity_unavailable",
  "Source language is unavailable": "errors.vrControls.source_language_unavailable",
  "Invalid source language": "errors.vrControls.source_language_unavailable",
};

/** Translate VR control and player-display bridge errors for the active locale. */
export function vrBridgeErrorMessage(
  reason: unknown,
  t: TFunction,
  fallbackKey = "settings.vrOverlay.controlFailed",
): string {
  if (reason instanceof ApiError || (reason && typeof reason === "object" && "code" in reason)) {
    return localizedError(reason, t, fallbackKey);
  }
  const raw = reason instanceof Error ? reason.message : typeof reason === "string" ? reason : "";
  const mappedKey = raw ? PROTOCOL_ERROR_KEYS[raw] : undefined;
  if (mappedKey) return t(mappedKey);
  if (raw) return localizedError(reason, t, fallbackKey);
  return t(fallbackKey);
}
