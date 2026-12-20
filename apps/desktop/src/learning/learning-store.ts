import { useCallback, useRef, useSyncExternalStore } from "react";

import type { LearningItemEdits } from "./learning-edits";
import type { StreamingLearningAnalysis } from "./types";
import {
  getLearningItemEdits,
  getStreamingLearningAnalysis,
  subscribeLearningItemEdits,
  subscribeStreamingLearningAnalysis,
} from "./learning-store-core";

export {
  clearAllLearningItemEdits,
  clearAllStreamingLearningAnalyses,
  clearLearningItemEdits,
  clearStreamingLearningAnalysis,
  getLearningItemEdits,
  getStreamingLearningAnalysis,
  patchLearningItemEdits,
  resetLearningStore,
  setStreamingLearningAnalysis,
  subscribeLearningItemEdits,
  subscribeStreamingLearningAnalysis,
  updateStreamingLearningAnalysisPartial,
  updateStreamingLearningAnalysisStage,
} from "./learning-store-core";

const noopSubscribe = () => () => undefined;
const undefinedSnapshot = () => undefined;

export function useStreamingLearningAnalysis(
  itemId: number | null | undefined,
  enabled = true,
): StreamingLearningAnalysis | undefined {
  const active = enabled && itemId !== null && itemId !== undefined;
  const getSnapshot = useCallback(
    () => (active ? getStreamingLearningAnalysis(itemId) : undefined),
    [active, itemId],
  );

  return useSyncExternalStore(
    active ? subscribeStreamingLearningAnalysis : noopSubscribe,
    active ? getSnapshot : undefinedSnapshot,
    undefinedSnapshot,
  );
}

export function useLearningItemEdits(
  itemId: number | null | undefined,
  enabled = true,
): LearningItemEdits | undefined {
  const active = enabled && itemId !== null && itemId !== undefined;
  const getSnapshot = useCallback(
    () => (active ? getLearningItemEdits(itemId) : undefined),
    [active, itemId],
  );

  return useSyncExternalStore(
    active ? subscribeLearningItemEdits : noopSubscribe,
    active ? getSnapshot : undefinedSnapshot,
    undefinedSnapshot,
  );
}

export function useLearningItemEditsSelector<T>(
  itemId: number | null | undefined,
  selector: (edits: LearningItemEdits | undefined) => T,
  isEqual: (previous: T, next: T) => boolean = Object.is,
  enabled = true,
): T {
  const active = enabled && itemId !== null && itemId !== undefined;
  const selectorRef = useRef(selector);
  const isEqualRef = useRef(isEqual);
  selectorRef.current = selector;
  isEqualRef.current = isEqual;
  const cacheRef = useRef<{
    hasValue: boolean;
    edits: LearningItemEdits | undefined;
    selector: (edits: LearningItemEdits | undefined) => T;
    value: T;
  }>({
    hasValue: false,
    edits: undefined,
    selector,
    value: undefined as T,
  });

  const getSnapshot = useCallback(() => {
    const edits = active ? getLearningItemEdits(itemId) : undefined;
    const currentSelector = selectorRef.current;
    const cached = cacheRef.current;
    if (cached.hasValue && cached.edits === edits && cached.selector === currentSelector) {
      return cached.value;
    }
    const next = currentSelector(edits);
    if (cached.hasValue && isEqualRef.current(cached.value, next)) {
      cached.edits = edits;
      cached.selector = currentSelector;
      return cached.value;
    }
    cacheRef.current = {
      hasValue: true,
      edits,
      selector: currentSelector,
      value: next,
    };
    return next;
  }, [active, itemId]);

  return useSyncExternalStore(
    active ? subscribeLearningItemEdits : noopSubscribe,
    getSnapshot,
    getSnapshot,
  );
}
