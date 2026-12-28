import { useStoreValue, type SubscribableStore } from "./external-store";
import {
  currentTimeFormatPreference,
  subscribeTimeFormatPreference,
  updateTimeFormatPreference,
  type TimeFormatPreference,
} from "./time-format";

const timeFormatStore: SubscribableStore<TimeFormatPreference> = {
  subscribe: subscribeTimeFormatPreference,
  getSnapshot: currentTimeFormatPreference,
};

/**
 * Exposes the persisted time format preference (`system`, `12h`, `24h`) and
 * keeps subscribed components synchronized within and across windows.
 */
export function useTimeFormat() {
  const timeFormatPreference = useStoreValue(timeFormatStore);

  return {
    timeFormatPreference,
    setTimeFormatPreference: updateTimeFormatPreference,
  };
}
