import type { Subtitle } from "../types";

export const ESTIMATED_BUBBLE_HEIGHT = 72;
export const ESTIMATED_WORLD_MARKER_HEIGHT = 24;
export const SUBTITLE_LIST_GAP = 22;
export const SUBTITLE_OVERSCAN_ITEMS = 10;

const ESTIMATED_ORIGINAL_LINE_HEIGHT = 27;
const ESTIMATED_ORIGINAL_CHARS_PER_LINE = 48;
const ESTIMATED_TRANSLATION_DIVIDER_HEIGHT = 20;
const ESTIMATED_TRANSLATION_LINE_HEIGHT = 22;
const ESTIMATED_TRANSLATION_CHARS_PER_LINE = 56;

function estimateWrappedLines(text: string | undefined, charsPerLine: number): number {
  if (!text) return 1;
  let lines = 0;
  for (const part of text.split("\n")) {
    lines += Math.max(1, Math.ceil(part.length / charsPerLine));
  }
  return Math.max(1, lines);
}

export function estimateSubtitleRowHeight(
  item: Pick<Partial<Subtitle>, "source" | "text" | "translations" | "translation_partial">,
): number {
  if (item.source === "world") return ESTIMATED_WORLD_MARKER_HEIGHT;

  const extraOriginalLines = estimateWrappedLines(item.text, ESTIMATED_ORIGINAL_CHARS_PER_LINE) - 1;
  let height = ESTIMATED_BUBBLE_HEIGHT + extraOriginalLines * ESTIMATED_ORIGINAL_LINE_HEIGHT;

  const translations = item.translations;
  if (translations && translations.length > 0) {
    for (const translation of translations) {
      const lines = estimateWrappedLines(translation.text, ESTIMATED_TRANSLATION_CHARS_PER_LINE);
      height += ESTIMATED_TRANSLATION_DIVIDER_HEIGHT + lines * ESTIMATED_TRANSLATION_LINE_HEIGHT;
    }
  } else if (item.translation_partial?.text) {
    const lines = estimateWrappedLines(item.translation_partial.text, ESTIMATED_TRANSLATION_CHARS_PER_LINE);
    height += ESTIMATED_TRANSLATION_DIVIDER_HEIGHT + lines * ESTIMATED_TRANSLATION_LINE_HEIGHT;
  }

  return height;
}

export function subtitleRowKey(
  subtitle: Pick<Subtitle, "id" | "created_at" | "source">,
  index: number,
): string {
  return subtitle.id !== null
    ? `id:${subtitle.id}`
    : `ephemeral:${subtitle.created_at}:${subtitle.source ?? "speaker"}:${index}`;
}
