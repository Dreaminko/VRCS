import { useCallback, useRef, useSyncExternalStore } from "react";

import {
  type ChatboxDraft,
  createChatboxDraft,
  previewChatboxLocally,
} from "./chatbox";
import type {
  ChatboxComposeInput,
  ChatboxPreview,
} from "./types";

type Listener = () => void;

export interface ChatboxTranslationBasis {
  original: string;
  targetLanguage: string | null;
  roomScopeId: string | null;
}

export interface ChatboxRemotePreview {
  draft: ChatboxComposeInput;
  enforceOscLimit: boolean;
  value: ChatboxPreview;
}

export interface ChatboxFeedback {
  tone: "success" | "error";
  text: string;
}

export type ChatboxBusyState = "translate" | "send" | null;

export interface ChatboxContextState {
  available: boolean;
  open: boolean;
  preferencesReady: boolean;
  preferredTarget: string;
  roomScopeId: string | null;
  oscEnabled: boolean;
  unitextEnabled: boolean;
  oscMessageFormat: ChatboxComposeInput["message_format"];
  oscCustomFormat: string | null;
  oscOverflowPolicy: ChatboxComposeInput["overflow_policy"];
}

export interface ChatboxStoreState {
  draft: ChatboxDraft;
  translationBasis: ChatboxTranslationBasis | null;
  remotePreview: ChatboxRemotePreview | null;
  busy: ChatboxBusyState;
  feedback: ChatboxFeedback | null;
  context: ChatboxContextState;
}

export interface ChatboxComposerSnapshot {
  draft: ChatboxDraft;
  preferredTarget: string;
  preview: ChatboxPreview;
  busy: ChatboxBusyState;
  feedback: ChatboxFeedback | null;
  translationStale: boolean;
}

export const DEFAULT_CHATBOX_CONTEXT: ChatboxContextState = {
  available: false,
  open: false,
  preferencesReady: false,
  preferredTarget: "ja",
  roomScopeId: null,
  oscEnabled: false,
  unitextEnabled: false,
  oscMessageFormat: "original_newline_translation",
  oscCustomFormat: null,
  oscOverflowPolicy: "split",
};

function createInitialChatboxState(): ChatboxStoreState {
  return {
    draft: createChatboxDraft(),
    translationBasis: null,
    remotePreview: null,
    busy: null,
    feedback: null,
    context: DEFAULT_CHATBOX_CONTEXT,
  };
}

let currentState: ChatboxStoreState = createInitialChatboxState();
const listeners = new Set<Listener>();

const noopSubscribe = () => () => undefined;

function notify(): void {
  for (const listener of listeners) listener();
}

export function getChatboxState(): ChatboxStoreState {
  return currentState;
}

export function publishChatboxState(next: ChatboxStoreState): boolean {
  if (next === currentState) return false;
  currentState = next;
  notify();
  return true;
}

export function updateChatboxState(
  updater: (current: ChatboxStoreState) => ChatboxStoreState,
): ChatboxStoreState {
  const next = updater(currentState);
  publishChatboxState(next);
  return currentState;
}

export function subscribeChatboxState(listener: Listener): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

export function resetChatboxStore(): void {
  publishChatboxState(createInitialChatboxState());
}

export function resolveChatboxDraftInput(
  draft: ChatboxDraft,
  context: ChatboxContextState,
): ChatboxComposeInput {
  const { follow_translation_settings, ...input } = draft;
  return {
    ...input,
    target_language: follow_translation_settings ? context.preferredTarget : input.target_language,
    message_format: context.oscMessageFormat,
    custom_format: context.oscMessageFormat === "custom" ? context.oscCustomFormat : null,
    overflow_policy: context.oscOverflowPolicy,
  };
}

export function computeChatboxEnforceOscLimit(
  draft: ChatboxDraft,
  context: ChatboxContextState,
): boolean {
  const sendOsc = context.oscEnabled && (!context.unitextEnabled || draft.output_target !== "unitext");
  const sendUnitext = context.unitextEnabled && (!context.oscEnabled || draft.output_target !== "osc");
  return sendOsc || !sendUnitext;
}

export function isChatboxTranslationFresh(
  state: ChatboxStoreState,
  resolvedDraft: ChatboxComposeInput = resolveChatboxDraftInput(state.draft, state.context),
): boolean {
  return Boolean(state.draft.translation?.trim())
    && state.translationBasis?.original === state.draft.original
    && state.translationBasis.targetLanguage === resolvedDraft.target_language
    && state.translationBasis.roomScopeId === state.context.roomScopeId;
}

export function deriveChatboxComposerSnapshot(state: ChatboxStoreState): ChatboxComposerSnapshot {
  const { draft, remotePreview, busy, feedback, context } = state;
  const resolvedDraft = resolveChatboxDraftInput(draft, context);
  const enforceOscLimit = computeChatboxEnforceOscLimit(draft, context);
  const translationFresh = isChatboxTranslationFresh(state, resolvedDraft);
  const remotePreviewMatchesContext = remotePreview !== null
    && Boolean(draft.original.trim())
    && (draft.send_mode === "original" || translationFresh)
    && remotePreview.enforceOscLimit === enforceOscLimit
    && remotePreview.draft.original === resolvedDraft.original
    && remotePreview.draft.translation === resolvedDraft.translation
    && remotePreview.draft.send_mode === resolvedDraft.send_mode
    && remotePreview.draft.output_target === resolvedDraft.output_target
    && remotePreview.draft.overflow_policy === resolvedDraft.overflow_policy
    && remotePreview.draft.target_language === resolvedDraft.target_language
    && remotePreview.draft.message_format === resolvedDraft.message_format
    && remotePreview.draft.custom_format === resolvedDraft.custom_format;
  const preview = remotePreviewMatchesContext
    ? remotePreview.value
    : previewChatboxLocally(resolvedDraft, { enforceOscLimit });
  const translationStale = Boolean(draft.translation?.trim()) && !translationFresh;

  return {
    draft,
    preferredTarget: context.preferredTarget,
    preview,
    busy,
    feedback,
    translationStale,
  };
}

function sameChatboxPreview(a: ChatboxPreview, b: ChatboxPreview): boolean {
  if (a === b) return true;
  if (
    a.text !== b.text
    || a.char_count !== b.char_count
    || a.limit !== b.limit
    || a.over_limit !== b.over_limit
    || a.truncated !== b.truncated
    || a.sendable !== b.sendable
  ) {
    return false;
  }
  const aChunks = a.chunks ?? [];
  const bChunks = b.chunks ?? [];
  if (aChunks.length !== bChunks.length) return false;
  for (let i = 0; i < aChunks.length; i += 1) {
    if (aChunks[i] !== bChunks[i]) return false;
  }
  return true;
}

export function sameChatboxComposerSnapshot(
  previous: ChatboxComposerSnapshot,
  next: ChatboxComposerSnapshot,
): boolean {
  return previous.draft === next.draft
    && previous.preferredTarget === next.preferredTarget
    && previous.busy === next.busy
    && previous.feedback === next.feedback
    && previous.translationStale === next.translationStale
    && sameChatboxPreview(previous.preview, next.preview);
}

export function useChatboxSelector<T>(
  selector: (state: ChatboxStoreState) => T,
  isEqual: (previous: T, next: T) => boolean = Object.is,
  enabled = true,
): T {
  const selectorRef = useRef(selector);
  const isEqualRef = useRef(isEqual);
  selectorRef.current = selector;
  isEqualRef.current = isEqual;
  const cacheRef = useRef<{
    hasValue: boolean;
    state: ChatboxStoreState;
    selector: (state: ChatboxStoreState) => T;
    value: T;
  }>({
    hasValue: false,
    state: currentState,
    selector,
    value: undefined as T,
  });

  const getSnapshot = useCallback(() => {
    const state = getChatboxState();
    const currentSelector = selectorRef.current;
    const cached = cacheRef.current;
    if (cached.hasValue && cached.state === state && cached.selector === currentSelector) {
      return cached.value;
    }
    const next = currentSelector(state);
    if (cached.hasValue && isEqualRef.current(cached.value, next)) {
      cached.state = state;
      cached.selector = currentSelector;
      return cached.value;
    }
    cacheRef.current = {
      hasValue: true,
      state,
      selector: currentSelector,
      value: next,
    };
    return next;
  }, []);

  return useSyncExternalStore(
    enabled ? subscribeChatboxState : noopSubscribe,
    getSnapshot,
    getSnapshot,
  );
}

export function useChatboxComposerState(enabled = true): ChatboxComposerSnapshot {
  return useChatboxSelector(
    deriveChatboxComposerSnapshot,
    sameChatboxComposerSnapshot,
    enabled,
  );
}
