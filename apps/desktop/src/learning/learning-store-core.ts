import { createExternalStore, type StoreListener } from "../shared/external-store";
import { updateLearningItemEdits, type LearningItemEdits } from "./learning-edits";
import type {
  PartialLearningAnalysis,
  StreamingLearningAnalysis,
} from "./types";

type LearningAnalysisStage = StreamingLearningAnalysis["stage"];

const EMPTY_STREAMING: Record<number, StreamingLearningAnalysis | undefined> = {};
const EMPTY_EDITS: Record<number, LearningItemEdits> = {};

export const streamingLearningAnalysisStore = createExternalStore<
  Record<number, StreamingLearningAnalysis | undefined>
>(EMPTY_STREAMING);

export const learningItemEditsStore = createExternalStore<
  Record<number, LearningItemEdits>
>(EMPTY_EDITS);

export function getStreamingLearningAnalysis(
  itemId: number,
): StreamingLearningAnalysis | undefined {
  return streamingLearningAnalysisStore.get()[itemId];
}

export function setStreamingLearningAnalysis(
  itemId: number,
  analysis: StreamingLearningAnalysis,
): boolean {
  const current = streamingLearningAnalysisStore.get();
  if (current[itemId] === analysis) return false;
  return streamingLearningAnalysisStore.publish({ ...current, [itemId]: analysis });
}

export function updateStreamingLearningAnalysisStage(
  itemId: number,
  stage: LearningAnalysisStage,
): boolean {
  const current = streamingLearningAnalysisStore.get();
  const previous = current[itemId];
  if (!previous || previous.stage === stage) return false;
  return streamingLearningAnalysisStore.publish({
    ...current,
    [itemId]: { ...previous, stage },
  });
}

export function updateStreamingLearningAnalysisPartial(
  itemId: number,
  partial: PartialLearningAnalysis,
): boolean {
  const current = streamingLearningAnalysisStore.get();
  const previous = current[itemId];
  const stage = previous?.stage ?? "generating";
  if (previous && previous.partial === partial && previous.stage === stage) return false;
  return streamingLearningAnalysisStore.publish({
    ...current,
    [itemId]: { stage, partial },
  });
}

export function clearStreamingLearningAnalysis(itemId: number): boolean {
  const current = streamingLearningAnalysisStore.get();
  if (!(itemId in current)) return false;
  const next = { ...current };
  delete next[itemId];
  return streamingLearningAnalysisStore.publish(
    Object.keys(next).length === 0 ? EMPTY_STREAMING : next,
  );
}

export function clearAllStreamingLearningAnalyses(): boolean {
  return streamingLearningAnalysisStore.reset();
}

export function subscribeStreamingLearningAnalysis(listener: StoreListener): () => void {
  return streamingLearningAnalysisStore.subscribe(listener);
}

export function getLearningItemEdits(itemId: number): LearningItemEdits | undefined {
  return learningItemEditsStore.get()[itemId];
}

export function patchLearningItemEdits(
  itemId: number,
  patch: LearningItemEdits,
): boolean {
  const current = learningItemEditsStore.get();
  const next = updateLearningItemEdits(current, itemId, patch);
  return learningItemEditsStore.publish(next);
}

export function clearLearningItemEdits(itemId: number): boolean {
  const current = learningItemEditsStore.get();
  if (!(itemId in current)) return false;
  const next = { ...current };
  delete next[itemId];
  return learningItemEditsStore.publish(
    Object.keys(next).length === 0 ? EMPTY_EDITS : next,
  );
}

export function clearAllLearningItemEdits(): boolean {
  return learningItemEditsStore.reset();
}

export function subscribeLearningItemEdits(listener: StoreListener): () => void {
  return learningItemEditsStore.subscribe(listener);
}

export function resetLearningStore(): void {
  clearAllStreamingLearningAnalyses();
  clearAllLearningItemEdits();
}
