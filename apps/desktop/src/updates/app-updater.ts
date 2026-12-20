import { Channel, invoke, isTauri } from "@tauri-apps/api/core";

import {
  defaultReleaseTagUrl,
  isNightlyVersion,
  resolveUpdateErrorKey,
  stripPlatformNotesSection,
  type ChangelogVersionEntry,
} from "./update-notes.ts";

const RELEASE_PAGE_URL = "https://github.com/Dreaminko/VRCS/releases/latest";
const RELEASE_API_BASE = "https://api.github.com/repos/Dreaminko/VRCS/releases/tags";
const RELEASES_API_URL = "https://api.github.com/repos/Dreaminko/VRCS/releases?per_page=15";
const RELEASE_TAG_PATTERN = /^[0-9A-Za-z._-]+$/;
const SAFE_RELEASE_URL_PATTERN = /^https:\/\/github\.com\/Dreaminko\/VRCS\/releases\//i;

export interface AppBuildInfo {
  version: string;
  variant: "standard";
  os?: string;
  arch?: string;
  packageChannel?: "development" | "installer" | "manual" | "system" | "deb" | "rpm" | "appimage" | "app" | "dmg" | "translocated";
  updaterAvailable: boolean;
  canInstall: boolean;
}

export interface AppUpdateMetadata {
  version: string;
  currentVersion: string;
  notes: string | null;
  publishedAt?: string | null;
  channel: "stable" | "nightly";
  releaseTag?: string | null;
  releaseUrl?: string | null;
}

export type UpdateDownloadEvent =
  | { event: "started"; data: { contentLength: number | null } }
  | { event: "progress"; data: { chunkLength: number } }
  | { event: "finished" };

export async function loadAppBuildInfo(): Promise<AppBuildInfo> {
  if (!isTauri()) {
    return { version: "development", variant: "standard", updaterAvailable: false, canInstall: false };
  }
  return invoke<AppBuildInfo>("app_build_info");
}

export async function openReleasePage(url?: string | null): Promise<void> {
  const target = url || RELEASE_PAGE_URL;
  if (isTauri()) {
    await invoke("open_project_link", { target });
    return;
  }
  window.open(target, "_blank", "noopener,noreferrer");
}

export async function checkForAppUpdate(background = false): Promise<AppUpdateMetadata | null> {
  if (!isTauri()) return null;
  return invoke<AppUpdateMetadata | null>("check_for_update", { background });
}

export async function fetchGitHubReleaseNotes(
  tag: string,
  signal?: AbortSignal,
): Promise<string | null> {
  const trimmedTag = tag.trim();
  if (!RELEASE_TAG_PATTERN.test(trimmedTag)) return null;
  try {
    const timeoutSignal = AbortSignal.timeout(8_000);
    const requestSignal = signal ? AbortSignal.any([signal, timeoutSignal]) : timeoutSignal;
    const response = await fetch(`${RELEASE_API_BASE}/${encodeURIComponent(trimmedTag)}`, {
      headers: { Accept: "application/vnd.github+json" },
      signal: requestSignal,
    });
    if (!response.ok) return null;
    const payload: unknown = await response.json();
    if (!payload || typeof payload !== "object") return null;
    const body = (payload as { body?: unknown }).body;
    if (typeof body !== "string") return null;
    const stripped = stripPlatformNotesSection(body);
    return stripped || null;
  } catch {
    return null;
  }
}

export async function fetchGitHubReleases(
  signal?: AbortSignal,
): Promise<ChangelogVersionEntry[] | null> {
  try {
    const timeoutSignal = AbortSignal.timeout(8_000);
    const requestSignal = signal ? AbortSignal.any([signal, timeoutSignal]) : timeoutSignal;
    const response = await fetch(RELEASES_API_URL, {
      headers: { Accept: "application/vnd.github+json" },
      signal: requestSignal,
    });
    if (!response.ok) return null;
    const payload: unknown = await response.json();
    if (!Array.isArray(payload)) return null;

    const entries: ChangelogVersionEntry[] = [];
    for (const item of payload) {
      if (!item || typeof item !== "object") continue;
      const record = item as {
        draft?: unknown;
        prerelease?: unknown;
        tag_name?: unknown;
        name?: unknown;
        body?: unknown;
        published_at?: unknown;
        html_url?: unknown;
      };
      if (record.draft === true) continue;
      if (typeof record.tag_name !== "string") continue;
      const tagName = record.tag_name.trim();
      if (!tagName) continue;

      let version = tagName.replace(/^v(?=\d)/i, "");
      if (/^nightly-/i.test(tagName)) {
        const nameMatch = typeof record.name === "string"
          ? /\b(\d+\.\d+\.\d+-nightly\.\d{8})\b/.exec(record.name)
          : null;
        if (nameMatch) version = nameMatch[1];
      }

      const notes = typeof record.body === "string" ? stripPlatformNotesSection(record.body) : "";
      if (!notes) continue;

      const channel: "stable" | "nightly" =
        record.prerelease === true || isNightlyVersion(version) || /^nightly-/i.test(tagName)
          ? "nightly"
          : "stable";
      const publishedAt = typeof record.published_at === "string" && record.published_at.trim()
        ? record.published_at.trim()
        : null;
      const releaseUrl = typeof record.html_url === "string" && SAFE_RELEASE_URL_PATTERN.test(record.html_url.trim())
        ? record.html_url.trim()
        : defaultReleaseTagUrl(tagName);

      entries.push({ version, publishedAt, channel, notes, releaseUrl });
    }
    return entries;
  } catch {
    return null;
  }
}

export async function downloadAndInstallAppUpdate(
  version: string,
  onEvent: (event: UpdateDownloadEvent) => void,
): Promise<void> {
  if (!isTauri()) return;
  const channel = new Channel<UpdateDownloadEvent>();
  channel.onmessage = onEvent;
  await invoke("download_and_install_update", { version, onEvent: channel });
}

export type UpdatePhase =
  | "idle"
  | "checking"
  | "upToDate"
  | "available"
  | "downloading"
  | "installing"
  | "error";

export function isDevelopmentBuild(buildInfo: AppBuildInfo | null | undefined): boolean {
  return Boolean(buildInfo && (buildInfo.packageChannel === "development" || buildInfo.version === "development"));
}

export function resolveUpdateStatusKey(
  phase: UpdatePhase,
  buildInfo: AppBuildInfo | null | undefined,
  errorCode: string | null | undefined,
): string {
  if (phase === "error") return `updates.errors.${resolveUpdateErrorKey(errorCode)}`;
  if (!buildInfo) return "updates.status.ready";
  if (!buildInfo.updaterAvailable) {
    return isDevelopmentBuild(buildInfo) ? "updates.status.unavailable" : "updates.status.unconfigured";
  }
  if (phase === "checking") return "updates.status.checking";
  if (phase === "upToDate") return "updates.status.upToDate";
  if (phase === "available") return "updates.status.available";
  if (phase === "downloading") return "updates.status.downloading";
  if (phase === "installing") return "updates.status.installing";
  return "updates.status.ready";
}

export function resolveManualUpdatesKey(buildInfo: AppBuildInfo | null | undefined): string | null {
  if (!buildInfo || buildInfo.canInstall !== false || isDevelopmentBuild(buildInfo)) return null;
  if (buildInfo.os === "macos") return "platform.manual_updates_macos";
  if (buildInfo.os === "linux") return "platform.manual_updates";
  return null;
}

export function updaterErrorCode(reason: unknown): string {
  if (typeof reason === "string" && reason.startsWith("update.")) {
    return resolveUpdateErrorKey(reason.slice("update.".length));
  }
  return "failed";
}
