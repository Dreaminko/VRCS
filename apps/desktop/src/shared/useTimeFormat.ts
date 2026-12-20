import { useSyncExternalStore } from "react";

import {
  currentTimeFormatPreference,
  subscribeTimeFormatPreference,
  updateTimeFormatPreference,
} from "./time-format";

/**
 * Exposes the persisted time format preference (`system`, `12h`, `24h`) and
 * keeps subscribed components synchronized within and across windows.
 */
export function useTimeFormat() {
  const timeFormatPreference = useSyncExternalStore(
    subscribeTimeFormatPreference,
    currentTimeFormatPreference,
  );

  return {
    timeFormatPreference,
    setTimeFormatPreference: updateTimeFormatPreference,
  };
}
