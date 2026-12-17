import { DEFAULT_FEATURE_SETTINGS } from "../src/settings/feature-availability.ts";
import assert from "node:assert/strict";
import test from "node:test";

import {
  DEFAULT_VR_OVERLAY_HEADSET_SETTINGS,
  DEFAULT_VR_OVERLAY_SETTINGS,
  DEFAULT_OCR_SETTINGS,
  DEFAULT_OCR_WRIST_SETTINGS,
  DEFAULT_VR_OVERLAY_WRIST_SETTINGS,
  DEFAULT_WRIST_MENU_ITEMS,
  MAX_WRIST_MENU_ITEMS,
  VR_OVERLAY_POSITION_SLIDER_RANGES,
  insertWristMenuItem,
  moveWristMenuItem,
  normalizeWristMenuItems,
  patchVrOverlay,
  patchOcr,
  patchVrOverlayHeadset,
  patchVrOverlayWrist,
  patchVrOverlayWristMenu,
  removeWristMenuItem,
  resetVrOverlayHeadset,
  resetVrOverlayWrist,
  setVrOverlayHeadsetDisplaySeconds,
} from "../src/settings/vr-overlay-settings.ts";
import type { Settings } from "../src/settings/types.ts";
import {
  getVrOverlayStatus,
  hideVrOverlaySample,
  listenVrOverlayStatus,
  openVrOcrBindings,
  retryVrOverlay,
  showVrOverlaySample,
  UNSUPPORTED_VR_OVERLAY_STATUS,
  VR_OVERLAY_STATUS_EVENT,
} from "../src/integrations/vr-overlay-native.ts";

const settings = {
  schema_version: 37,
  vrchat_chatbox: { enabled: false },
  conversation_titles: { auto_generate: false, profile_id: null, model: "", output_language: "auto" },
  features: { ...DEFAULT_FEATURE_SETTINGS },
  vr_overlay: DEFAULT_VR_OVERLAY_SETTINGS,
  ocr: DEFAULT_OCR_SETTINGS,
} as unknown as Settings;

test("VR Overlay defaults keep OCR settings separate", () => {
  assert.deepEqual(Object.keys(DEFAULT_VR_OVERLAY_SETTINGS).sort(), [
    "backend",
    "enabled",
    "headset",
    "translation_display",
    "wrist",
    "wrist_menu",
  ]);
  assert.equal(DEFAULT_VR_OVERLAY_SETTINGS.translation_display, "all_languages");
  assert.equal(DEFAULT_OCR_SETTINGS.enabled, false);
  assert.equal(DEFAULT_OCR_SETTINGS.device, "cpu");
  assert.deepEqual(Object.keys(DEFAULT_VR_OVERLAY_HEADSET_SETTINGS).sort(), [
    "background_opacity",
    "display_seconds",
    "distance_m",
    "enabled",
    "fade_seconds",
    "font_size_px",
    "include_chatbox",
    "include_microphone",
    "include_speaker",
    "lines_per_language",
    "offset_x_m",
    "offset_y_m",
    "opacity",
    "pitch_deg",
    "roll_deg",
    "show_partials",
    "show_translation_partials",
    "vr_drag_edit_enabled",
    "width_m",
    "yaw_deg",
  ]);
  assert.equal(DEFAULT_VR_OVERLAY_HEADSET_SETTINGS.show_partials, true);
  assert.equal(DEFAULT_VR_OVERLAY_HEADSET_SETTINGS.show_translation_partials, true);
  assert.equal(DEFAULT_VR_OVERLAY_HEADSET_SETTINGS.include_speaker, true);
  assert.equal(DEFAULT_VR_OVERLAY_HEADSET_SETTINGS.include_microphone, true);
  assert.equal(DEFAULT_VR_OVERLAY_HEADSET_SETTINGS.include_chatbox, false);
  assert.equal(DEFAULT_VR_OVERLAY_WRIST_SETTINGS.show_partials, true);
  assert.equal(DEFAULT_VR_OVERLAY_WRIST_SETTINGS.show_translation_partials, true);
  assert.equal(DEFAULT_VR_OVERLAY_WRIST_SETTINGS.include_speaker, true);
  assert.equal(DEFAULT_VR_OVERLAY_WRIST_SETTINGS.include_microphone, true);
  assert.equal(DEFAULT_VR_OVERLAY_WRIST_SETTINGS.include_chatbox, false);
  assert.equal(DEFAULT_VR_OVERLAY_WRIST_SETTINGS.idle_hide_seconds, 15);
  assert.equal(DEFAULT_VR_OVERLAY_WRIST_SETTINGS.follow_view, false);
  assert.equal(DEFAULT_VR_OVERLAY_HEADSET_SETTINGS.opacity, 0.9);
  assert.equal(DEFAULT_VR_OVERLAY_WRIST_SETTINGS.opacity, 0.9);
  assert.equal(DEFAULT_OCR_WRIST_SETTINGS.opacity, 0.9);
  for (const [kind, defaults] of [
    ["headset", DEFAULT_VR_OVERLAY_HEADSET_SETTINGS],
    ["wrist", DEFAULT_VR_OVERLAY_WRIST_SETTINGS],
  ] as const) {
    assert.equal(Math.round(((defaults.opacity - 0.1) / 0.05) * 1e6) % 1e6, 0, `${kind} opacity aligns with 0.05 step`);
    for (const [field, { min, max, step }] of Object.entries(VR_OVERLAY_POSITION_SLIDER_RANGES[kind])) {
      const value = (defaults as unknown as Record<string, number>)[field];
      assert.ok(value >= min && value <= max, `${kind}.${field} in range`);
      assert.equal(Math.round(((max - min) / step) * 1e6) % 1e6, 0, `${kind}.${field} range aligns with step`);
      assert.equal(Math.round(((value - min) / step) * 1e6) % 1e6, 0, `${kind}.${field} default aligns with step`);
    }
  }
  assert.deepEqual(Object.keys(DEFAULT_VR_OVERLAY_WRIST_SETTINGS).sort(), [
    "anchor_mode",
    "background_opacity",
    "dominant_hand",
    "enabled",
    "follow_view",
    "font_size_px",
    "hand",
    "idle_hide_seconds",
    "include_chatbox",
    "include_microphone",
    "include_speaker",
    "max_entries",
    "offset_x_m",
    "offset_y_m",
    "offset_z_m",
    "opacity",
    "pitch_deg",
    "roll_deg",
    "show_partials",
    "show_translation_partials",
    "width_m",
    "yaw_deg",
  ]);
});

test("VR Overlay patches are immutable and scoped to the requested branch", () => {
  const enabled = patchVrOverlay(settings, {
    enabled: true,
    translation_display: "preferred_only",
  });
  const headset = patchVrOverlayHeadset(enabled, { distance_m: 2.4 });
  const wrist = patchVrOverlayWrist(headset, { hand: "right", max_entries: 8, follow_view: true });

  assert.equal(settings.vr_overlay.enabled, false);
  assert.equal(enabled.vr_overlay.enabled, true);
  assert.equal(enabled.vr_overlay.translation_display, "preferred_only");
  assert.equal(headset.vr_overlay.headset.distance_m, 2.4);
  assert.equal(headset.vr_overlay.wrist, settings.vr_overlay.wrist);
  assert.equal(wrist.vr_overlay.wrist.hand, "right");
  assert.equal(wrist.vr_overlay.wrist.max_entries, 8);
  assert.equal(wrist.vr_overlay.wrist.follow_view, true);
  assert.equal(settings.vr_overlay.wrist.follow_view, false);
  assert.equal(wrist.ocr, settings.ocr);
  assert.equal(wrist.vr_overlay.headset, headset.vr_overlay.headset);
});

test("selecting OCR acceleration preserves translation routes and other overlay settings", () => {
  const local = patchOcr(settings, { device: "directml" });
  assert.equal(settings.ocr.device, "cpu");
  assert.equal(local.ocr.device, "directml");
  assert.equal(local.ocr.targets, settings.ocr.targets);
  assert.equal(local.ocr.enabled, false);
  assert.equal(local.vr_overlay.headset, settings.vr_overlay.headset);
  assert.equal(local.vr_overlay.wrist, settings.vr_overlay.wrist);
});

test("headset display duration clamps fade duration in the same immutable patch", () => {
  const changed = patchVrOverlayHeadset(settings, { display_seconds: 6, fade_seconds: 4 });
  const shortened = setVrOverlayHeadsetDisplaySeconds(changed, 2.5);
  const lengthened = setVrOverlayHeadsetDisplaySeconds(shortened, 8);

  assert.equal(changed.vr_overlay.headset.display_seconds, 6);
  assert.equal(changed.vr_overlay.headset.fade_seconds, 4);
  assert.equal(shortened.vr_overlay.headset.display_seconds, 2.5);
  assert.equal(shortened.vr_overlay.headset.fade_seconds, 2.5);
  assert.equal(lengthened.vr_overlay.headset.display_seconds, 8);
  assert.equal(lengthened.vr_overlay.headset.fade_seconds, 2.5);
});

test("headset and wrist reset independently without changing the master switch", () => {
  const changed = patchVrOverlayWrist(
    patchVrOverlayHeadset(patchVrOverlay(settings, { enabled: true }), {
      opacity: 0.35,
      width_m: 2.5,
    }),
    { opacity: 0.4, max_entries: 9, idle_hide_seconds: 0, follow_view: true },
  );

  const resetHeadset = resetVrOverlayHeadset(changed);
  assert.equal(resetHeadset.vr_overlay.enabled, true);
  assert.deepEqual(resetHeadset.vr_overlay.headset, DEFAULT_VR_OVERLAY_HEADSET_SETTINGS);
  assert.equal(resetHeadset.vr_overlay.wrist, changed.vr_overlay.wrist);

  const resetWrist = resetVrOverlayWrist(changed);
  assert.equal(resetWrist.vr_overlay.enabled, true);
  assert.deepEqual(resetWrist.vr_overlay.wrist, DEFAULT_VR_OVERLAY_WRIST_SETTINGS);
  assert.equal(resetWrist.vr_overlay.wrist.idle_hide_seconds, 15);
  assert.equal(resetWrist.vr_overlay.wrist.follow_view, false);
  assert.equal(resetWrist.vr_overlay.headset, changed.vr_overlay.headset);
});

test("native VR Overlay wrapper is safe outside Tauri", async () => {
  assert.equal(VR_OVERLAY_STATUS_EVENT, "vr-overlay-status-changed");
  assert.deepEqual(await getVrOverlayStatus(), UNSUPPORTED_VR_OVERLAY_STATUS);
  await retryVrOverlay();
  await openVrOcrBindings();
  await showVrOverlaySample("headset");
  await hideVrOverlaySample("wrist");
  const unlisten = await listenVrOverlayStatus(() => assert.fail("browser fallback must not emit"));
  unlisten();
});

test("wrist menu items support normalizing, inserting, moving, and min-1 removal", () => {
  assert.deepEqual(normalizeWristMenuItems(undefined), [...DEFAULT_WRIST_MENU_ITEMS]);
  assert.deepEqual(normalizeWristMenuItems([]), [...DEFAULT_WRIST_MENU_ITEMS]);
  assert.deepEqual(
    normalizeWristMenuItems(["capture", "wrist", "capture"] as const),
    ["capture", "wrist"],
  );

  const reduced = removeWristMenuItem(["capture", "wrist"], "wrist");
  assert.deepEqual(reduced, ["capture"]);
  assert.deepEqual(removeWristMenuItem(reduced, "capture"), ["capture"]);

  const inserted = insertWristMenuItem(reduced, "unitext", 0);
  assert.deepEqual(inserted, ["unitext", "capture"]);
  assert.deepEqual(moveWristMenuItem(inserted, "capture", 0), ["capture", "unitext"]);

  const capped = normalizeWristMenuItems([
    "wrist", "headset", "osc", "ocr_gesture", "players",
    "network_capture", "capture", "settings", "unitext", "osc_mute_sync", "layout_edit",
  ]);
  assert.equal(capped.length, MAX_WRIST_MENU_ITEMS);
  assert.equal(insertWristMenuItem(capped, "layout_edit").length, MAX_WRIST_MENU_ITEMS);

  const patched = patchVrOverlayWristMenu(settings, { items: ["capture", "layout_edit"] });
  assert.deepEqual(patched.vr_overlay.wrist_menu.items, ["capture", "layout_edit"]);
});
