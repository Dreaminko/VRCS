import assert from "node:assert/strict";
import test from "node:test";

import {
  canContinueCloudRecognition,
  canContinueMicrophoneStep,
  hasRecognitionProfileCredential,
  runGuardedDeviceRefresh,
} from "../src/onboarding/onboarding-helpers.ts";
import type { ApiProfileView } from "../src/providers/types.ts";

function makeProfile({
  requiresApiKey,
  configured,
}: {
  requiresApiKey: boolean;
  configured: boolean;
}): Pick<ApiProfileView, "capabilities" | "credential"> {
  return {
    capabilities: {
      supports_streaming: false,
      supports_model_listing: true,
      requires_api_key: requiresApiKey,
      is_local: !requiresApiKey,
      supports_context: false,
      supports_translation: false,
      supports_asr: true,
      supports_text_generation: false,
      supports_image_understanding: false,
      supports_custom_translation_language: false,
      supported_languages: [],
    },
    credential: {
      configured,
      stored_configured: configured,
      environment_override: false,
      storage_available: true,
      reason_code: null,
      source: configured ? "credential_manager" : null,
    },
  };
}

test("keyless ASR profile satisfies credential check and can continue once cloudReady is true", () => {
  const keyless = makeProfile({ requiresApiKey: false, configured: false });
  assert.equal(hasRecognitionProfileCredential(keyless), true);
  assert.equal(canContinueCloudRecognition(keyless, false), false);
  assert.equal(canContinueCloudRecognition(keyless, true), true);
});

test("keyed ASR profile requires configured credential and cloudReady to continue", () => {
  const unconfigured = makeProfile({ requiresApiKey: true, configured: false });
  assert.equal(hasRecognitionProfileCredential(unconfigured), false);
  assert.equal(canContinueCloudRecognition(unconfigured, false), false);
  assert.equal(canContinueCloudRecognition(unconfigured, true), false);

  const configured = makeProfile({ requiresApiKey: true, configured: true });
  assert.equal(hasRecognitionProfileCredential(configured), true);
  assert.equal(canContinueCloudRecognition(configured, false), false);
  assert.equal(canContinueCloudRecognition(configured, true), true);
});

test("undefined ASR profile cannot continue even when cloudReady is true", () => {
  assert.equal(hasRecognitionProfileCredential(undefined), false);
  assert.equal(canContinueCloudRecognition(undefined, false), false);
  assert.equal(canContinueCloudRecognition(undefined, true), false);
});

test("runGuardedDeviceRefresh ignores overlapping calls and resets refreshing state on completion", async () => {
  const pendingRef = { current: false };
  const states: boolean[] = [];
  let clearCount = 0;
  let refreshCalls = 0;
  let errorCalls = 0;
  let resolveRefresh!: () => void;

  const onRefreshDevices = () => {
    refreshCalls += 1;
    return new Promise<void>((resolve) => {
      resolveRefresh = resolve;
    });
  };

  const first = runGuardedDeviceRefresh(pendingRef, {
    onRefreshDevices,
    setRefreshingDevices: (value) => states.push(value),
    clearMessage: () => { clearCount += 1; },
    showError: () => { errorCalls += 1; },
  });
  const duplicate = runGuardedDeviceRefresh(pendingRef, {
    onRefreshDevices,
    setRefreshingDevices: (value) => states.push(value),
    clearMessage: () => { clearCount += 1; },
    showError: () => { errorCalls += 1; },
  });

  assert.equal(await duplicate, false);
  assert.equal(refreshCalls, 1);
  assert.equal(clearCount, 1);
  assert.equal(pendingRef.current, true);
  assert.deepEqual(states, [true]);

  resolveRefresh();
  assert.equal(await first, true);
  assert.equal(pendingRef.current, false);
  assert.equal(errorCalls, 0);
  assert.deepEqual(states, [true, false]);
});

test("runGuardedDeviceRefresh reports errors and clears refreshing state so retries work", async () => {
  const pendingRef = { current: false };
  const states: boolean[] = [];
  const errors: Array<{ reason: unknown; fallbackKey?: string }> = [];
  const recordError = (reason: unknown, fallbackKey?: string) => {
    errors.push({ reason, fallbackKey });
  };
  const failure = new Error("device scan failed");

  const failed = await runGuardedDeviceRefresh(pendingRef, {
    onRefreshDevices: async () => { throw failure; },
    setRefreshingDevices: (value) => states.push(value),
    clearMessage: () => undefined,
    showError: recordError,
  });

  assert.equal(failed, false);
  assert.equal(pendingRef.current, false);
  assert.deepEqual(states, [true, false]);
  assert.deepEqual(errors, [{ reason: failure, fallbackKey: "errors.audio.devices" }]);

  let retried = false;
  const succeeded = await runGuardedDeviceRefresh(pendingRef, {
    onRefreshDevices: async () => { retried = true; },
    setRefreshingDevices: (value) => states.push(value),
    clearMessage: () => undefined,
    showError: recordError,
  });

  assert.equal(succeeded, true);
  assert.equal(retried, true);
  assert.equal(pendingRef.current, false);
  assert.deepEqual(states, [true, false, true, false]);
});

test("canContinueMicrophoneStep requires review when microphone is supported and enabled", () => {
  assert.equal(canContinueMicrophoneStep({
    audioReady: true,
    microphoneMode: "default",
    microphoneReviewed: false,
    microphoneSupported: true,
  }), false);
  assert.equal(canContinueMicrophoneStep({
    audioReady: true,
    microphoneMode: "device",
    microphoneReviewed: true,
    microphoneSupported: true,
  }), true);
  assert.equal(canContinueMicrophoneStep({
    audioReady: true,
    microphoneMode: "default",
    microphoneReviewed: false,
    microphoneSupported: undefined,
  }), false);
});

test("canContinueMicrophoneStep allows advancing when microphone is unsupported or disabled if audio is ready", () => {
  assert.equal(canContinueMicrophoneStep({
    audioReady: true,
    microphoneMode: "default",
    microphoneReviewed: false,
    microphoneSupported: false,
  }), true);
  assert.equal(canContinueMicrophoneStep({
    audioReady: true,
    microphoneMode: "disabled",
    microphoneReviewed: false,
    microphoneSupported: true,
  }), true);
  assert.equal(canContinueMicrophoneStep({
    audioReady: false,
    microphoneMode: "default",
    microphoneReviewed: true,
    microphoneSupported: false,
  }), false);
  assert.equal(canContinueMicrophoneStep({
    audioReady: false,
    microphoneMode: "disabled",
    microphoneReviewed: true,
    microphoneSupported: true,
  }), false);
});
