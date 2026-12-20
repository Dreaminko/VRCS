import { updateLearningItemEdits, type LearningItemEdits } from "./learning-edits";
import type {
  PartialLearningAnalysis,
  StreamingLearningAnalysis,
} from "./types";

type LearningAnalysisStage = StreamingLearningAnalysis["stage"];

type Listener = () => void;

const EMPTY_STREAMING: Record<number, StreamingLearningAnalysis | undefined> = {};
const EMPTY_EDITS: Record<number, LearningItemEdits> = {};

let currentStreamingByItem: Record<number, StreamingLearningAnalysis | undefined> = EMPTY_STREAMING;
let currentItemEdits: Record<number, LearningItemEdits> = EMPTY_EDITS;

const streamingListeners = new Set<Listener>();
const itemEditsListeners = new Set<Listener>();

function notify(listeners: Set<Listener>): void {
  for (const listener of listeners) listener();
}

export function getStreamingLearningAnalysis(
  itemId: number,
): StreamingLearningAnalysis | undefined {
  return currentStreamingByItem[itemId];
}

export function setStreamingLearningAnalysis(
  itemId: number,
  analysis: StreamingLearningAnalysis,
): boolean {
  if (currentStreamingByItem[itemId] === analysis) return false;
  currentStreamingByItem = { ...currentStreamingByItem, [itemId]: analysis };
  notify(streamingListeners);
  return true;
}

export function updateStreamingLearningAnalysisStage(
  itemId: number,
  stage: LearningAnalysisStage,
): boolean {
  const previous = currentStreamingByItem[itemId];
  if (!previous || previous.stage === stage) return false;
  currentStreamingByItem = {
    ...currentStreamingByItem,
    [itemId]: { ...previous, stage },
  };
  notify(streamingListeners);
  return true;
}

export function updateStreamingLearningAnalysisPartial(
  itemId: number,
  partial: PartialLearningAnalysis,
): boolean {
  const previous = currentStreamingByItem[itemId];
  const stage = previous?.stage ?? "generating";
  if (previous && previous.partial === partial && previous.stage === stage) return false;
  currentStreamingByItem = {
    ...currentStreamingByItem,
    [itemId]: { stage, partial },
  };
  notify(streamingListeners);
  return true;
}

export function clearStreamingLearningAnalysis(itemId: number): boolean {
  if (!(itemId in currentStreamingByItem)) return false;
  const next = { ...currentStreamingByItem };
  delete next[itemId];
  currentStreamingByItem = Object.keys(next).length === 0 ? EMPTY_STREAMING : next;
  notify(streamingListeners);
  return true;
}

export function clearAllStreamingLearningAnalyses(): boolean {
  if (currentStreamingByItem === EMPTY_STREAMING) return false;
  currentStreamingByItem = EMPTY_STREAMING;
  notify(streamingListeners);
  return true;
}

export function subscribeStreamingLearningAnalysis(listener: Listener): () => void {
  streamingListeners.add(listener);
  return () => {
    streamingListeners.delete(listener);
  };
}

export function getLearningItemEdits(itemId: number): LearningItemEdits | undefined {
  return currentItemEdits[itemId];
}

export function patchLearningItemEdits(
  itemId: number,
  patch: LearningItemEdits,
): boolean {
  const next = updateLearningItemEdits(currentItemEdits, itemId, patch);
  if (next === currentItemEdits) return false;
  currentItemEdits = next;
  notify(itemEditsListeners);
  return true;
}

export function clearLearningItemEdits(itemId: number): boolean {
  if (!(itemId in currentItemEdits)) return false;
  const next = { ...currentItemEdits };
  delete next[itemId];
  currentItemEdits = Object.keys(next).length === 0 ? EMPTY_EDITS : next;
  notify(itemEditsListeners);
  return true;
}

export function clearAllLearningItemEdits(): boolean {
  if (currentItemEdits === EMPTY_EDITS) return false;
  currentItemEdits = EMPTY_EDITS;
  notify(itemEditsListeners);
  return true;
}

export function subscribeLearningItemEdits(listener: Listener): () => void {
  itemEditsListeners.add(listener);
  return () => {
    itemEditsListeners.delete(listener);
  };
}

export function resetLearningStore(): void {
  clearAllStreamingLearningAnalyses();
  clearAllLearningItemEdits();
}
