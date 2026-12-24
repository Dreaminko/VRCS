import assert from "node:assert/strict";
import test from "node:test";

import {
  clearAllRuntimeErrors,
  clearRuntimeErrorSource,
  createRuntimeErrorState,
  dismissLatestRuntimeError,
  latestRuntimeError,
  normalizeRuntimeErrorSource,
  reportRuntimeErrorEntry,
  runtimeErrorSuppressionKey,
  suppressLatestRuntimeError,
} from "../src/core-client/runtime-errors.ts";

test("suppressLatestRuntimeError dismisses the error and mutes repeated occurrences for the session", () => {
  let state = createRuntimeErrorState();
  const entry = {
    message: "Audio capture device disconnected.",
    code: "audio.device_unavailable",
  };

  state = reportRuntimeErrorEntry(state, "capture", entry);
  assert.equal(latestRuntimeError(state)?.message, entry.message);

  // Regular dismiss does NOT suppress subsequent occurrences.
  state = dismissLatestRuntimeError(state);
  assert.equal(latestRuntimeError(state), null);
  state = reportRuntimeErrorEntry(state, "capture", entry);
  assert.equal(latestRuntimeError(state)?.message, entry.message);

  // Suppressing for the session dismisses and ignores future identical reports.
  state = suppressLatestRuntimeError(state);
  assert.equal(latestRuntimeError(state), null);
  state = reportRuntimeErrorEntry(state, "capture", { ...entry });
  assert.equal(latestRuntimeError(state), null);
});

test("suppressLatestRuntimeError allows different errors (message, code, or source) to display normally", () => {
  let state = createRuntimeErrorState();
  const original = {
    message: "Cloud ASR disconnected.",
    code: "asr.cloud_disconnected",
  };

  state = reportRuntimeErrorEntry(state, "stream:speaker", original);
  state = suppressLatestRuntimeError(state);
  assert.equal(latestRuntimeError(state), null);

  // Different message on same source surfaces normally.
  state = reportRuntimeErrorEntry(state, "stream:speaker", {
    message: "Free tier quota exhausted.",
    code: "alibaba.free_tier_exhausted",
  });
  assert.equal(latestRuntimeError(state)?.code, "alibaba.free_tier_exhausted");

  // Different source with same message surfaces normally.
  state = dismissLatestRuntimeError(state);
  state = reportRuntimeErrorEntry(state, "stream:microphone", original);
  assert.equal(latestRuntimeError(state)?.message, original.message);

  // Original muted source + error stays suppressed.
  state = dismissLatestRuntimeError(state);
  state = reportRuntimeErrorEntry(state, "stream:speaker", original);
  assert.equal(latestRuntimeError(state), null);
});

test("suppression normalizes per-item numeric sources and removes queued duplicates", () => {
  assert.equal(normalizeRuntimeErrorSource("translation:101"), "translation");
  assert.equal(normalizeRuntimeErrorSource("stream:speaker"), "stream:speaker");
  assert.equal(
    runtimeErrorSuppressionKey("translation:101", { code: "translation.request_failed", message: "Quota exceeded" }),
    runtimeErrorSuppressionKey("translation:202", { code: "translation.request_failed", message: "Quota exceeded" }),
  );

  let state = createRuntimeErrorState();
  const unrelated = { message: "Window resize failed.", code: "window.resize" };
  const translationFailure = { message: "Translation failed.", code: "translation.request_failed" };

  state = reportRuntimeErrorEntry(state, "window", unrelated);
  state = reportRuntimeErrorEntry(state, "translation:101", translationFailure);
  state = reportRuntimeErrorEntry(state, "translation:102", translationFailure);

  // Suppressing translation:102 also clears queued translation:101 while keeping unrelated errors.
  state = suppressLatestRuntimeError(state);
  assert.equal(latestRuntimeError(state)?.message, unrelated.message);

  // Future translation failures for other subtitle IDs stay muted.
  state = reportRuntimeErrorEntry(state, "translation:103", translationFailure);
  assert.equal(latestRuntimeError(state)?.message, unrelated.message);
});

test("clearing active errors preserves session suppressions", () => {
  let state = createRuntimeErrorState();
  const entry = { message: "Core disconnected.", code: "core.connect" };

  state = reportRuntimeErrorEntry(state, "core", entry);
  state = suppressLatestRuntimeError(state);
  state = clearRuntimeErrorSource(state, "core");
  state = clearAllRuntimeErrors(state);

  state = reportRuntimeErrorEntry(state, "core", entry);
  assert.equal(latestRuntimeError(state), null);
});
