import {
  createExternalStore,
  useStoreValue,
  type StoreListener,
} from "../shared/external-store";
import type { Subtitle } from "./types";

const EMPTY_SUBTITLES: Subtitle[] = [];
const EMPTY_TRANSLATING_IDS: number[] = [];

const emptySubtitlesSnapshot = () => EMPTY_SUBTITLES;
const emptyTranslatingIdsSnapshot = () => EMPTY_TRANSLATING_IDS;

const itemsStore = createExternalStore<Subtitle[]>(EMPTY_SUBTITLES, {
  normalize: (next) => (next.length === 0 ? EMPTY_SUBTITLES : next),
});
const translatingIdsStore = createExternalStore<number[]>(EMPTY_TRANSLATING_IDS, {
  normalize: (next) => (next.length === 0 ? EMPTY_TRANSLATING_IDS : next),
});

export function getSubtitleItems(): Subtitle[] {
  return itemsStore.get();
}

export function publishSubtitleItems(next: Subtitle[]): boolean {
  return itemsStore.publish(next);
}

export function updateSubtitleItems(
  updater: (current: Subtitle[]) => Subtitle[],
): Subtitle[] {
  return itemsStore.update(updater);
}

export function subscribeSubtitleItems(listener: StoreListener): () => void {
  return itemsStore.subscribe(listener);
}

export function getTranslatingSubtitleIds(): number[] {
  return translatingIdsStore.get();
}

export function publishTranslatingSubtitleIds(next: number[]): boolean {
  return translatingIdsStore.publish(next);
}

export function updateTranslatingSubtitleIds(
  updater: (current: number[]) => number[],
): number[] {
  return translatingIdsStore.update(updater);
}

export function subscribeTranslatingSubtitleIds(listener: StoreListener): () => void {
  return translatingIdsStore.subscribe(listener);
}

export function resetSubtitleStore(): void {
  itemsStore.reset();
  translatingIdsStore.reset();
}

export function useSubtitleItems(enabled = true): Subtitle[] {
  return useStoreValue(itemsStore, {
    enabled,
    disabledValue: emptySubtitlesSnapshot,
  });
}

export function useTranslatingSubtitleIds(enabled = true): number[] {
  return useStoreValue(translatingIdsStore, {
    enabled,
    disabledValue: emptyTranslatingIdsSnapshot,
  });
}
