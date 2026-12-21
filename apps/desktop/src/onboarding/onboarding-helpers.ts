import type { ApiProfileView } from "../providers/types";

type RecognitionCredentialProfile = Pick<ApiProfileView, "capabilities" | "credential">;

export function hasRecognitionProfileCredential(
  profile: RecognitionCredentialProfile | undefined,
): boolean {
  if (!profile) return false;
  return !profile.capabilities.requires_api_key || profile.credential.configured;
}

export function canContinueCloudRecognition(
  profile: RecognitionCredentialProfile | undefined,
  cloudReady: boolean,
): boolean {
  return hasRecognitionProfileCredential(profile) && cloudReady;
}

export async function runGuardedDeviceRefresh(
  pendingRef: { current: boolean },
  {
    onRefreshDevices,
    setRefreshingDevices,
    clearMessage,
    showError,
  }: {
    onRefreshDevices: () => Promise<void>;
    setRefreshingDevices: (refreshing: boolean) => void;
    clearMessage: () => void;
    showError: (reason: unknown, fallbackKey?: string) => void;
  },
): Promise<boolean> {
  if (pendingRef.current) return false;
  pendingRef.current = true;
  setRefreshingDevices(true);
  clearMessage();
  try {
    await onRefreshDevices();
    return true;
  } catch (reason) {
    showError(reason, "errors.audio.devices");
    return false;
  } finally {
    pendingRef.current = false;
    setRefreshingDevices(false);
  }
}
