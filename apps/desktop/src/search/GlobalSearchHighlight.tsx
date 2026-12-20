import { Fragment } from "react";

import { subtitleSearchMatchRanges } from "../subtitles/subtitle-search";

function renderHighlightedParts(
  text: string,
  ranges: ReadonlyArray<{ start: number; end: number }>,
) {
  if (!ranges.length) return text;
  const parts: Array<{ text: string; mark: boolean }> = [];
  let cursor = 0;
  for (const range of ranges) {
    if (range.start > cursor) parts.push({ text: text.slice(cursor, range.start), mark: false });
    parts.push({ text: text.slice(range.start, range.end), mark: true });
    cursor = range.end;
  }
  if (cursor < text.length) parts.push({ text: text.slice(cursor), mark: false });
  return (
    <>
      {parts.map((part, index) => (
        part.mark ? <mark key={index}>{part.text}</mark> : <Fragment key={index}>{part.text}</Fragment>
      ))}
    </>
  );
}

export function HighlightedText({ text, query }: { text: string; query: string }) {
  return renderHighlightedParts(text, subtitleSearchMatchRanges(text, query));
}

export function HighlightedSnippet({ text, query }: { text: string; query: string }) {
  const maxLength = 150;
  const ranges = subtitleSearchMatchRanges(text, query);
  if (text.length <= maxLength) {
    return renderHighlightedParts(text, ranges);
  }
  const first = ranges[0];
  if (!first) {
    return <>{text.slice(0, maxLength).trimEnd()}…</>;
  }
  const leadContext = Math.floor(maxLength * 0.35);
  let start = Math.max(0, first.start - leadContext);
  let end = start + maxLength;
  if (end > text.length) {
    end = text.length;
    start = Math.max(0, end - maxLength);
  }
  const sliced = text.slice(start, end);
  const shiftedRanges: Array<{ start: number; end: number }> = [];
  for (const r of ranges) {
    if (r.end <= start || r.start >= end) continue;
    shiftedRanges.push({
      start: Math.max(0, r.start - start),
      end: Math.min(sliced.length, r.end - start),
    });
  }
  return (
    <>
      {start > 0 && "…"}
      {renderHighlightedParts(sliced, shiftedRanges)}
      {end < text.length && "…"}
    </>
  );
}
