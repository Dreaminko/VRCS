import { isTauri } from "@tauri-apps/api/core";

export const NATIVE_APP = isTauri();
export const IS_MACOS =
  typeof navigator !== "undefined" &&
  /Mac|iPhone|iPad|iPod/i.test(navigator.platform || navigator.userAgent);
