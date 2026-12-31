import type { TFunction } from "i18next";

export const COMPANION_HEADERS: Readonly<Record<string, string>> = {
  "Content-Type": "application/json",
  "X-VRCS-Companion": "1",
};

export type ApiRequestResult<T> =
  | {
      kind: "ok";
      status: number;
      data: T;
    }
  | {
      kind: "http";
      status: number;
      code: string | null;
      detail: string | null;
      rawBody: string;
    }
  | {
      kind: "network";
      error: unknown;
    }
  | {
      kind: "parse";
      status: number;
      rawBody: string;
      error: unknown;
    };

export type LanApiErrorResult = Exclude<ApiRequestResult<unknown>, { kind: "ok" }>;

const LAN_API_ERROR_CODE_KEYS: Readonly<Record<string, string>> = {
  "settings.stale": "lanDisplay.settingsStaleReloaded",
};

export async function apiFetch(path: string, options: RequestInit = {}): Promise<Response> {
  const headers: Record<string, string> = {};
  if (options.headers) {
    const incoming = new Headers(options.headers);
    incoming.forEach((value, key) => {
      headers[key] = value;
    });
  }
  if (options.method && options.method !== "GET" && options.method !== "HEAD") {
    Object.assign(headers, COMPANION_HEADERS);
  }
  return fetch(path, {
    ...options,
    headers,
    credentials: "same-origin",
  });
}

function extractErrorPayloadFields(rawBody: string): { code: string | null; detail: string | null } {
  const trimmed = rawBody.trim();
  if (!trimmed) return { code: null, detail: null };
  try {
    const parsed: unknown = JSON.parse(trimmed);
    if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
      return { code: null, detail: null };
    }
    const record = parsed as Record<string, unknown>;
    const code = typeof record.code === "string" && record.code.trim() ? record.code.trim() : null;
    const detail =
      typeof record.detail === "string" && record.detail.trim() ? record.detail.trim() : null;
    return { code, detail };
  } catch {
    return { code: null, detail: null };
  }
}

export async function apiRequestJson<T = Record<string, unknown>>(
  path: string,
  options: RequestInit = {},
): Promise<ApiRequestResult<T>> {
  let res: Response;
  try {
    res = await apiFetch(path, options);
  } catch (error) {
    return { kind: "network", error };
  }

  let rawBody = "";
  try {
    rawBody = await res.text();
  } catch (error) {
    if (!res.ok) {
      return {
        kind: "http",
        status: res.status,
        code: null,
        detail: null,
        rawBody: "",
      };
    }
    return { kind: "network", error };
  }

  if (!res.ok) {
    const { code, detail } = extractErrorPayloadFields(rawBody);
    return {
      kind: "http",
      status: res.status,
      code,
      detail,
      rawBody,
    };
  }

  if (res.status === 204 || !rawBody.trim()) {
    return {
      kind: "ok",
      status: res.status,
      data: {} as T,
    };
  }

  try {
    const data = JSON.parse(rawBody) as T;
    return {
      kind: "ok",
      status: res.status,
      data,
    };
  } catch (error) {
    return {
      kind: "parse",
      status: res.status,
      rawBody,
      error,
    };
  }
}

export function resolveLanApiError(
  result: LanApiErrorResult,
  t: TFunction,
  fallbackKey: string,
): string {
  if (result.kind === "network") {
    return t("lanDisplay.disconnected");
  }
  if (result.kind === "http") {
    if (result.code && Object.prototype.hasOwnProperty.call(LAN_API_ERROR_CODE_KEYS, result.code)) {
      return t(LAN_API_ERROR_CODE_KEYS[result.code]!);
    }
    if (result.detail) {
      return result.detail;
    }
    if (result.status === 429) {
      return t("lanDisplay.authRateLimited");
    }
    return t(fallbackKey);
  }
  return t(fallbackKey);
}

export function consumeHashQrKey(): string | null {
  const hash = window.location.hash || "";
  if (!hash.startsWith("#")) return null;
  const params = new URLSearchParams(hash.slice(1));
  const key = params.get("key");
  if (key) {
    history.replaceState(null, "", window.location.pathname + window.location.search);
  }
  return key;
}

export async function copyTextUniversal(text: string): Promise<boolean> {
  if (!text) return false;
  if (navigator.clipboard && typeof navigator.clipboard.writeText === "function") {
    try {
      await navigator.clipboard.writeText(text);
      return true;
    } catch {
      // Fall back for non-HTTPS LAN origins
    }
  }
  try {
    const active = document.activeElement as HTMLElement | null;
    const ta = document.createElement("textarea");
    ta.value = text;
    ta.setAttribute("readonly", "");
    ta.className = "sr-only";
    document.body.appendChild(ta);
    ta.focus();
    ta.select();
    ta.setSelectionRange(0, text.length);
    const ok = document.execCommand("copy");
    document.body.removeChild(ta);
    if (active && typeof active.focus === "function") {
      active.focus();
    }
    return ok;
  } catch {
    return false;
  }
}

export class WakeLockController {
  private sentinel: WakeLockSentinel | null = null;
  private fallbackVideo: HTMLVideoElement | null = null;
  private active = false;

  isActive(): boolean {
    return this.active;
  }

  async setEnabled(enable: boolean): Promise<boolean> {
    if (!enable) {
      this.active = false;
      if (this.sentinel) {
        try {
          await this.sentinel.release();
        } catch {
          // Ignore release failures
        }
        this.sentinel = null;
      }
      if (this.fallbackVideo) {
        try {
          this.fallbackVideo.pause();
        } catch {
          // Ignore pause failures
        }
      }
      return false;
    }

    if (navigator.wakeLock && typeof navigator.wakeLock.request === "function") {
      try {
        this.sentinel = await navigator.wakeLock.request("screen");
        this.sentinel.addEventListener("release", () => {
          this.sentinel = null;
        });
        this.active = true;
        return true;
      } catch {
        // Fall through to silent canvas stream fallback on plain HTTP
      }
    }

    try {
      if (!this.fallbackVideo) {
        const canvas = document.createElement("canvas");
        canvas.width = 2;
        canvas.height = 2;
        const ctx = canvas.getContext("2d");
        if (ctx) ctx.fillRect(0, 0, 2, 2);
        const video = document.createElement("video");
        video.muted = true;
        video.loop = true;
        video.playsInline = true;
        video.setAttribute("playsinline", "");
        video.className = "wakelock-fallback-video";
        const captureFn = (canvas as HTMLCanvasElement & { captureStream?: (fps?: number) => MediaStream }).captureStream;
        if (typeof captureFn === "function") {
          video.srcObject = captureFn.call(canvas, 1);
        }
        document.body.appendChild(video);
        this.fallbackVideo = video;
      }
      await this.fallbackVideo.play();
      this.active = true;
    } catch {
      this.active = false;
    }
    return this.active;
  }

  async reacquireIfNeeded(): Promise<void> {
    if (this.active && !this.sentinel && navigator.wakeLock) {
      try {
        this.sentinel = await navigator.wakeLock.request("screen");
      } catch {
        // Ignore reacquire failure
      }
    }
  }
}
