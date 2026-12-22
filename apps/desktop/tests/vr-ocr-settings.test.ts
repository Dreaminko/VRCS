import assert from "node:assert/strict";
import test from "node:test";

import {
  DEFAULT_OCR_SETTINGS,
  DEFAULT_VR_OVERLAY_SETTINGS,
  diagnoseOcrReadiness,
  isOcrReady,
  ocrModelDownloadProgressPercent,
  patchOcr,
} from "../src/settings/vr-overlay-settings.ts";
import type { ApiProfileView } from "../src/providers/types.ts";
import type { Settings } from "../src/settings/types.ts";

test("OCR defaults use original-position display while allowing independent desktop and wrist choices", () => {
  const settings = { vr_overlay: DEFAULT_VR_OVERLAY_SETTINGS, ocr: DEFAULT_OCR_SETTINGS } as Settings;
  assert.equal(settings.ocr.display_mode, "stereo");
  assert.equal(settings.ocr.desktop_enabled, false);
  assert.equal(settings.ocr.shortcut, "Ctrl+Alt+O");
  const patched = patchOcr(settings, { display_mode: "wrist", desktop_enabled: true });
  assert.equal(patched.ocr.display_mode, "wrist");
  assert.equal(patched.ocr.desktop_enabled, true);
  assert.equal(patched.ocr.enabled, false);
  assert.equal(patched.vr_overlay, settings.vr_overlay);
  assert.equal(settings.ocr.desktop_enabled, false);
});

test("OCR master switch preserves mode preferences and recognition settings", () => {
  const settings = { ocr: { ...DEFAULT_OCR_SETTINGS, enabled: true, desktop_enabled: true } } as Settings;
  assert.equal(DEFAULT_OCR_SETTINGS.master_enabled, true);
  const disabled = patchOcr(settings, { master_enabled: false });
  assert.deepEqual(disabled.ocr, { ...settings.ocr, master_enabled: false });
  const enabled = patchOcr(disabled, { master_enabled: true });
  assert.deepEqual(enabled.ocr, settings.ocr);
  assert.equal(settings.ocr.master_enabled, true);
});

test("OCR requires prepared local models", () => {
  assert.equal(isOcrReady("ready"), true);
  for (const state of [undefined, "missing", "downloading", "error"] as const) {
    assert.equal(isOcrReady(state), false);
  }
});

test("OCR acceleration is opt-in", () => {
  const settings = { ocr: DEFAULT_OCR_SETTINGS } as Settings;
  assert.equal(settings.ocr.device, "cpu");
  assert.equal(settings.ocr.keep_loaded, false);
  const patched = patchOcr(settings, { device: "directml", keep_loaded: true });
  assert.equal(patched.ocr.device, "directml");
  assert.equal(patched.ocr.keep_loaded, true);
  assert.equal(settings.ocr.device, "cpu");
  assert.equal(settings.ocr.keep_loaded, false);
});

test("OCR wrist defaults have their own readable appearance and position", () => {
  assert.equal(DEFAULT_OCR_SETTINGS.wrist?.font_size_px, 32);
  assert.equal(DEFAULT_OCR_SETTINGS.wrist?.width_m, 0.32);
  assert.equal(DEFAULT_OCR_SETTINGS.wrist?.hand, "left");
  const settings = { vr_overlay: DEFAULT_VR_OVERLAY_SETTINGS, ocr: DEFAULT_OCR_SETTINGS } as Settings;
  const patched = patchOcr(settings, { wrist: { ...DEFAULT_OCR_SETTINGS.wrist!, width_m: 0.48 } });
  assert.equal(patched.ocr.wrist?.width_m, 0.48);
  assert.equal(settings.ocr.wrist?.width_m, 0.32);
  assert.equal(patched.vr_overlay.wrist.width_m, 0.32);
});

test("diagnoseOcrReadiness classifies local and vision OCR unavailability reasons", () => {
  const visionProfile = {
    id: "vision-profile",
    name: "Vision",
    provider: "openai",
    enabled_capabilities: ["image_understanding"],
    capabilities: { supports_image_understanding: true },
  } as unknown as ApiProfileView;
  const textOnlyProfile = {
    id: "text-profile",
    name: "Text",
    provider: "openai",
    enabled_capabilities: ["text_translation"],
    capabilities: { supports_image_understanding: false },
  } as unknown as ApiProfileView;

  assert.equal(
    diagnoseOcrReadiness({
      config: DEFAULT_OCR_SETTINGS,
      models: null,
      loading: true,
      error: "",
      profiles: [],
    }),
    "loading",
  );
  assert.equal(
    diagnoseOcrReadiness({
      config: DEFAULT_OCR_SETTINGS,
      models: null,
      loading: false,
      error: "Request failed",
      profiles: [],
    }),
    "model_status_error",
  );
  assert.equal(
    diagnoseOcrReadiness({
      config: DEFAULT_OCR_SETTINGS,
      models: { state: "missing", downloaded_bytes: 0, total_bytes: 100, error: null },
      loading: false,
      error: "",
      profiles: [],
    }),
    "local_model_missing",
  );
  assert.equal(
    diagnoseOcrReadiness({
      config: DEFAULT_OCR_SETTINGS,
      models: { state: "downloading", downloaded_bytes: 25, total_bytes: 100, error: null },
      loading: false,
      error: "",
      profiles: [],
    }),
    "local_model_downloading",
  );
  assert.equal(
    diagnoseOcrReadiness({
      config: DEFAULT_OCR_SETTINGS,
      models: { state: "error", downloaded_bytes: 0, total_bytes: 100, error: "Corrupt" },
      loading: false,
      error: "",
      profiles: [],
    }),
    "local_model_error",
  );
  assert.equal(
    diagnoseOcrReadiness({
      config: DEFAULT_OCR_SETTINGS,
      models: { state: "ready", downloaded_bytes: 100, total_bytes: 100, error: null },
      loading: false,
      error: "",
      profiles: [],
    }),
    null,
  );
  assert.equal(
    diagnoseOcrReadiness({
      config: { ...DEFAULT_OCR_SETTINGS, use_vision_model: true },
      models: null,
      loading: true,
      error: "",
      profiles: [textOnlyProfile],
      visionDefault: { profile_id: "text-profile", model: "gpt-5-mini" },
    }),
    "vision_model_missing",
  );
  assert.equal(
    diagnoseOcrReadiness({
      config: { ...DEFAULT_OCR_SETTINGS, use_vision_model: true },
      models: null,
      loading: true,
      error: "",
      profiles: [visionProfile],
      visionDefault: { profile_id: "vision-profile", model: "gpt-5-mini" },
    }),
    null,
  );
});

test("ocrModelDownloadProgressPercent clamps and rounds download progress safely", () => {
  assert.equal(ocrModelDownloadProgressPercent(null), 0);
  assert.equal(ocrModelDownloadProgressPercent({ state: "downloading", downloaded_bytes: 0, total_bytes: 0, error: null }), 0);
  assert.equal(ocrModelDownloadProgressPercent({ state: "downloading", downloaded_bytes: 33, total_bytes: 100, error: null }), 33);
  assert.equal(ocrModelDownloadProgressPercent({ state: "downloading", downloaded_bytes: 150, total_bytes: 100, error: null }), 100);
});
