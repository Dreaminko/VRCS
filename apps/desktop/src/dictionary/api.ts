import { ApiError, apiErrorFromResponse } from "../core-client/api-error";
import { request, timedCoreFetch } from "../core-client/transport";
import type { DictionaryEntry, DictionaryImportProgress, DictionarySource } from "./types";

const DICTIONARY_IMPORT_TIMEOUT_MS = 120_000;

function dictionaryImportId(): string {
  if (typeof crypto.randomUUID === "function") return crypto.randomUUID();
  return `${Date.now().toString(36)}-${Math.random().toString(36).slice(2)}`;
}

function delay(milliseconds: number, signal?: AbortSignal): Promise<void> {
  if (signal?.aborted) return Promise.resolve();
  return new Promise((resolve) => {
    const onAbort = () => {
      window.clearTimeout(timer);
      resolve();
    };
    const timer = window.setTimeout(() => {
      signal?.removeEventListener("abort", onAbort);
      resolve();
    }, milliseconds);
    signal?.addEventListener("abort", onAbort, { once: true });
  });
}

export const dictionaryApi = {
  lookup: (term: string, signal?: AbortSignal) => request<DictionaryEntry[]>(
    `/api/dictionary?q=${encodeURIComponent(term)}`,
    { signal },
  ),
  dictionaries: () => request<DictionarySource[]>("/api/dictionaries"),
  importDictionary: async (file: File, onProgress?: (progress: number) => void) => {
    const importId = dictionaryImportId();
    let finished = false;
    const pollController = new AbortController();
    onProgress?.(0);
    const polling = (async () => {
      while (!finished && !pollController.signal.aborted) {
        try {
          const status = await request<DictionaryImportProgress>(
            `/api/dictionaries/import/${encodeURIComponent(importId)}`,
            { signal: pollController.signal },
          );
          onProgress?.(Math.max(0, Math.min(1, status.progress)));
        } catch {
          // The progress endpoint can briefly return 404 before Core registers the uploaded job.
        }
        if (finished || pollController.signal.aborted) break;
        await delay(100, pollController.signal);
      }
    })();
    try {
      const response = await timedCoreFetch("/api/dictionaries/import", {
        method: "POST",
        headers: {
          "Content-Type": "application/zip",
          "X-VRCS-Import-Id": importId,
        },
        body: file,
        timeoutMs: DICTIONARY_IMPORT_TIMEOUT_MS,
      });
      if (!response.ok) throw await apiErrorFromResponse(response);
      onProgress?.(1);
      try {
        return (await response.json()) as DictionarySource;
      } catch (error) {
        if (error instanceof SyntaxError) {
          throw new ApiError({
            code: "http.unexpected_response",
            params: { status: response.status },
            detail: error.message,
            status: response.status,
          });
        }
        throw error;
      }
    } finally {
      finished = true;
      pollController.abort();
      await polling;
    }
  },
  deleteDictionary: (id: number) => request<{ deleted: boolean }>(
    `/api/dictionaries/${id}`,
    { method: "DELETE" },
  ),
};
