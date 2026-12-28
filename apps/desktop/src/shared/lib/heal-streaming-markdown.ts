/**
 * Lightweight O(n) streaming Markdown healer that temporarily closes trailing
 * unclosed code fences, inline code spans, bold/italic/strikethrough markers,
 * and partial links so `react-markdown` does not flicker raw syntax tokens mid-stream.
 */
export function healStreamingMarkdown(source: string): string {
  if (!source) return source;

  const lines = source.split("\n");
  let openFenceMarker: string | null = null;

  for (let i = 0; i < lines.length; i += 1) {
    const trimmedStart = lines[i].trimStart();
    const fenceMatch = /^(`{3,}|~{3,})/.exec(trimmedStart);
    if (!fenceMatch) continue;
    const marker = fenceMatch[1];
    if (openFenceMarker === null) {
      openFenceMarker = marker;
    } else if (
      marker[0] === openFenceMarker[0]
      && marker.length >= openFenceMarker.length
      && trimmedStart.slice(marker.length).trim() === ""
    ) {
      openFenceMarker = null;
    }
  }

  // Inside an unclosed fenced code block: close the fence without touching inner tokens.
  if (openFenceMarker !== null) {
    return `${source}\n${openFenceMarker}`;
  }

  // Only inspect the trailing block after the last blank line or closed fence.
  let lastFenceEnd = 0;
  {
    let inFence: string | null = null;
    let offset = 0;
    for (let i = 0; i < lines.length; i += 1) {
      const line = lines[i];
      const trimmedStart = line.trimStart();
      const fenceMatch = /^(`{3,}|~{3,})/.exec(trimmedStart);
      if (fenceMatch) {
        const marker = fenceMatch[1];
        if (inFence === null) {
          inFence = marker;
        } else if (
          marker[0] === inFence[0]
          && marker.length >= inFence.length
          && trimmedStart.slice(marker.length).trim() === ""
        ) {
          inFence = null;
          lastFenceEnd = offset + line.length + 1;
        }
      }
      offset += line.length + 1;
    }
  }

  const tailStart = Math.max(lastFenceEnd, source.lastIndexOf("\n\n") + 2);
  const prefix = source.slice(0, tailStart);
  let tail = source.slice(tailStart);
  if (!tail) return source;

  // 1. Heal unclosed inline code backtick spans (`...` or ``...``).
  let openBackticks = 0;
  let afterLastClosedCode = 0;
  for (let i = 0; i < tail.length; ) {
    if (tail[i] === "\\" && i + 1 < tail.length) {
      i += 2;
      continue;
    }
    if (tail[i] === "`") {
      let run = 0;
      while (i + run < tail.length && tail[i + run] === "`") {
        run += 1;
      }
      if (openBackticks === 0) {
        openBackticks = run;
      } else if (openBackticks === run) {
        openBackticks = 0;
        afterLastClosedCode = i + run;
      }
      i += run;
      continue;
    }
    i += 1;
  }

  if (openBackticks > 0) {
    // If the tail literally ends with just the opening backticks, hide the dangling ticks until content arrives.
    const ticks = "`".repeat(openBackticks);
    if (tail.endsWith(ticks)) {
      return prefix + tail.slice(0, -openBackticks);
    }
    return prefix + tail + ticks;
  }

  // 2. Outside inline code: heal trailing partial links `[label](url...`
  const inlineTail = tail.slice(afterLastClosedCode);
  const unclosedLinkMatch = /\[([^\]]+)\]\(([^)\s]*)$/.exec(inlineTail);
  if (unclosedLinkMatch) {
    tail = `${tail})`;
  }

  // 3. Heal unclosed **bold**, *italic*, and ~~strikethrough~~ in the active inline segment.
  const activeSegment = tail.slice(afterLastClosedCode);

  // Strip bare dangling markers at the very end (`**`, `*`, `~~`) before content arrives.
  if (/(?:^|[^*\\])\*\*$/.test(activeSegment)) {
    const countBefore = countTokenPairs(activeSegment.slice(0, -2), "**");
    if (countBefore % 2 === 0) {
      return prefix + tail.slice(0, -2);
    }
  }
  if (/(?:^|[^~\\])~~$/.test(activeSegment)) {
    const countBefore = countTokenPairs(activeSegment.slice(0, -2), "~~");
    if (countBefore % 2 === 0) {
      return prefix + tail.slice(0, -2);
    }
  }

  let suffix = "";
  const boldCount = countTokenPairs(activeSegment, "**");
  if (boldCount % 2 === 1) {
    suffix += "**";
  }

  const strikeCount = countTokenPairs(activeSegment, "~~");
  if (strikeCount % 2 === 1) {
    suffix += "~~";
  }

  const singleStarCount = countSingleAsterisks(activeSegment);
  if (singleStarCount % 2 === 1) {
    if (activeSegment.endsWith("*") && !activeSegment.endsWith("**")) {
      return prefix + tail.slice(0, -1) + suffix;
    }
    suffix = `*${suffix}`;
  }

  return prefix + tail + suffix;
}

function countTokenPairs(text: string, token: "**" | "~~"): number {
  const ch = token[0];
  let count = 0;
  for (let i = 0; i < text.length - 1; i += 1) {
    if (text[i] === "\\") {
      i += 1;
      continue;
    }
    if (text[i] === ch && text[i + 1] === ch) {
      count += 1;
      i += 1;
    }
  }
  return count;
}

function countSingleAsterisks(text: string): number {
  let count = 0;
  for (let i = 0; i < text.length; i += 1) {
    if (text[i] === "\\") {
      i += 1;
      continue;
    }
    if (text[i] !== "*") continue;
    // Skip ** runs
    if (text[i + 1] === "*") {
      while (i + 1 < text.length && text[i + 1] === "*") {
        i += 1;
      }
      continue;
    }
    // Skip Markdown unordered list bullet at line start (`* item`)
    const atLineStart = i === 0 || text[i - 1] === "\n" || /^\s+$/.test(text.slice(text.lastIndexOf("\n", i - 1) + 1, i));
    if (atLineStart && text[i + 1] === " ") {
      continue;
    }
    count += 1;
  }
  return count;
}
