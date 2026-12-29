import type { Subtitle } from "../types";

export const ESTIMATED_BUBBLE_HEIGHT = 72;
export const ESTIMATED_WORLD_MARKER_HEIGHT = 24;
export const SUBTITLE_LIST_GAP = 22;

export function estimateSubtitleRowHeight(item: { source?: Subtitle["source"] }): number {
  return item.source === "world" ? ESTIMATED_WORLD_MARKER_HEIGHT : ESTIMATED_BUBBLE_HEIGHT;
}

export function subtitleRowKey(
  subtitle: Pick<Subtitle, "id" | "created_at" | "source">,
  index: number,
): string {
  return subtitle.id !== null
    ? `id:${subtitle.id}`
    : `ephemeral:${subtitle.created_at}:${subtitle.source ?? "speaker"}:${index}`;
}
