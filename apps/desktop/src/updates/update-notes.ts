import {
  currentTimeFormatPreference,
  timeFormatIntlOptions,
  type TimeFormatPreference,
} from "../shared/time-format.ts";

export const KNOWN_UPDATE_ERROR_CODES = new Set([
  "unavailable",
  "busy",
  "no_pending",
  "stable_check_failed",
  "nightly_check_failed",
  "both_checks_failed",
  "preference_save_failed",
  "timeout",
  "download_failed",
  "signature_invalid",
  "install_failed",
  "failed",
]);

export function resolveUpdateErrorKey(code: string | null | undefined): string {
  return code && KNOWN_UPDATE_ERROR_CODES.has(code) ? code : "failed";
}

/**
 * Strips automated CI platform installation appendices and Nightly footers
 * so the in-app viewer focuses on user-facing release notes.
 */
export function stripPlatformNotesSection(markdown: string): string {
  if (!markdown) return "";
  return markdown
    .replace(/\r\n/g, "\n")
    .replace(/<!--\s*vrcs-platform-notes-start\s*-->[\s\S]*?<!--\s*vrcs-platform-notes-end\s*-->/g, "")
    .replace(/<details>\s*<summary>\s*Platform(?:\s|&amp;|&)+Installation Notes\s*<\/summary>[\s\S]*?<\/details>/gi, "")
    .replace(/\n---\n+\s*Build date:\s*\d{4}-\d{2}-\d{2}[\s\S]*$/i, "")
    .trim();
}

export interface ReleaseNotesSection {
  code: string;
  label: string;
  markdown: string;
}

export interface ParsedReleaseNotes {
  sections: ReleaseNotesSection[];
  raw: string;
}

const FENCE_LINE_PATTERN = /^\s*(```+|~~~+)/;
const HR_LINE_PATTERN = /^\s*(?:-{3,}|\*{3,}|_{3,})\s*$/;
const LANG_MARKER_PATTERN = /^\s*<!--\s*(?:vrcs-)?lang\s*:\s*([a-zA-Z0-9_-]+)\s*-->\s*$/i;
const COMPARE_LABEL_SEGMENT = "(?:Full Changelog|完整[变變]更(?:[对對]比|日[志誌])?|全?[变変變]更履[历歷歴]|更新履[历歷歴])";
const COMPARE_FOOTER_LINE_PATTERN = new RegExp(
  `^(?:\\[${COMPARE_LABEL_SEGMENT}\\]\\([^)]+\\)|(?:\\*\\*)?${COMPARE_LABEL_SEGMENT}(?:\\s*\\/\\s*${COMPARE_LABEL_SEGMENT})*[:：]?(?:\\*\\*)?\\s*(?:[·:：—–-]\\s*)?(?:\\[[^\\]]+\\]\\([^)]+\\)|https?:\\/\\/\\S+))$`,
  "i",
);

const LANG_LABELS: Record<string, string> = {
  en: "English",
  "zh-CN": "简体中文",
  "zh-Hant": "繁體中文",
  zh: "中文",
  "ja-JP": "日本語",
  ko: "한국어",
};

export function normalizeChangelogLangCode(raw: string | null | undefined): string {
  const trimmed = raw?.trim();
  if (!trimmed) return "default";
  const lower = trimmed.toLowerCase();
  if (lower === "en" || lower.startsWith("en-")) return "en";
  if (lower === "zh-cn" || lower === "zh-hans" || lower === "zh-sg") return "zh-CN";
  if (lower === "zh-tw" || lower === "zh-hk" || lower === "zh-mo" || lower === "zh-hant") return "zh-Hant";
  if (lower === "zh") return "zh";
  if (lower === "ja" || lower.startsWith("ja-")) return "ja-JP";
  if (lower === "ko" || lower.startsWith("ko-")) return "ko";
  return trimmed;
}

export function changelogLangLabel(code: string): string {
  return LANG_LABELS[code] ?? code;
}

function isFenceToggle(line: string, currentFenceChar: string | null): string | null {
  const match = FENCE_LINE_PATTERN.exec(line);
  if (!match) return currentFenceChar;
  const fenceChar = match[1][0];
  if (currentFenceChar === null) return fenceChar;
  return currentFenceChar === fenceChar ? null : currentFenceChar;
}

function stripBoundaryHorizontalRules(markdown: string): string {
  const lines = markdown.split("\n");
  let start = 0;
  let end = lines.length;
  while (start < end && (!lines[start].trim() || HR_LINE_PATTERN.test(lines[start]))) {
    start += 1;
  }
  while (end > start && (!lines[end - 1].trim() || HR_LINE_PATTERN.test(lines[end - 1]))) {
    end -= 1;
  }
  return lines.slice(start, end).join("\n").trim();
}

function isCompareFooterLine(line: string): boolean {
  return COMPARE_FOOTER_LINE_PATTERN.test(line.trim());
}

function stripTrailingCompareFooter(markdown: string): string {
  const lines = markdown.split("\n");
  const outsideFence = new Array<boolean>(lines.length);
  let fenceChar: string | null = null;
  for (let index = 0; index < lines.length; index += 1) {
    const before = fenceChar;
    fenceChar = isFenceToggle(lines[index], fenceChar);
    outsideFence[index] = before === null && fenceChar === null;
  }

  let end = lines.length;
  while (end > 0 && !lines[end - 1].trim()) {
    end -= 1;
  }

  let stripped = false;
  while (end > 0) {
    const line = lines[end - 1];
    if (!line.trim()) {
      end -= 1;
      continue;
    }
    if (outsideFence[end - 1] && isCompareFooterLine(line)) {
      end -= 1;
      stripped = true;
      continue;
    }
    break;
  }

  if (stripped) {
    while (end > 0 && (!lines[end - 1].trim() || (outsideFence[end - 1] && HR_LINE_PATTERN.test(lines[end - 1])))) {
      end -= 1;
    }
  }

  return lines.slice(0, end).join("\n").trim();
}

function stripCompareFooterLines(markdown: string): string {
  const lines = markdown.split("\n");
  const kept: string[] = [];
  let fenceChar: string | null = null;

  for (const line of lines) {
    const before = fenceChar;
    fenceChar = isFenceToggle(line, fenceChar);
    const outsideFence = before === null && fenceChar === null;
    if (outsideFence && isCompareFooterLine(line)) continue;
    kept.push(line);
  }

  return stripBoundaryHorizontalRules(kept.join("\n"));
}

function appendSharedFooter(body: string, sharedFooter: string | null): string {
  const trimmedBody = body.trim();
  const trimmedFooter = sharedFooter?.trim();
  if (!trimmedFooter) return trimmedBody;
  return trimmedBody ? `${trimmedBody}\n\n${trimmedFooter}` : trimmedFooter;
}

function detectSegmentLanguage(markdown: string): string | null {
  const stripped = markdown
    .replace(/```[\s\S]*?```/g, " ")
    .replace(/~~~[\s\S]*?~~~/g, " ")
    .replace(/`[^`]*`/g, " ")
    .replace(/<!--[\s\S]*?-->/g, " ")
    .replace(/!\[([^\]]*)\]\([^)]+\)/g, "$1")
    .replace(/\[([^\]]+)\]\([^)]+\)/g, "$1")
    .replace(/https?:\/\/\S+/gi, " ");

  const kana = (stripped.match(/[\u3040-\u309F\u30A0-\u30FF]/g) ?? []).length;
  const hangul = (stripped.match(/[\uAC00-\uD7AF]/g) ?? []).length;
  const han = (stripped.match(/[\u4E00-\u9FFF\u3400-\u4DBF]/g) ?? []).length;
  const latin = (stripped.match(/[A-Za-z]/g) ?? []).length;

  if (kana >= 3 && kana + han >= 6) return "ja-JP";
  if (hangul >= 4) return "ko";
  if (han >= 6 && (han >= 20 || han / Math.max(1, han + latin) >= 0.15)) return "zh";
  if (latin >= 10) return "en";
  return null;
}

function splitOutsideFencesByHr(markdown: string): string[] {
  const lines = markdown.split("\n");
  const segments: string[] = [];
  let current: string[] = [];
  let fenceChar: string | null = null;

  for (const line of lines) {
    fenceChar = isFenceToggle(line, fenceChar);
    if (fenceChar === null && HR_LINE_PATTERN.test(line)) {
      const part = current.join("\n").trim();
      if (part) segments.push(part);
      current = [];
      continue;
    }
    current.push(line);
  }
  const tail = current.join("\n").trim();
  if (tail) segments.push(tail);
  return segments;
}

function parseExplicitLangBlocks(cleaned: string): ParsedReleaseNotes | null {
  const lines = cleaned.split("\n");
  let fenceChar: string | null = null;
  let hasLangMarker = false;

  for (const line of lines) {
    fenceChar = isFenceToggle(line, fenceChar);
    if (fenceChar === null && LANG_MARKER_PATTERN.test(line)) {
      hasLangMarker = true;
      break;
    }
  }
  if (!hasLangMarker) return null;

  const preamble: string[] = [];
  const blocks: Array<{ kind: "lang" | "common"; code: string; lines: string[] }> = [];
  let currentBlock: { kind: "lang" | "common"; code: string; lines: string[] } | null = null;
  fenceChar = null;

  for (const line of lines) {
    fenceChar = isFenceToggle(line, fenceChar);
    if (fenceChar === null) {
      const match = LANG_MARKER_PATTERN.exec(line);
      if (match) {
        const token = match[1].trim().toLowerCase();
        if (token === "common" || token === "shared") {
          currentBlock = { kind: "common", code: "common", lines: [] };
        } else {
          currentBlock = { kind: "lang", code: normalizeChangelogLangCode(match[1]), lines: [] };
        }
        blocks.push(currentBlock);
        continue;
      }
    }
    if (currentBlock) {
      currentBlock.lines.push(line);
    } else {
      preamble.push(line);
    }
  }

  const preambleText = stripBoundaryHorizontalRules(preamble.join("\n"));
  const commonHeaderParts: string[] = preambleText ? [preambleText] : [];
  const commonFooterParts: string[] = [];
  const sectionMap = new Map<string, string[]>();
  let seenLang = false;

  for (const block of blocks) {
    const rawBody = stripBoundaryHorizontalRules(block.lines.join("\n"));
    if (!rawBody) continue;
    if (block.kind === "common") {
      if (seenLang) {
        const cleanedFooter = stripCompareFooterLines(rawBody);
        if (cleanedFooter) commonFooterParts.push(cleanedFooter);
      } else {
        commonHeaderParts.push(rawBody);
      }
      continue;
    }
    const body = stripTrailingCompareFooter(rawBody);
    if (!body) continue;
    seenLang = true;
    const existing = sectionMap.get(block.code);
    if (existing) existing.push(body);
    else sectionMap.set(block.code, [body]);
  }

  if (sectionMap.size === 0) return null;

  const headerPrefix = commonHeaderParts.join("\n\n").trim();
  const sharedFooter = commonFooterParts.join("\n\n").trim() || null;

  const sections: ReleaseNotesSection[] = [];
  for (const [code, parts] of sectionMap.entries()) {
    let body = parts.join("\n\n");
    if (headerPrefix) body = `${headerPrefix}\n\n${body}`;
    body = appendSharedFooter(body, sharedFooter);
    if (body) {
      sections.push({
        code,
        label: changelogLangLabel(code),
        markdown: body,
      });
    }
  }

  return sections.length > 0 ? { sections, raw: cleaned } : null;
}

/**
 * Splits bilingual/multilingual markdown release notes into per-language sections.
 * Supports explicit `<!-- vrcs-lang:<code> -->` markers and heuristic splitting of
 * existing `---`-separated multilingual changelogs.
 */
export function parseLocalizedReleaseNotes(markdown: string | null | undefined): ParsedReleaseNotes {
  const cleaned = stripPlatformNotesSection(markdown ?? "");
  if (!cleaned) return { sections: [], raw: "" };

  const explicit = parseExplicitLangBlocks(cleaned);
  if (explicit) return explicit;

  const body = stripTrailingCompareFooter(cleaned);
  if (!body) return { sections: [], raw: cleaned };
  const rawSegments = splitOutsideFencesByHr(body);

  const detectedSegments = rawSegments.map((segment) => ({
    lang: detectSegmentLanguage(segment),
    markdown: segment,
  }));

  // Merge adjacent segments with identical language (or unknown language attached to the preceding one).
  const adjacentMerged: Array<{ lang: string | null; markdown: string }> = [];
  for (const segment of detectedSegments) {
    const prev = adjacentMerged[adjacentMerged.length - 1];
    if (prev && (segment.lang === null || prev.lang === segment.lang)) {
      prev.markdown = `${prev.markdown}\n\n---\n\n${segment.markdown}`;
    } else if (prev && prev.lang === null && segment.lang !== null) {
      prev.lang = segment.lang;
      prev.markdown = `${prev.markdown}\n\n---\n\n${segment.markdown}`;
    } else {
      adjacentMerged.push({ ...segment });
    }
  }

  const distinctLanguages = new Set(
    adjacentMerged.map((segment) => segment.lang).filter((lang): lang is string => lang !== null),
  );

  if (distinctLanguages.size < 2) {
    const fallbackCode = distinctLanguages.values().next().value ?? "default";
    return {
      sections: [
        {
          code: fallbackCode,
          label: changelogLangLabel(fallbackCode),
          markdown: body,
        },
      ],
      raw: cleaned,
    };
  }

  const grouped = new Map<string, string[]>();
  for (const segment of adjacentMerged) {
    const code = segment.lang ?? "default";
    const list = grouped.get(code);
    if (list) list.push(segment.markdown);
    else grouped.set(code, [segment.markdown]);
  }

  const sections: ReleaseNotesSection[] = [];
  for (const [code, parts] of grouped.entries()) {
    const cleanedParts = parts
      .map((part) => stripTrailingCompareFooter(part))
      .filter(Boolean);
    if (cleanedParts.length === 0) continue;
    sections.push({
      code,
      label: changelogLangLabel(code),
      markdown: cleanedParts.join("\n\n---\n\n"),
    });
  }

  return { sections, raw: cleaned };
}

function primaryLangSubtag(code: string): string {
  return normalizeChangelogLangCode(code).split("-")[0].toLowerCase();
}

export function resolveReleaseNotesLocale(
  parsed: ParsedReleaseNotes,
  preferredLocale?: string | null,
): string | null {
  if (parsed.sections.length === 0) return null;
  if (parsed.sections.length === 1) return parsed.sections[0].code;

  if (preferredLocale?.trim()) {
    const normalized = normalizeChangelogLangCode(preferredLocale);
    const exact = parsed.sections.find(
      (section) => normalizeChangelogLangCode(section.code).toLowerCase() === normalized.toLowerCase(),
    );
    if (exact) return exact.code;

    const preferredPrimary = primaryLangSubtag(normalized);
    const primaryMatch = parsed.sections.find(
      (section) => primaryLangSubtag(section.code) === preferredPrimary,
    );
    if (primaryMatch) return primaryMatch.code;
  }

  const englishFallback = parsed.sections.find(
    (section) => primaryLangSubtag(section.code) === "en",
  );
  return englishFallback?.code ?? parsed.sections[0].code;
}

export function selectLocalizedReleaseNotes(
  markdown: string | null | undefined,
  locale?: string | null,
): string {
  const parsed = parseLocalizedReleaseNotes(markdown);
  const resolvedCode = resolveReleaseNotesLocale(parsed, locale);
  if (!resolvedCode) return "";
  return parsed.sections.find((section) => section.code === resolvedCode)?.markdown ?? "";
}

function cleanInlineMarkdown(text: string): string {
  return text
    .replace(/!\[([^\]]*)\]\([^)]+\)/g, "$1")
    .replace(/\[([^\]]+)\]\([^)]+\)/g, "$1")
    .replace(/`([^`]+)`/g, "$1")
    .replace(/\*\*([^*]+)\*\*/g, "$1")
    .replace(/__([^_]+)__/g, "$1")
    .replace(/\*([^*]+)\*/g, "$1")
    .replace(/_([^_]+)_/g, "$1")
    .replace(/\s+/g, " ")
    .trim();
}

/**
 * Extracts up to `maxItems` concise highlights from markdown release notes
 * for the lightweight update toast and settings card.
 */
export function extractNotesPreview(
  markdown: string | null | undefined,
  maxItems = 3,
  locale?: string | null,
): string[] {
  if (!markdown || maxItems <= 0) return [];
  const cleaned = locale ? selectLocalizedReleaseNotes(markdown, locale) : stripPlatformNotesSection(markdown);
  if (!cleaned) return [];

  const lines = cleaned.split("\n");
  const bullets: string[] = [];
  const prose: string[] = [];

  for (const rawLine of lines) {
    const line = rawLine.trim();
    if (!line || line.startsWith("#") || line === "---" || line.startsWith("<!--")) continue;
    if (isCompareFooterLine(line)) continue;

    const bulletMatch = /^(?:[-*+]|\d+\.)\s+(.+)$/.exec(line);
    if (bulletMatch) {
      const item = cleanInlineMarkdown(bulletMatch[1]);
      if (item && !/^\.{3}and \d+ more change/i.test(item)) {
        bullets.push(item);
      }
      continue;
    }

    if (!line.startsWith("<")) {
      const text = cleanInlineMarkdown(line);
      if (text) prose.push(text);
    }
  }

  const source = bullets.length > 0 ? bullets : prose;
  const unique: string[] = [];
  for (const item of source) {
    if (!unique.includes(item)) {
      unique.push(item);
      if (unique.length >= maxItems) break;
    }
  }
  return unique;
}

export interface ChangelogVersionEntry {
  version: string;
  publishedAt: string | null;
  channel: "stable" | "nightly";
  notes: string;
  releaseUrl: string;
}

export const RELEASE_TAG_BASE_URL = "https://github.com/Dreaminko/VRCS/releases/tag/";

const CHANGELOG_HEADING_PATTERN = /^##\s+\[?v?(\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?)\]?(?:\s*[-–—]\s*(\d{4}-\d{2}-\d{2}))?\s*$/;
const SEMVER_SORT_PATTERN = /^v?(\d+)\.(\d+)\.(\d+)(?:-nightly\.(\d{8}))?$/;
const BARE_DATE_PATTERN = /^(\d{4})-(\d{2})-(\d{2})$/;

function normalizeVersionKey(version: string | null | undefined): string {
  return (version ?? "").trim().replace(/^v(?=\d)/i, "");
}

export function defaultReleaseTagUrl(version: string): string {
  return `${RELEASE_TAG_BASE_URL}${encodeURIComponent(version)}`;
}

export function compareReleaseVersions(left: string, right: string): number {
  const a = SEMVER_SORT_PATTERN.exec(normalizeVersionKey(left));
  const b = SEMVER_SORT_PATTERN.exec(normalizeVersionKey(right));
  if (a && b) {
    for (let index = 1; index <= 3; index += 1) {
      const diff = Number(a[index]) - Number(b[index]);
      if (diff !== 0) return diff;
    }
    const aNightly = a[4];
    const bNightly = b[4];
    if (!aNightly && bNightly) return 1;
    if (aNightly && !bNightly) return -1;
    if (aNightly && bNightly) {
      const dateDiff = Number(aNightly) - Number(bNightly);
      if (dateDiff !== 0) return dateDiff;
    }
    return 0;
  }
  if (a) return 1;
  if (b) return -1;
  return left.localeCompare(right);
}

/**
 * Parses a Keep-a-Changelog document into per-version entries, ignoring `##` headings inside code fences.
 */
export function parseChangelogDocument(markdown: string | null | undefined): ChangelogVersionEntry[] {
  if (!markdown?.trim()) return [];
  const lines = markdown.replace(/\r\n/g, "\n").split("\n");
  const headings: Array<{ lineIndex: number; version: string; publishedAt: string | null }> = [];
  let fenceChar: string | null = null;

  for (let index = 0; index < lines.length; index += 1) {
    const line = lines[index];
    fenceChar = isFenceToggle(line, fenceChar);
    if (fenceChar !== null) continue;
    const match = CHANGELOG_HEADING_PATTERN.exec(line);
    if (match) {
      headings.push({
        lineIndex: index,
        version: match[1],
        publishedAt: match[2] ?? null,
      });
    }
  }

  const entries: ChangelogVersionEntry[] = [];
  for (let index = 0; index < headings.length; index += 1) {
    const current = headings[index];
    const endLine = index + 1 < headings.length ? headings[index + 1].lineIndex : lines.length;
    const notes = lines.slice(current.lineIndex + 1, endLine).join("\n").trim();
    if (!notes) continue;
    entries.push({
      version: current.version,
      publishedAt: current.publishedAt,
      channel: isNightlyVersion(current.version) ? "nightly" : "stable",
      notes,
      releaseUrl: defaultReleaseTagUrl(current.version),
    });
  }
  return entries;
}

export function mergeChangelogEntries(options: {
  bundled: readonly ChangelogVersionEntry[];
  remote?: readonly ChangelogVersionEntry[] | null;
  availableUpdate?: {
    version: string;
    notes: string | null;
    publishedAt?: string | null;
    channel: "stable" | "nightly";
    releaseUrl?: string | null;
  } | null;
  currentVersion?: string | null;
  includeNightly?: boolean;
}): ChangelogVersionEntry[] {
  const byVersion = new Map<string, ChangelogVersionEntry>();
  const currentKey = normalizeVersionKey(options.currentVersion);
  const availableKey = normalizeVersionKey(options.availableUpdate?.version);

  for (const entry of options.bundled) {
    const version = normalizeVersionKey(entry.version);
    const notes = stripPlatformNotesSection(entry.notes);
    if (!version || !notes) continue;
    byVersion.set(version, {
      ...entry,
      version,
      notes,
      releaseUrl: entry.releaseUrl || defaultReleaseTagUrl(version),
    });
  }

  if (options.remote) {
    for (const entry of options.remote) {
      const version = normalizeVersionKey(entry.version);
      if (!version) continue;
      const shouldInclude = entry.channel === "stable"
        || options.includeNightly === true
        || (currentKey !== "" && version === currentKey)
        || (availableKey !== "" && version === availableKey);
      if (!shouldInclude) continue;

      const existing = byVersion.get(version);
      const remoteNotes = stripPlatformNotesSection(entry.notes);
      const notes = remoteNotes || existing?.notes || "";
      if (!notes) continue;

      byVersion.set(version, {
        version,
        channel: entry.channel,
        publishedAt: entry.publishedAt?.trim() || existing?.publishedAt || null,
        notes,
        releaseUrl: entry.releaseUrl?.trim() || existing?.releaseUrl || defaultReleaseTagUrl(version),
      });
    }
  }

  if (options.availableUpdate && availableKey) {
    const strippedNotes = stripPlatformNotesSection(options.availableUpdate.notes ?? "");
    if (strippedNotes) {
      const existing = byVersion.get(availableKey);
      byVersion.set(availableKey, {
        version: availableKey,
        channel: options.availableUpdate.channel,
        publishedAt: options.availableUpdate.publishedAt?.trim() || existing?.publishedAt || null,
        notes: strippedNotes,
        releaseUrl: options.availableUpdate.releaseUrl?.trim() || existing?.releaseUrl || defaultReleaseTagUrl(availableKey),
      });
    }
  }

  return Array.from(byVersion.values()).sort((left, right) => {
    const versionDiff = compareReleaseVersions(right.version, left.version);
    if (versionDiff !== 0) return versionDiff;
    const leftTime = left.publishedAt ? Date.parse(left.publishedAt) : NaN;
    const rightTime = right.publishedAt ? Date.parse(right.publishedAt) : NaN;
    if (Number.isFinite(leftTime) && Number.isFinite(rightTime) && leftTime !== rightTime) {
      return rightTime - leftTime;
    }
    return 0;
  });
}

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0 B";
  if (bytes < 1024) return `${Math.round(bytes)} B`;
  if (bytes < 1024 * 1024) return `${Math.round(bytes / 1024)} KB`;
  if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
}

export function formatDownloadSpeed(bytesPerSec: number | null | undefined): string | null {
  if (!bytesPerSec || !Number.isFinite(bytesPerSec) || bytesPerSec <= 0) return null;
  return `${formatBytes(bytesPerSec)}/s`;
}

export function formatPublishDate(iso: string | null | undefined, locale: string): string | null {
  const trimmed = iso?.trim();
  if (!trimmed) return null;
  const bareMatch = BARE_DATE_PATTERN.exec(trimmed);
  if (bareMatch) {
    const utcDate = new Date(Date.UTC(Number(bareMatch[1]), Number(bareMatch[2]) - 1, Number(bareMatch[3])));
    if (!Number.isFinite(utcDate.getTime())) return null;
    try {
      return new Intl.DateTimeFormat(locale || "en-US", { dateStyle: "medium", timeZone: "UTC" }).format(utcDate);
    } catch {
      return new Intl.DateTimeFormat("en-US", { dateStyle: "medium", timeZone: "UTC" }).format(utcDate);
    }
  }
  const timestamp = Date.parse(trimmed);
  if (!Number.isFinite(timestamp)) return null;
  try {
    return new Intl.DateTimeFormat(locale || "en-US", { dateStyle: "medium" }).format(new Date(timestamp));
  } catch {
    return new Intl.DateTimeFormat("en-US", { dateStyle: "medium" }).format(new Date(timestamp));
  }
}

export function formatLastCheckedTime(
  timestamp: number | null | undefined,
  locale: string,
  timeFormat: TimeFormatPreference = currentTimeFormatPreference(),
): string | null {
  if (!timestamp || !Number.isFinite(timestamp) || timestamp <= 0) return null;
  const hourOptions = timeFormatIntlOptions(timeFormat);
  try {
    return new Intl.DateTimeFormat(locale || "en-US", {
      dateStyle: "medium",
      timeStyle: "short",
      ...hourOptions,
    }).format(new Date(timestamp));
  } catch {
    return new Intl.DateTimeFormat("en-US", {
      dateStyle: "medium",
      timeStyle: "short",
      ...hourOptions,
    }).format(new Date(timestamp));
  }
}

export function isNightlyVersion(version: string | null | undefined): boolean {
  return typeof version === "string" && /-nightly\.\d{8}$/.test(version.trim());
}
