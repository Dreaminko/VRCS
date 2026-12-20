import type { PlatformState } from "../core-client/capabilities";
import type { Settings } from "../settings/types";

export function shouldMountVrBridges(
  capabilities: PlatformState,
  settings: Settings | null,
): boolean {
  const vr = capabilities.desktop?.vr;
  const hasDesktopVrCapability = Boolean(
    vr?.controller_input.supported
    || vr?.subtitles.supported
    || vr?.scene_capture.supported,
  );
  return hasDesktopVrCapability || Boolean(settings?.features.vr_overlay);
}

export function shouldMountVrPlayerDisplayBridge(
  vrBridgesEnabled: boolean,
  controlEpoch: number,
  settings: Settings | null,
): boolean {
  return vrBridgesEnabled
    && controlEpoch > 0
    && Boolean(settings?.features.vr_overlay && settings.vr_overlay.enabled);
}
