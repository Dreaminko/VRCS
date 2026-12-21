import { useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import {
  audioSelectionErrors,
  hasEnabledAudioSource,
} from "../../settings/settings-validation";
import type { AudioDevice } from "../../capture/types";
import type { Settings } from "../../settings/types";
import { runGuardedDeviceRefresh } from "../onboarding-helpers";

export function useOnboardingAudio({
  settings,
  devices,
  devicesReady,
  onRefreshDevices,
  onSave,
  onUpdateSettings,
  clearMessage,
  showError,
}: {
  settings: Settings;
  devices: AudioDevice[];
  devicesReady: boolean;
  onRefreshDevices: () => Promise<void>;
  onSave: (settings: Settings) => Promise<Settings>;
  onUpdateSettings?: (update: (current: Settings) => Settings) => Promise<Settings>;
  clearMessage: () => void;
  showError: (reason: unknown, fallbackKey?: string) => void;
}) {
  const { t } = useTranslation();
  const [busy, setBusy] = useState(false);
  const [refreshingDevices, setRefreshingDevices] = useState(false);
  const refreshPendingRef = useRef(false);
  const outputDevices = devices.filter((device) => device.is_loopback);
  const microphoneDevices = devices.filter((device) => !device.is_loopback);
  const deviceErrors = devicesReady
    ? audioSelectionErrors(settings, devices, (key) => t(key))
    : [];
  const hasAudioSource = hasEnabledAudioSource(settings);
  const ready = devicesReady && deviceErrors.length === 0 && hasAudioSource;

  const updateSettings = async (update: (current: Settings) => Settings) => {
    setBusy(true);
    clearMessage();
    try {
      await (onUpdateSettings ? onUpdateSettings(update) : onSave(update(settings)));
    } catch (reason) {
      showError(reason, "errors.settings.apply");
    } finally {
      setBusy(false);
    }
  };

  const refreshDevices = () => runGuardedDeviceRefresh(refreshPendingRef, {
    onRefreshDevices,
    setRefreshingDevices,
    clearMessage,
    showError,
  });

  return {
    busy,
    refreshingDevices,
    outputDevices,
    microphoneDevices,
    deviceErrors,
    hasAudioSource,
    ready,
    refreshDevices,
    updateSettings,
  };
}
