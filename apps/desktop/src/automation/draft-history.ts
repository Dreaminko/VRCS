import type { AutomationFlow } from "./types.ts";

export const MAX_DRAFT_HISTORY = 50;
export const DEFAULT_COALESCE_WINDOW_MS = 600;

export interface DraftHistoryState<T> {
  past: T[];
  present: T;
  future: T[];
  lastCoalesceKey: string | null;
  lastCoalesceAt: number;
}

export interface PushDraftHistoryOptions {
  coalesceKey?: string | null;
  now?: number;
  coalesceWindowMs?: number;
  maxDepth?: number;
}

export function createDraftHistory<T>(initial: T): DraftHistoryState<T> {
  return {
    past: [],
    present: structuredClone(initial),
    future: [],
    lastCoalesceKey: null,
    lastCoalesceAt: 0,
  };
}

export function pushDraftHistory<T>(
  state: DraftHistoryState<T>,
  next: T,
  options?: PushDraftHistoryOptions,
): DraftHistoryState<T> {
  if (JSON.stringify(next) === JSON.stringify(state.present)) {
    return state;
  }

  const now = options?.now ?? Date.now();
  const coalesceKey = options?.coalesceKey ?? null;
  const coalesceWindowMs = options?.coalesceWindowMs ?? DEFAULT_COALESCE_WINDOW_MS;
  const maxDepth = options?.maxDepth ?? MAX_DRAFT_HISTORY;

  const canCoalesce =
    coalesceKey !== null
    && state.lastCoalesceKey === coalesceKey
    && state.past.length > 0
    && (coalesceWindowMs === Number.POSITIVE_INFINITY || now - state.lastCoalesceAt <= coalesceWindowMs);

  if (canCoalesce) {
    return {
      past: state.past,
      present: structuredClone(next),
      future: [],
      lastCoalesceKey: coalesceKey,
      lastCoalesceAt: now,
    };
  }

  const appendedPast = [...state.past, structuredClone(state.present)];
  const boundedPast =
    appendedPast.length > maxDepth
      ? appendedPast.slice(appendedPast.length - maxDepth)
      : appendedPast;

  return {
    past: boundedPast,
    present: structuredClone(next),
    future: [],
    lastCoalesceKey: coalesceKey,
    lastCoalesceAt: coalesceKey ? now : 0,
  };
}

export function undoDraftHistory<T>(
  state: DraftHistoryState<T>,
  maxDepth = MAX_DRAFT_HISTORY,
): DraftHistoryState<T> {
  if (state.past.length === 0) return state;
  const previous = state.past[state.past.length - 1];
  const nextPast = state.past.slice(0, -1);
  const nextFuture = [structuredClone(state.present), ...state.future].slice(0, maxDepth);
  return {
    past: nextPast,
    present: structuredClone(previous),
    future: nextFuture,
    lastCoalesceKey: null,
    lastCoalesceAt: 0,
  };
}

export function redoDraftHistory<T>(
  state: DraftHistoryState<T>,
  maxDepth = MAX_DRAFT_HISTORY,
): DraftHistoryState<T> {
  if (state.future.length === 0) return state;
  const next = state.future[0];
  const nextFuture = state.future.slice(1);
  const appendedPast = [...state.past, structuredClone(state.present)];
  const nextPast =
    appendedPast.length > maxDepth
      ? appendedPast.slice(appendedPast.length - maxDepth)
      : appendedPast;
  return {
    past: nextPast,
    present: structuredClone(next),
    future: nextFuture,
    lastCoalesceKey: null,
    lastCoalesceAt: 0,
  };
}

export function commitDraftHistoryBoundary<T>(
  state: DraftHistoryState<T>,
): DraftHistoryState<T> {
  if (state.lastCoalesceKey === null && state.lastCoalesceAt === 0) {
    return state;
  }
  return {
    ...state,
    lastCoalesceKey: null,
    lastCoalesceAt: 0,
  };
}

export function isFlowNonEmpty(flow: AutomationFlow): boolean {
  return flow.blocks.length > 0 || (flow.trigger.conditions?.length ?? 0) > 0;
}

export function isEditableKeyboardTarget(target: EventTarget | null): boolean {
  if (!target || typeof target !== "object") return false;
  const el = target as {
    tagName?: string;
    isContentEditable?: boolean;
    closest?: (selector: string) => unknown;
  };
  if (el.isContentEditable) return true;
  const tag = typeof el.tagName === "string" ? el.tagName.toUpperCase() : "";
  if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") return true;
  if (typeof el.closest === "function") {
    return Boolean(el.closest("input, textarea, select, [contenteditable='true'], [contenteditable='']"));
  }
  return false;
}
