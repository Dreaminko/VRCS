import { invoke, isTauri } from "@tauri-apps/api/core";

import { apiErrorFromResponse } from "./api-error";

interface CoreConnection {
  httpUrl: string;
  wsUrl: string;
  token: string;
}

export type CoreRequestInit = RequestInit & { timeoutMs?: number };

let connection: CoreConnection = {
  httpUrl: "http://127.0.0.1:8766",
  wsUrl: "ws://127.0.0.1:8766/ws",
  token: import.meta.env.VITE_VRCS_SESSION_TOKEN ?? "",
};

const DEFAULT_REQUEST_TIMEOUT_MS = 15_000;

function requestHeaders(initial?: HeadersInit): Headers {
  const headers = new Headers(initial);
  if (!headers.has("Content-Type")) headers.set("Content-Type", "application/json");
  if (connection.token) headers.set("Authorization", `Bearer ${connection.token}`);
  return headers;
}

export async function initializeCoreTransport(): Promise<void> {
  if (isTauri()) {
    connection = await invoke<CoreConnection>("core_connection");
  }
}

async function consumeCoreFetch<T>(
  path: string,
  init: CoreRequestInit | undefined,
  consume: (response: Response) => T | Promise<T>,
): Promise<T> {
  const { timeoutMs = DEFAULT_REQUEST_TIMEOUT_MS, ...fetchInit } = init ?? {};
  const controller = new AbortController();
  const abortFromCaller = () => controller.abort(fetchInit.signal?.reason);
  if (fetchInit.signal?.aborted) abortFromCaller();
  else fetchInit.signal?.addEventListener("abort", abortFromCaller, { once: true });
  const timer = window.setTimeout(
    () => controller.abort(new DOMException("Request timed out", "TimeoutError")),
    timeoutMs,
  );
  try {
    const response = await fetch(`${connection.httpUrl}${path}`, {
      ...fetchInit,
      headers: requestHeaders(fetchInit.headers),
      signal: controller.signal,
    });
    const result = await consume(response);
    controller.signal.throwIfAborted();
    return result;
  } catch (error) {
    // Error-body parsing can swallow aborts; preserve the request's abort reason.
    controller.signal.throwIfAborted();
    throw error;
  } finally {
    window.clearTimeout(timer);
    fetchInit.signal?.removeEventListener("abort", abortFromCaller);
  }
}

export function timedCoreFetch(path: string, init?: CoreRequestInit): Promise<Response> {
  return consumeCoreFetch(path, init, (response) => response);
}

export function rawCoreFetch(path: string, init?: RequestInit): Promise<Response> {
  return fetch(`${connection.httpUrl}${path}`, {
    ...init,
    headers: requestHeaders(init?.headers),
  });
}

export async function request<T>(path: string, init?: CoreRequestInit): Promise<T> {
  return consumeCoreFetch(path, init, async (response) => {
    if (!response.ok) throw await apiErrorFromResponse(response);
    return (await response.json()) as T;
  });
}

export interface CoreSseEvent {
  event: string;
  data: string;
}

export async function streamCoreSse(
  path: string,
  init: CoreRequestInit | undefined,
  onEvent: (event: CoreSseEvent) => void,
): Promise<void> {
  const { timeoutMs = DEFAULT_REQUEST_TIMEOUT_MS, ...fetchInit } = init ?? {};
  const controller = new AbortController();
  const abortFromCaller = () => controller.abort(fetchInit.signal?.reason);
  if (fetchInit.signal?.aborted) abortFromCaller();
  else fetchInit.signal?.addEventListener("abort", abortFromCaller, { once: true });

  let timer = 0;
  const resetTimer = () => {
    window.clearTimeout(timer);
    timer = window.setTimeout(
      () => controller.abort(new DOMException("Request timed out", "TimeoutError")),
      timeoutMs,
    );
  };
  resetTimer();

  const headers = requestHeaders(fetchInit.headers);
  if (!headers.has("Accept")) headers.set("Accept", "text/event-stream");

  try {
    const response = await fetch(`${connection.httpUrl}${path}`, {
      ...fetchInit,
      headers,
      signal: controller.signal,
    });
    if (!response.ok) throw await apiErrorFromResponse(response);
    if (!response.body) return;

    const reader = response.body.getReader();
    const decoder = new TextDecoder("utf-8");
    let buffer = "";

    const flush = (final: boolean) => {
      const blocks = buffer.split(/\r?\n\r?\n/);
      buffer = final ? "" : (blocks.pop() ?? "");
      for (const block of blocks) {
        if (!block.trim()) continue;
        let event = "message";
        const dataLines: string[] = [];
        for (const line of block.split(/\r?\n/)) {
          if (line.startsWith(":")) continue;
          if (line.startsWith("event:")) event = line.slice(6).trim() || "message";
          else if (line.startsWith("data:")) dataLines.push(line.slice(5).replace(/^ /, ""));
        }
        if (dataLines.length > 0) onEvent({ event, data: dataLines.join("\n") });
      }
    };

    try {
      while (true) {
        const { done, value } = await reader.read();
        if (done) break;
        resetTimer();
        buffer += decoder.decode(value, { stream: true });
        flush(false);
      }
      buffer += decoder.decode();
      flush(true);
      controller.signal.throwIfAborted();
    } finally {
      reader.releaseLock();
    }
  } catch (error) {
    controller.signal.throwIfAborted();
    throw error;
  } finally {
    window.clearTimeout(timer);
    fetchInit.signal?.removeEventListener("abort", abortFromCaller);
  }
}

export function coreWebSocketUrl(): string {
  const url = new URL(connection.wsUrl);
  if (connection.token) url.searchParams.set("token", connection.token);
  return url.toString();
}
