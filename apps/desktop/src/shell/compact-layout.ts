export const COMPACT_FONT_SIZE = { min: 12, max: 48, default: 19 } as const;

export function normalizeCompactFontSize(size: number): number {
  if (!Number.isFinite(size)) return COMPACT_FONT_SIZE.default;
  return Math.max(COMPACT_FONT_SIZE.min, Math.min(COMPACT_FONT_SIZE.max, Math.round(size)));
}

export interface CompactRubyLineFlags {
  originalRuby?: boolean;
  translationRuby?: boolean;
  rubyScale?: number;
}

export function compactRubyLineMultiplier(rubyScale = 0.55): number {
  const clamped = Number.isFinite(rubyScale) ? Math.min(0.8, Math.max(0.4, rubyScale)) : 0.55;
  return Math.max(1.98, 1.35 + clamped * 1.15);
}

export function compactFontMetrics(original: number, ruby?: CompactRubyLineFlags) {
  const translation = Math.round(original * 0.88);
  const rubyMultiplier = compactRubyLineMultiplier(ruby?.rubyScale);
  const originalRubyLine = Math.round(original * rubyMultiplier);
  const translationRubyLine = Math.round(translation * rubyMultiplier);
  return {
    original,
    originalLine: ruby?.originalRuby ? originalRubyLine : Math.round(original * (25 / 19)),
    originalRubyLine,
    translation,
    translationLine: ruby?.translationRuby ? translationRubyLine : Math.round(translation * (23 / 17)),
    translationRubyLine,
  };
}

export const COMPACT_LAYOUT = {
  headerHeight: 32,
  headerPaddingLeft: 8,
  headerPaddingRight: 8,
  bodyPaddingTop: 6,
  bodyPaddingBottom: 8,
  bodyPaddingX: 12,
  groupGap: 6,
  languageGap: 2,
  headerButtonSize: 26,
  headerButtonGap: 4,
  menuGap: 4,
  resizeGripSize: 20,
  resizeGripInset: 2,
} as const;

/** Heights are natural, unclipped measurements, ordered oldest to newest. */
export function fitRecentGroups(
  heights: readonly number[],
  availableHeight: number,
  gap: number = COMPACT_LAYOUT.groupGap,
): number {
  let count = 0;
  let used = 0;
  for (let index = heights.length - 1; index >= 0 && availableHeight > 0; index--) {
    const next = used + (count ? gap : 0) + heights[index];
    if (next > availableHeight) break;
    used = next;
    count++;
  }
  return count;
}

export interface CompactTextBudget {
  original: number;
  translation: number;
}

export function playerCaptionMinimumHeight(
  count: number,
  fontSize: number,
  ruby?: CompactRubyLineFlags,
): number {
  const font = compactFontMetrics(fontSize, ruby);
  return 2 + COMPACT_LAYOUT.headerHeight + COMPACT_LAYOUT.bodyPaddingTop + COMPACT_LAYOUT.bodyPaddingBottom
    + Math.max(1, count) * (14 + font.originalLine + font.translationLine + 8)
    + Math.max(0, count - 1) * COMPACT_LAYOUT.groupGap;
}

/** Only the oversized newest group receives paragraph height limits. */
export function allocateLatestLines(
  natural: CompactTextBudget,
  availableHeight: number,
  fontSize: number,
  ruby?: CompactRubyLineFlags,
): CompactTextBudget {
  const font = compactFontMetrics(fontSize, ruby);
  const lines = { original: font.originalLine, translation: font.translationLine };
  const budget: CompactTextBudget = { original: 0, translation: 0 };
  let remaining = Math.max(0, availableHeight - (
    natural.original > 0 && natural.translation > 0 ? COMPACT_LAYOUT.languageGap : 0
  ));
  const sides = ["original", "translation"] as const;
  // Reserve one whole line for each language before distributing more space.
  for (const side of sides) {
    if (natural[side] > 0 && remaining >= lines[side]) {
      budget[side] = Math.min(lines[side], natural[side]);
      remaining -= budget[side];
    }
  }
  while (true) {
    const eligible = sides.filter((side) =>
      budget[side] + lines[side] <= natural[side] && remaining >= lines[side],
    );
    if (!eligible.length) break;
    const side = eligible.length === 2 && budget.translation < budget.original
      ? "translation" : eligible[0];
    budget[side] += lines[side];
    remaining -= lines[side];
  }
  return budget;
}
