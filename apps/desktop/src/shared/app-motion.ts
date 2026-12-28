import { createExternalStore, useStoreValue, type StoreListener } from "./external-store.ts";

const REDUCED_MOTION_STORAGE_KEY = "vrcs.reducedMotion";
const REDUCED_MOTION_QUERY = "(prefers-reduced-motion: reduce)";

export function readReducedMotionPreference(): boolean {
  try {
    return window.localStorage.getItem(REDUCED_MOTION_STORAGE_KEY) === "true";
  } catch {
    return false;
  }
}

const reducedMotionStore = createExternalStore<boolean>(readReducedMotionPreference);

export function currentReducedMotionPreference(): boolean {
  return reducedMotionStore.get();
}

export function prefersReducedMotion(): boolean {
  return reducedMotionStore.get() || (typeof matchMedia === "function" && matchMedia(REDUCED_MOTION_QUERY).matches);
}

function applyMotionPreference(): void {
  if (typeof document === "undefined") return;
  const reduced = prefersReducedMotion();
  document.documentElement.dataset.reducedMotion = String(reduced);
  if (!reduced) return;

  // Settle active motion as well as skipping the next animation.
  for (const animation of document.getAnimations()) {
    if (animation.effect?.getComputedTiming().endTime !== Infinity) animation.finish();
  }
}

export function updateReducedMotionPreference(enabled: boolean): void {
  try {
    window.localStorage.setItem(REDUCED_MOTION_STORAGE_KEY, String(enabled));
  } catch {
    // Keep the current preference when storage is unavailable.
  }
  reducedMotionStore.publish(enabled);
  applyMotionPreference();
}

export function subscribeReducedMotionPreference(listener: StoreListener): () => void {
  return reducedMotionStore.subscribe(listener);
}

export function useReducedMotionPreference(): boolean {
  return useStoreValue(reducedMotionStore);
}

export function initializeMotionPreference(): () => void {
  reducedMotionStore.publish(readReducedMotionPreference());
  applyMotionPreference();
  const media = window.matchMedia(REDUCED_MOTION_QUERY);
  const onStorage = (event: StorageEvent) => {
    if (event.key !== null && event.key !== REDUCED_MOTION_STORAGE_KEY) return;
    reducedMotionStore.publish(readReducedMotionPreference());
    applyMotionPreference();
  };
  window.addEventListener("storage", onStorage);
  media.addEventListener("change", applyMotionPreference);
  return () => {
    window.removeEventListener("storage", onStorage);
    media.removeEventListener("change", applyMotionPreference);
  };
}
