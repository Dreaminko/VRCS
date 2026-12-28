import {
  currentCustomFontPreference,
  selectDefaultFont,
  selectSystemFont,
  subscribeCustomFontPreference,
} from "./custom-font";
import { useStoreValue, type SubscribableStore } from "./external-store";
import type { CustomFontPreference } from "./custom-font";

const customFontStore: SubscribableStore<CustomFontPreference> = {
  subscribe: subscribeCustomFontPreference,
  getSnapshot: currentCustomFontPreference,
};

/**
 * Exposes the persisted custom font preference and actions to update it across
 * desktop windows and the VR overlay.
 */
export function useCustomFont() {
  const customFontPreference = useStoreValue(customFontStore);

  return {
    customFontPreference,
    selectDefaultFont,
    selectSystemFont,
  };
}
