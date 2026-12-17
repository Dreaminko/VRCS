import { useSyncExternalStore } from "react";

import {
  currentCustomFontPreference,
  selectDefaultFont,
  selectSystemFont,
  subscribeCustomFontPreference,
} from "./custom-font";

/**
 * Exposes the persisted custom font preference and actions to update it across
 * desktop windows and the VR overlay.
 */
export function useCustomFont() {
  const customFontPreference = useSyncExternalStore(
    subscribeCustomFontPreference,
    currentCustomFontPreference,
  );

  return {
    customFontPreference,
    selectDefaultFont,
    selectSystemFont,
  };
}
