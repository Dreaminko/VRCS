import { useCallback, useRef, useSyncExternalStore } from "react";
import type { Subtitle } from "./types";

type Listener = () => void;

const EMPTY_SUBTITLES: Subtitle[] = [];
const EMPTY_TRANSLATING_IDS: number[] = [];

const emptySubtitlesSnapshot = () => EMPTY_SUBTITLES;
const emptyTranslatingIdsSnapshot = () => EMPTY_TRANSLATING_IDS;
const noopSubscribe = () => () => undefined;

let currentItems: Subtitle[] = EMPTY_SUBTITLES;
let currentTranslatingIds: number[] = EMPTY_TRANSLATING_IDS;

const itemListeners = new Set<Listener>();
const translatingListeners = new Set<Listener>();

function notify(listeners: Set<Listener>): void {
  for (const listener of listeners) listener();
}

export function getSubtitleItems(): Subtitle[] {
  return currentItems;
}

export function publishSubtitleItems(next: Subtitle[]): boolean {
  const normalized = next.length === 0 ? EMPTY_SUBTITLES : next;
  if (normalized === currentItems) return false;
  currentItems = normalized;
  notify(itemListeners);
  return true;
}

export function updateSubtitleItems(
  updater: (current: Subtitle[]) => Subtitle[],
): Subtitle[] {
  const next = updater(currentItems);
  publishSubtitleItems(next);
  return currentItems;
}

export function subscribeSubtitleItems(listener: Listener): () => void {
  itemListeners.add(listener);
  return () => {
    itemListeners.delete(listener);
  };
}

export function getTranslatingSubtitleIds(): number[] {
  return currentTranslatingIds;
}

export function publishTranslatingSubtitleIds(next: number[]): boolean {
  const normalized = next.length === 0 ? EMPTY_TRANSLATING_IDS : next;
  if (normalized === currentTranslatingIds) return false;
  currentTranslatingIds = normalized;
  notify(translatingListeners);
  return true;
}

export function updateTranslatingSubtitleIds(
  updater: (current: number[]) => number[],
): number[] {
  const next = updater(currentTranslatingIds);
  publishTranslatingSubtitleIds(next);
  return currentTranslatingIds;
}

export function subscribeTranslatingSubtitleIds(listener: Listener): () => void {
  translatingListeners.add(listener);
  return () => {
    translatingListeners.delete(listener);
  };
}

export function resetSubtitleStore(): void {
  publishSubtitleItems(EMPTY_SUBTITLES);
  publishTranslatingSubtitleIds(EMPTY_TRANSLATING_IDS);
}

export function useSubtitleItems(enabled = true): Subtitle[] {
  return useSyncExternalStore(
    enabled ? subscribeSubtitleItems : noopSubscribe,
    enabled ? getSubtitleItems : emptySubtitlesSnapshot,
    emptySubtitlesSnapshot,
  );
}

export function useSubtitleItemsSelector<T>(
  selector: (items: Subtitle[]) => T,
  isEqual: (previous: T, next: T) => boolean = Object.is,
  enabled = true,
): T {
  const selectorRef = useRef(selector);
  const isEqualRef = useRef(isEqual);
  selectorRef.current = selector;
  isEqualRef.current = isEqual;
  const cacheRef = useRef<{
    hasValue: boolean;
    items: Subtitle[];
    selector: (items: Subtitle[]) => T;
    value: T;
  }>({
    hasValue: false,
    items: EMPTY_SUBTITLES,
    selector,
    value: undefined as T,
  });

  const getSnapshot = useCallback(() => {
    const items = enabled ? getSubtitleItems() : EMPTY_SUBTITLES;
    const currentSelector = selectorRef.current;
    const cached = cacheRef.current;
    if (cached.hasValue && cached.items === items && cached.selector === currentSelector) {
      return cached.value;
    }
    const next = currentSelector(items);
    if (cached.hasValue && isEqualRef.current(cached.value, next)) {
      cached.items = items;
      cached.selector = currentSelector;
      return cached.value;
    }
    cacheRef.current = {
      hasValue: true,
      items,
      selector: currentSelector,
      value: next,
    };
    return next;
  }, [enabled]);

  return useSyncExternalStore(
    enabled ? subscribeSubtitleItems : noopSubscribe,
    getSnapshot,
    getSnapshot,
  );
}

export function useTranslatingSubtitleIds(enabled = true): number[] {
  return useSyncExternalStore(
    enabled ? subscribeTranslatingSubtitleIds : noopSubscribe,
    enabled ? getTranslatingSubtitleIds : emptyTranslatingIdsSnapshot,
    emptyTranslatingIdsSnapshot,
  );
}
