export const COMPANION_HEADERS: Readonly<Record<string, string>> = {
  "Content-Type": "application/json",
  "X-VRCS-Companion": "1",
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
