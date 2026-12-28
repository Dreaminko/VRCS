import { useStoreSelector } from "../shared/external-store";
import type { LearningItemEdits } from "./learning-edits";
import type { StreamingLearningAnalysis } from "./types";
import {
  learningItemEditsStore,
  streamingLearningAnalysisStore,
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

const EMPTY_STREAMING_RECORD: Record<number, StreamingLearningAnalysis | undefined> = {};
const EMPTY_EDITS_RECORD: Record<number, LearningItemEdits> = {};
const emptyStreamingState = () => EMPTY_STREAMING_RECORD;
const emptyEditsState = () => EMPTY_EDITS_RECORD;

export function useStreamingLearningAnalysis(
  itemId: number | null | undefined,
  enabled = true,
): StreamingLearningAnalysis | undefined {
  const active = enabled && itemId !== null && itemId !== undefined;
  return useStoreSelector(
    streamingLearningAnalysisStore,
    (byItem) => (active ? byItem[itemId] : undefined),
    {
      enabled: active,
      disabledState: emptyStreamingState,
    },
  );
}

export function useLearningItemEdits(
  itemId: number | null | undefined,
  enabled = true,
): LearningItemEdits | undefined {
  const active = enabled && itemId !== null && itemId !== undefined;
  return useStoreSelector(
    learningItemEditsStore,
    (byItem) => (active ? byItem[itemId] : undefined),
    {
      enabled: active,
      disabledState: emptyEditsState,
    },
  );
}
