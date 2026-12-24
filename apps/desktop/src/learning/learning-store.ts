import { useCallback, useSyncExternalStore } from "react";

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
