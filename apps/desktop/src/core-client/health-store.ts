import {
  createExternalStore,
  shallowEqual,
  useStoreSelector,
  useStoreValue,
  type StoreListener,
} from "../shared/external-store";
import type {
  ActiveLanguageSession,
  Health,
  PlayerAudioStatus,
} from "./types";

let currentHealthJson: string | null = null;
const healthStore = createExternalStore<Health | null>(null);

export function getCurrentHealth(): Health | null {
  return healthStore.get();
}

export function publishHealth(next: Health | null): boolean {
  const serialized = next ? JSON.stringify(next) : null;
  if (serialized === currentHealthJson) return false;
  currentHealthJson = serialized;
  return healthStore.publish(next);
}

export function subscribeHealth(listener: StoreListener): () => void {
  return healthStore.subscribe(listener);
}

export function useHealth(): Health | null {
  return useStoreValue(healthStore);
}

export function useHealthSelector<T>(
  selector: (health: Health | null) => T,
  isEqual: (previous: T, next: T) => boolean = Object.is,
): T {
  return useStoreSelector(healthStore, selector, { isEqual });
}

export function samePlayerAudioSummary(
  previous: PlayerAudioStatus | null | undefined,
  next: PlayerAudioStatus | null | undefined,
): boolean {
  if (previous === next) return true;
  if (!previous || !next) return false;
  return (
    previous.phase === next.phase
    && previous.active_players === next.active_players
    && previous.detail === next.detail
    && previous.captured_packets === next.captured_packets
    && previous.captured_inbound_packets === next.captured_inbound_packets
    && previous.captured_outbound_packets === next.captured_outbound_packets
    && previous.decrypted_packets === next.decrypted_packets
    && previous.decrypted_inbound_packets === next.decrypted_inbound_packets
    && previous.decrypted_outbound_packets === next.decrypted_outbound_packets
    && previous.pcm_frames === next.pcm_frames
    && previous.dropped_frames === next.dropped_frames
    && previous.decode_errors === next.decode_errors
    && previous.capture_backend === next.capture_backend
    && previous.capture_backend_note === next.capture_backend_note
    && shallowEqual(previous.key_scan, next.key_scan)
    && shallowEqual(previous.proximity, next.proximity)
  );
}

function sameJsonValue(previous: unknown, next: unknown): boolean {
  if (Object.is(previous, next)) return true;
  if (
    typeof previous !== "object"
    || previous === null
    || typeof next !== "object"
    || next === null
  ) {
    return false;
  }
  if (Array.isArray(previous) || Array.isArray(next)) {
    if (!Array.isArray(previous) || !Array.isArray(next)) return false;
    if (previous.length !== next.length) return false;
    for (let index = 0; index < previous.length; index += 1) {
      if (!sameJsonValue(previous[index], next[index])) return false;
    }
    return true;
  }
  const prevObj = previous as Record<string, unknown>;
  const nextObj = next as Record<string, unknown>;
  const prevKeys = Object.keys(prevObj);
  const nextKeys = Object.keys(nextObj);
  if (prevKeys.length !== nextKeys.length) return false;
  for (const key of prevKeys) {
    if (!Object.prototype.hasOwnProperty.call(nextObj, key)) return false;
    if (!sameJsonValue(prevObj[key], nextObj[key])) return false;
  }
  return true;
}

export function sameLanguageSession(
  previous: ActiveLanguageSession | undefined,
  next: ActiveLanguageSession | undefined,
): boolean {
  return sameJsonValue(previous, next);
}
