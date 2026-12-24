import type { Subtitle } from "../subtitles/types";
import type { LiveTranscription } from "../capture/types";
import { subtitleSourceLanguage } from "../subtitles/player-history.ts";
import { COMPACT_FONT_SIZE, normalizeCompactFontSize } from "./compact-layout.ts";

export const COMPACT_WINDOW_SIZE = { width: 720, height: 160 } as const;
export const COMPACT_PANEL_WINDOW_SIZE = { width: 720, height: 520 } as const;
export const COMPACT_WINDOW_MIN_WIDTH = 480;
export const COMPACT_WINDOW_MAX_HEIGHT = 720;
export const COMPACT_DISPLAY_MODE_KEY = "vrcs.compact-display-mode.v1";
export const COMPACT_ALWAYS_ON_TOP_KEY = "vrcs.compact-always-on-top.v1";
export const COMPACT_LOCK_SHORTCUT_KEY = "vrcs.compact-lock-shortcut.v1";
export const DEFAULT_COMPACT_LOCK_SHORTCUT = "Ctrl+Alt+L";
const COMPACT_FONT_SIZE_KEY = "vrcs.compact-font-size.v1";
const COMPACT_POSITION_KEY = "vrcs.compact-position.v1";
export const COMPACT_SCROLL_HISTORY_LIMIT = 50;

export type CompactDisplayMode = "scroll" | "fixed";

export interface CompactWindowPosition {
  x: number;
  y: number;
}

export function readCompactWindowPosition(): CompactWindowPosition | null {
  try {
    const value = JSON.parse(globalThis.localStorage?.getItem(COMPACT_POSITION_KEY) ?? "null");
    return Number.isSafeInteger(value?.x) && Number.isSafeInteger(value?.y)
      ? { x: value.x, y: value.y }
      : null;
  } catch {
    return null;
  }
}

export function writeCompactWindowPosition({ x, y }: CompactWindowPosition): void {
  try {
    globalThis.localStorage?.setItem(COMPACT_POSITION_KEY, JSON.stringify({ x, y }));
  } catch {
    /* Storage is optional for compact mode. */
  }
}

export function fitCompactWindowPosition(
  position: CompactWindowPosition,
  window: { width: number; height: number },
  area: { position: CompactWindowPosition; size: { width: number; height: number } },
): CompactWindowPosition {
  const { x, y } = area.position;
  return {
    x: Math.round(Math.max(x, Math.min(position.x, x + area.size.width - window.width))),
    y: Math.round(Math.max(y, Math.min(position.y, y + area.size.height - window.height))),
  };
}

export function readCompactFontSize(): number {
  try {
    const stored = globalThis.localStorage?.getItem(COMPACT_FONT_SIZE_KEY);
    return stored ? normalizeCompactFontSize(Number(stored)) : COMPACT_FONT_SIZE.default;
  } catch {
    return COMPACT_FONT_SIZE.default;
  }
}

export function writeCompactFontSize(size: number): void {
  try {
    globalThis.localStorage?.setItem(COMPACT_FONT_SIZE_KEY, String(size));
  } catch {
    /* The current session can still use the chosen size. */
  }
}

export function readCompactLockShortcut(): string {
  try {
    return globalThis.localStorage?.getItem(COMPACT_LOCK_SHORTCUT_KEY) || DEFAULT_COMPACT_LOCK_SHORTCUT;
  } catch {
    return DEFAULT_COMPACT_LOCK_SHORTCUT;
  }
}

export function writeCompactLockShortcut(shortcut: string): void {
  globalThis.localStorage.setItem(COMPACT_LOCK_SHORTCUT_KEY, shortcut);
}

export function parseCompactAlwaysOnTop(value: string | null | undefined): boolean {
  return value !== "false";
}

export function readCompactAlwaysOnTop(): boolean {
  try {
    return parseCompactAlwaysOnTop(globalThis.localStorage?.getItem(COMPACT_ALWAYS_ON_TOP_KEY));
  } catch {
    return true;
  }
}

export function writeCompactAlwaysOnTop(enabled: boolean): void {
  try {
    globalThis.localStorage?.setItem(COMPACT_ALWAYS_ON_TOP_KEY, enabled ? "true" : "false");
  } catch {
    /* Keep compact mode usable when browser storage is unavailable. */
  }
}

export function parseCompactDisplayMode(value: string | null | undefined): CompactDisplayMode {
  return value === "scroll" ? "scroll" : "fixed";
}

export function readCompactDisplayMode(): CompactDisplayMode {
  try {
    return parseCompactDisplayMode(globalThis.localStorage?.getItem(COMPACT_DISPLAY_MODE_KEY));
  } catch {
    return "fixed";
  }
}

export function writeCompactDisplayMode(mode: CompactDisplayMode): void {
  try {
    globalThis.localStorage?.setItem(COMPACT_DISPLAY_MODE_KEY, mode);
  } catch {
    /* Keep compact mode usable when browser storage is unavailable. */
  }
}

export function compactPreviewText(text: string): string {
  return text.trimEnd();
}

export function compactPartialMatchesSubtitle(partial: LiveTranscription, subtitle: Subtitle): boolean {
  const utteranceId = partial.source_utterance_id ?? partial.utterance_id;
  return Boolean(utteranceId && subtitle.utterance_id === utteranceId
    && (subtitle.source ?? "speaker") === partial.source);
}

export function compactLivePreview(
  partial: LiveTranscription | null,
  subtitles: Subtitle[],
): LiveTranscription | null {
  if (!partial) return partial;
  // A completed original can arrive without any source preview deltas.
  const completed = subtitles.find((subtitle) => compactPartialMatchesSubtitle(partial, subtitle));
  const text = partial.text.trim() ? partial.text : partial.completed_original?.trim() ? partial.completed_original : completed?.text ?? partial.text;
  // A final source may supply language metadata after preview deltas started.
  const language = completed ? subtitleSourceLanguage(completed) ?? partial.language : partial.language;
  return text === partial.text && language === partial.language ? partial : { ...partial, text, language };
}

// A number reserves measured extra height below captions (Chatbox and/or error banner); true opens a selection/dialog panel.
export type CompactPanelState = boolean | number;

export function compactPanelExtraHeight(panelState: CompactPanelState): number {
  return typeof panelState === "number"
    ? Math.min(COMPACT_WINDOW_MAX_HEIGHT - COMPACT_WINDOW_SIZE.height, Math.max(0, Math.ceil(panelState)))
    : 0;
}

export function compactChatboxHeight(panelState: CompactPanelState): number {
  return compactPanelExtraHeight(panelState);
}

export function compactPanelState({
  overlayOpen,
  chatboxMounted,
  chatboxHeight,
  errorVisible,
  errorBannerHeight,
}: {
  overlayOpen: boolean;
  chatboxMounted: boolean;
  chatboxHeight: number;
  errorVisible: boolean;
  errorBannerHeight: number;
}): CompactPanelState {
  if (overlayOpen) return true;
  const extra = (chatboxMounted ? Math.max(0, Math.ceil(chatboxHeight)) : 0)
    + (errorVisible ? Math.max(0, Math.ceil(errorBannerHeight)) : 0);
  if (extra > 0) return compactPanelExtraHeight(extra);
  return chatboxMounted ? 0 : false;
}

export function compactCaptionHeight(baseHeight: number, extraHeight: number): number {
  const reserved = compactPanelExtraHeight(extraHeight);
  return Math.min(clampCompactWindowHeight(baseHeight), COMPACT_WINDOW_MAX_HEIGHT - reserved);
}

export function compactWindowSize(
  panelState: CompactPanelState,
  width: number = COMPACT_WINDOW_SIZE.width,
  height: number = COMPACT_WINDOW_SIZE.height,
) {
  return {
    width,
    height: panelState === true
      ? COMPACT_PANEL_WINDOW_SIZE.height
      : clampCompactWindowHeight(height + compactChatboxHeight(panelState)),
  };
}

export function compactWindowConstraints(panelState: CompactPanelState) {
  if (panelState !== true) {
    return {
      minWidth: COMPACT_WINDOW_MIN_WIDTH,
      minHeight: COMPACT_WINDOW_SIZE.height + compactChatboxHeight(panelState),
      maxHeight: COMPACT_WINDOW_MAX_HEIGHT,
    };
  }

  return {
    minWidth: COMPACT_WINDOW_MIN_WIDTH,
    minHeight: COMPACT_PANEL_WINDOW_SIZE.height,
    maxHeight: COMPACT_PANEL_WINDOW_SIZE.height,
  };
}

export function clampCompactWindowHeight(height: number): number {
  return Math.min(
    COMPACT_WINDOW_MAX_HEIGHT,
    Math.max(COMPACT_WINDOW_SIZE.height, Math.round(height)),
  );
}

export function subtitlesForCompactView(
  subtitles: Subtitle[],
  selectionContext?: string,
): Subtitle[] {
  const captions = subtitles.filter((subtitle) => subtitle.source !== "world");
  if (selectionContext) {
    const selected = captions.find((subtitle) => subtitle.text === selectionContext)
      ?? captions[0];
    return selected ? [selected] : [];
  }

  // The layout layer bounds measurement work and chooses the visible suffix.
  return captions.slice().reverse();
}
