import { DEFAULT_FEATURE_SETTINGS } from "../src/settings/feature-availability.ts";
import assert from "node:assert/strict";
import test from "node:test";

import { applyVrDashboardAction, dashboardLanguageChoices } from "../src/vr-dashboard/settings-actions.ts";
import { DEFAULT_OCR_SETTINGS, DEFAULT_VR_OVERLAY_SETTINGS } from "../src/settings/vr-overlay-settings.ts";
import { DEFAULT_VISION_SETTINGS } from "../src/settings/vision-settings.ts";
import type { Settings } from "../src/settings/types.ts";
import type { ApiProfileView, ProviderDefinition } from "../src/providers/types.ts";
import { VR_OVERLAY_POSITION_RANGES, type VrOverlayPositionField } from "../src/settings/vr-overlay-settings.ts";

const settings = {
  schema_version: 50,
  vrchat_chatbox: { enabled: false },
  conversation_titles: { auto_generate: false, profile_id: null, model: "", output_language: "auto" },
  features: { ...DEFAULT_FEATURE_SETTINGS },
  asr: { backend: "qwen_local_managed", speaker_languages: [], microphone_languages: [], managed_qwen: { package_id: "qwen3-asr-0.6b-q8_0", device: "auto" } },
  translation: {
    mode: "automatic",
    speaker_targets: [
      { target_language: "en", profile_id: "translator", model: "existing-model", thinking_enabled: true },
      { target_language: "ja", profile_id: "translator", model: "other-model", thinking_enabled: false },
    ],
    microphone_targets: [
      { target_language: "zh-Hans", profile_id: "translator", model: "mic-model", thinking_enabled: false },
    ],
    prompt: { system_prompt: "Keep this prompt" },
  },
  osc: {
    enabled: false, port: 9001, mute_sync_enabled: true,
    preserve_original_text: true, translation_strategy: "preferred_only",
  },
  unitext: {
    enabled: false, port: 9000, tier: "auto", interval_ms: 150,
    include_microphone: true, include_speaker: true, preserve_original_text: true,
    show_player_id: true, mute_sync_enabled: true, clear_after_seconds: 30,
  },
  language_presets: [],
  vr_overlay: {
    ...DEFAULT_VR_OVERLAY_SETTINGS,
    headset: { ...DEFAULT_VR_OVERLAY_SETTINGS.headset },
    wrist: { ...DEFAULT_VR_OVERLAY_SETTINGS.wrist },
  },
  ocr: { ...DEFAULT_OCR_SETTINGS },
  vision: { ...DEFAULT_VISION_SETTINGS },
  untouched: { value: 42 },
} as unknown as Settings;

const profiles = [{
  id: "translator", enabled_capabilities: ["text_translation"],
  capabilities: { supports_translation: true, supported_languages: ["en", "ja", "zh-Hans", "fr"] },
}] as unknown as ApiProfileView[];

test("direct display selections preserve other settings and ignore unchanged or invalid values", () => {
  const content = applyVrDashboardAction(settings, { set_display_content: "all_languages" });
  assert.equal(content.vr_overlay.translation_display, "all_languages");
  assert.equal(content.vr_overlay.headset, settings.vr_overlay.headset);
  assert.equal(content.vr_overlay.wrist, settings.vr_overlay.wrist);
  assert.equal(applyVrDashboardAction(content, { set_display_content: "all_languages" }), content);
  assert.equal(applyVrDashboardAction(settings, { set_display_content: "invalid" }), settings);
  const hand = applyVrDashboardAction(settings, { set_wrist_hand: "dominant" });
  assert.equal(hand.vr_overlay.wrist.hand, "dominant");
  assert.equal(hand.vr_overlay.headset, settings.vr_overlay.headset);
  assert.equal(applyVrDashboardAction(settings, { set_wrist_hand: "invalid" }), settings);
  const strategy = applyVrDashboardAction(settings, { set_osc_strategy: "all_languages" });
  assert.equal(strategy.osc.translation_strategy, "all_languages");
  assert.equal(strategy.osc.port, settings.osc.port);
  assert.equal(strategy.vr_overlay, settings.vr_overlay);
  assert.equal(applyVrDashboardAction(settings, { set_osc_strategy: "invalid" }), settings);
});

test("dashboard recognition language selection supports independent ordered lists, provider limits, and clearing", () => {
  const step1 = applyVrDashboardAction(settings, { toggle_recognition_language: { group: "speaker", value: "ja" } }, profiles);
  assert.deepEqual(step1.asr.speaker_languages, ["ja"]);
  assert.deepEqual(step1.asr.microphone_languages, []);
  assert.equal(step1.asr.managed_qwen, settings.asr.managed_qwen);
  assert.equal(step1.translation, settings.translation);

  const step2 = applyVrDashboardAction(step1, { toggle_recognition_language: { group: "speaker", value: "en" } }, profiles);
  const step3 = applyVrDashboardAction(step2, { toggle_recognition_language: { group: "speaker", value: "zh" } }, profiles);
  const step4 = applyVrDashboardAction(step3, { toggle_recognition_language: { group: "speaker", value: "ko" } }, profiles);
  assert.deepEqual(step4.asr.speaker_languages, ["ja", "en", "zh", "ko"]);
  // Max 4 languages enforced.
  assert.equal(applyVrDashboardAction(step4, { toggle_recognition_language: { group: "speaker", value: "fr" } }, profiles), step4);

  // Prioritize moves target language to first position.
  const prioritized = applyVrDashboardAction(step4, { prioritize_recognition_language: { group: "speaker", index: 2 } }, profiles);
  assert.deepEqual(prioritized.asr.speaker_languages, ["zh", "ja", "en", "ko"]);
  assert.equal(applyVrDashboardAction(prioritized, { prioritize_recognition_language: { group: "speaker", index: 0 } }, profiles), prioritized);

  // Toggle removes an already-selected language; clear resets to auto ([]).
  const removed = applyVrDashboardAction(prioritized, { toggle_recognition_language: { group: "speaker", value: "en" } }, profiles);
  assert.deepEqual(removed.asr.speaker_languages, ["zh", "ja", "ko"]);
  const cleared = applyVrDashboardAction(removed, { clear_recognition_languages: "speaker" }, profiles);
  assert.deepEqual(cleared.asr.speaker_languages, []);
  assert.equal(applyVrDashboardAction(cleared, { clear_recognition_languages: "speaker" }, profiles), cleared);

  // Microphone list is independent and rejects invalid codes.
  const mic = applyVrDashboardAction(cleared, { toggle_recognition_language: { group: "microphone", value: "fr" } }, profiles);
  assert.deepEqual(mic.asr.microphone_languages, ["fr"]);
  assert.deepEqual(mic.asr.speaker_languages, []);
  assert.equal(applyVrDashboardAction(settings, { toggle_recognition_language: { group: "speaker", value: "invalid" } }, profiles), settings);

  // Auto-only backends reject modifications while preserving saved lists.
  const live = { ...settings, asr: { ...settings.asr, backend: "gemini_live_translate", speaker_languages: ["ja"] } };
  assert.equal(applyVrDashboardAction(live, { toggle_recognition_language: { group: "speaker", value: "en" } }, profiles), live);
  assert.equal(applyVrDashboardAction(live, { clear_recognition_languages: "speaker" }, profiles), live);

  // Provider recognition_languages whitelist: allows supported, rejects unsupported add/prioritize, allows removing stale unsupported codes.
  const mimoProfile = [{
    id: "mimo-prof",
    provider: "xiaomi",
    enabled_capabilities: ["speech_to_text"],
    capabilities: { supports_translation: false, supported_languages: [] },
  }] as unknown as ApiProfileView[];
  const mimoDefs = [{
    id: "xiaomi",
    services: [{
      id: "mimo_transcription",
      display_name: "MiMo",
      capabilities: ["speech_to_text"],
      recognition_language_mode: "single",
      recognition_languages: ["zh", "en"],
      models: ["mimo-v2-omni"],
    }],
  }] as unknown as ProviderDefinition[];
  const mimoBase = {
    ...settings,
    asr: {
      ...settings.asr,
      backend: "mimo_transcription",
      active_profile_id: "mimo-prof",
      speaker_languages: ["en", "ja"],
    },
  };
  assert.equal(applyVrDashboardAction(mimoBase, { toggle_recognition_language: { group: "speaker", value: "fr" } }, mimoProfile, mimoDefs), mimoBase);
  assert.equal(applyVrDashboardAction(mimoBase, { prioritize_recognition_language: { group: "speaker", index: 1 } }, mimoProfile, mimoDefs), mimoBase);
  const removedStale = applyVrDashboardAction(mimoBase, { toggle_recognition_language: { group: "speaker", value: "ja" } }, mimoProfile, mimoDefs);
  assert.deepEqual(removedStale.asr.speaker_languages, ["en"]);
  const addedSupported = applyVrDashboardAction(removedStale, { toggle_recognition_language: { group: "speaker", value: "zh" } }, mimoProfile, mimoDefs);
  assert.deepEqual(addedSupported.asr.speaker_languages, ["en", "zh"]);
});

test("dashboard translation selection changes only the first route and respects provider languages", () => {
  const next = applyVrDashboardAction(settings, { set_target_language: { group: "speaker", index: 0, value: "fr" } }, profiles);
  assert.deepEqual(next.translation.speaker_targets[0], {
    ...settings.translation.speaker_targets[0], target_language: "fr",
  });
  assert.equal(next.translation.speaker_targets[1], settings.translation.speaker_targets[1]);
  assert.equal(next.translation.microphone_targets, settings.translation.microphone_targets);
  assert.equal(next.translation.prompt, settings.translation.prompt);
  assert.equal(applyVrDashboardAction(settings, { set_target_language: { group: "speaker", index: 0, value: "ja" } }, profiles), settings);
  assert.equal(applyVrDashboardAction(settings, { set_target_language: { group: "speaker", index: 0, value: "ko" } }, profiles), settings);
  assert.equal(applyVrDashboardAction(settings, { set_target_language: { group: "speaker", index: 0, value: "fr" } }).translation.speaker_targets[0].target_language, "fr");
});

test("all routes use desktop language filtering, including secondary live routes", () => {
  const live = { ...settings, asr: { ...settings.asr, backend: "gemini_live_translate" } };
  const choices = dashboardLanguageChoices(live, profiles);
  assert.ok(choices.speaker_targets[0].includes("ko"));
  assert.ok(!choices.speaker_targets[1].includes("ko"));
  assert.ok(choices.speaker_targets[1].includes("ja"));
  assert.ok(!choices.speaker_targets[1].includes("en"));
  const next = applyVrDashboardAction(settings, { set_target_language: { group: "speaker", index: 1, value: "fr" } }, profiles);
  assert.equal(next.translation.speaker_targets[1].target_language, "fr");
  assert.equal(next.translation.speaker_targets[1].model, "other-model");
  assert.equal(next.translation.speaker_targets[0], settings.translation.speaker_targets[0]);
  const emptyLanguages = [{ ...profiles[0], capabilities: { ...profiles[0].capabilities, supported_languages: [] } }];
  assert.deepEqual(dashboardLanguageChoices(settings, emptyLanguages).speaker_targets[0], []);
});

test("VR routes have desktop add, move and delete limits and preserve route configuration", () => {
  const added = applyVrDashboardAction(settings, { add_target: "speaker" }, profiles);
  assert.deepEqual(added.translation.speaker_targets[2], {
    target_language: "zh-Hans",
    backend: "api",
    profile_id: "translator",
    model: "existing-model",
    use_default_model: true,
    thinking_enabled: false,
  });
  assert.equal(applyVrDashboardAction(added, { add_target: "speaker" }, profiles), added);
  assert.equal(applyVrDashboardAction(settings, { add_target: "speaker" }), settings);

  const withDefaults = {
    ...settings,
    model_defaults: {
      text: { backend: "api" as const, profile_id: null, model: "" },
      translation: { backend: "api" as const, profile_id: "translator", model: "default-trans-model" },
      vision: { backend: "api" as const, profile_id: "vision-prof", model: "vision-model" },
    },
    translation: {
      ...settings.translation,
      model_selection: { use_default_model: true, backend: "api" as const, profile_id: "translator", model: "default-trans-model" },
    },
  } as unknown as Settings;
  const addedDefault = applyVrDashboardAction(withDefaults, { add_target: "speaker" }, profiles);
  assert.deepEqual(addedDefault.translation.speaker_targets[2], {
    target_language: "zh-Hans",
    backend: "api",
    profile_id: "translator",
    model: "default-trans-model",
    use_default_model: true,
    thinking_enabled: false,
  });

  const withPlamo = {
    ...withDefaults,
    model_defaults: {
      ...withDefaults.model_defaults,
      translation: { backend: "plamo_local" as const, profile_id: null, model: "plamo-3-translate-0.8b-q4_k_m" },
    },
  } as unknown as Settings;
  const addedPlamo = applyVrDashboardAction(withPlamo, { add_target: "speaker" }, []);
  assert.deepEqual(addedPlamo.translation.speaker_targets[2], {
    target_language: "zh-Hans",
    backend: "plamo_local",
    profile_id: null,
    model: "plamo-3-translate-0.8b-q4_k_m",
    use_default_model: true,
    thinking_enabled: false,
  });
  assert.ok(dashboardLanguageChoices(withPlamo, []).mode.includes("automatic"));
  const moved = applyVrDashboardAction(added, { move_target: { group: "speaker", index: 2, offset: -1 } }, profiles);
  assert.equal(moved.translation.speaker_targets[1], added.translation.speaker_targets[2]);
  assert.equal(moved.translation.speaker_targets[2], added.translation.speaker_targets[1]);
  assert.equal(applyVrDashboardAction(settings, { move_target: { group: "speaker", index: 0, offset: -1 } }, profiles), settings);
  assert.equal(applyVrDashboardAction(settings, { delete_target: { group: "microphone", index: 0 } }, profiles), settings);
  assert.equal(applyVrDashboardAction(settings, { delete_target: { group: "speaker", index: 8 } }, profiles), settings);
  const removed = applyVrDashboardAction(moved, { delete_target: { group: "speaker", index: 1 } }, profiles);
  assert.equal(removed.translation.speaker_targets.length, 2);
  assert.equal(removed.translation.microphone_targets, settings.translation.microphone_targets);
});

test("VR language presets restore complete desktop language and OSC configurations", () => {
  const saved = applyVrDashboardAction(settings, { save_language_preset: "Preset 1" }, profiles);
  assert.equal(saved.language_presets.length, 1);
  assert.deepEqual(saved.language_presets[0].speaker_targets, settings.translation.speaker_targets);
  assert.notEqual(saved.language_presets[0].speaker_targets[0], settings.translation.speaker_targets[0]);
  const changed = { ...saved, asr: { ...saved.asr, speaker_languages: ["fr"], microphone_languages: ["en"] }, translation: { ...saved.translation, speaker_targets: [] }, osc: { ...saved.osc, translation_strategy: "all_languages" as const } };
  const restored = applyVrDashboardAction(changed, { apply_language_preset: saved.language_presets[0].id }, profiles);
  assert.deepEqual(restored.asr.speaker_languages, settings.asr.speaker_languages);
  assert.deepEqual(restored.asr.microphone_languages, settings.asr.microphone_languages);
  assert.deepEqual(restored.translation.speaker_targets, settings.translation.speaker_targets);
  assert.equal(restored.osc.translation_strategy, settings.osc.translation_strategy);
  assert.equal(restored.translation.prompt, settings.translation.prompt);
  assert.equal(applyVrDashboardAction(saved, { apply_language_preset: "missing" }, profiles), saved);
  assert.equal(applyVrDashboardAction(saved, { delete_language_preset: saved.language_presets[0].id }, profiles).language_presets.length, 0);
  const full = { ...saved, language_presets: Array.from({ length: 5 }, () => saved.language_presets[0]) };
  assert.equal(applyVrDashboardAction(full, { save_language_preset: "Preset 6" }, profiles), full);
});

test("dashboard microphone language and translation mode preserve unrelated settings", () => {
  const next = applyVrDashboardAction(settings, { set_target_language: { group: "microphone", index: 0, value: "fr" } }, profiles);
  assert.equal(next.translation.microphone_targets[0].target_language, "fr");
  assert.equal(next.translation.microphone_targets[0].model, "mic-model");
  assert.equal(next.translation.speaker_targets, settings.translation.speaker_targets);
  const manual = applyVrDashboardAction(next, { set_translation_mode: "manual" }, profiles);
  assert.equal(manual.translation.mode, "manual");
  assert.equal(manual.translation.microphone_targets, next.translation.microphone_targets);
  assert.equal(applyVrDashboardAction(settings, { set_translation_mode: "invalid" }, profiles), settings);
  const empty = { ...settings, translation: { ...settings.translation, speaker_targets: [] } };
  assert.equal(applyVrDashboardAction(empty, { set_target_language: { group: "speaker", index: 0, value: "fr" } }, profiles), empty);
});

test("live translation language selection uses the live service's supported targets", () => {
  const live = { ...settings, asr: { ...settings.asr, backend: "gemini_live_translate" } };
  assert.equal(applyVrDashboardAction(live, { set_target_language: { group: "microphone", index: 0, value: "nl" } }), live);
  assert.equal(applyVrDashboardAction(live, { set_target_language: { group: "microphone", index: 0, value: "yue-Hant" } }), live);
  assert.equal(applyVrDashboardAction(live, { set_target_language: { group: "microphone", index: 0, value: "ko" } }).translation.microphone_targets[0].target_language, "ko");
});

test("dashboard OSC settings preserve the endpoint and cycle all translation strategies", () => {
  const fields = [
    ["toggle_osc", "enabled"], ["toggle_osc_original", "preserve_original_text"],
    ["toggle_osc_mute_sync", "mute_sync_enabled"],
  ] as const;
  for (const [action, key] of fields) {
    const next = applyVrDashboardAction(settings, action);
    assert.deepEqual(next.osc, { ...settings.osc, [key]: !settings.osc[key] });
    assert.equal(next.translation, settings.translation);
    assert.equal(next.vr_overlay, settings.vr_overlay);
  }
  const roundRobin = applyVrDashboardAction(settings, { set_osc_strategy: "round_robin" });
  const all = applyVrDashboardAction(roundRobin, { set_osc_strategy: "all_languages" });
  const preferred = applyVrDashboardAction(all, { set_osc_strategy: "preferred_only" });
  assert.equal(roundRobin.osc.translation_strategy, "round_robin");
  assert.equal(all.osc.translation_strategy, "all_languages");
  assert.deepEqual(preferred.osc, settings.osc);
});

test("dashboard master action changes only the VR Overlay master switch", () => {
  const next = applyVrDashboardAction(settings, "toggle_master");

  assert.equal(next.vr_overlay.enabled, true);
  assert.equal(next.vr_overlay.headset, settings.vr_overlay.headset);
  assert.equal((next as unknown as { untouched: object }).untouched,
    (settings as unknown as { untouched: object }).untouched);
});

test("dashboard content actions update the shared translation display", () => {
  const allLanguages = applyVrDashboardAction(settings, { set_display_content: "all_languages" });
  const preferredOnly = applyVrDashboardAction(allLanguages, { set_display_content: "preferred_only" });

  assert.equal(allLanguages.vr_overlay.translation_display, "all_languages");
  assert.equal(preferredOnly.vr_overlay.translation_display, "preferred_only");
  assert.equal(preferredOnly.vr_overlay.headset, settings.vr_overlay.headset);
  assert.equal(preferredOnly.vr_overlay.wrist, settings.vr_overlay.wrist);
});

test("dashboard numeric steps clamp to desktop control limits", () => {
  const narrow = {
    ...settings,
    vr_overlay: {
      ...settings.vr_overlay,
      headset: { ...settings.vr_overlay.headset, width_m: 0.25, opacity: 0.1 },
    },
  };

  const width = applyVrDashboardAction(narrow, "headset_width_down");
  const opacity = applyVrDashboardAction(width, "headset_opacity_down");

  assert.equal(width.vr_overlay.headset.width_m, 0.25);
  assert.equal(opacity.vr_overlay.headset.opacity, 0.1);
});

test("VR position adjustments use desktop steps and clamp every coordinate and rotation", () => {
  for (const kind of ["headset", "wrist"] as const) {
    for (const [name, range] of Object.entries(VR_OVERLAY_POSITION_RANGES[kind])) {
      const field = name as VrOverlayPositionField;
      const branch = settings.vr_overlay[kind];
      const next = applyVrDashboardAction(settings, { adjust_display_position: { kind, field, direction: 1 } });
      assert.deepEqual(next.vr_overlay[kind], { ...branch, [field]: Math.round(((branch as unknown as Record<string, number>)[field] + range.step) * 100) / 100 });
      assert.equal(next.vr_overlay[kind === "headset" ? "wrist" : "headset"], settings.vr_overlay[kind === "headset" ? "wrist" : "headset"]);
      assert.equal(next.translation, settings.translation);
      for (const [boundary, direction] of [[range.min, -1], [range.max, 1]] as const) {
        const edge = { ...settings, vr_overlay: { ...settings.vr_overlay, [kind]: { ...branch, [field]: boundary } } };
        assert.equal(applyVrDashboardAction(edge, { adjust_display_position: { kind, field, direction } }), edge);
      }
    }
  }
  assert.equal(applyVrDashboardAction(settings, { adjust_display_position: { kind: "headset", field: "offset_z_m", direction: 1 } }), settings);
  assert.equal(applyVrDashboardAction(settings, { adjust_display_position: { kind: "wrist", field: "distance_m", direction: 1 } }), settings);
  assert.equal(applyVrDashboardAction(settings, { adjust_display_position: { kind: "headset", field: "pitch_deg", direction: 2 } }), settings);
  assert.equal(applyVrDashboardAction(settings, { adjust_display_position: { kind: "headset", field: "offset_x_m", direction: 1, coarse: true } }).vr_overlay.headset.offset_x_m, 0.05);
  assert.equal(applyVrDashboardAction(settings, { adjust_display_position: { kind: "headset", field: "pitch_deg", direction: 1, coarse: true } }).vr_overlay.headset.pitch_deg, -3);
  assert.equal(applyVrDashboardAction(settings, "headset_width_up").vr_overlay.headset.width_m, 1.25);
  assert.equal(applyVrDashboardAction(settings, "wrist_width_up").vr_overlay.wrist.width_m, 0.33);
});

test("dashboard appearance adjustments and wrist follow-view toggle clamp and respect anchor mode", () => {
  const font = applyVrDashboardAction(settings, { adjust_display_appearance: { kind: "headset", field: "font_size_px", direction: 1 } });
  assert.equal(font.vr_overlay.headset.font_size_px, 55);
  const fontCoarse = applyVrDashboardAction(settings, { adjust_display_appearance: { kind: "headset", field: "font_size_px", direction: 1, coarse: true } });
  assert.equal(fontCoarse.vr_overlay.headset.font_size_px, 59);
  const opacity = applyVrDashboardAction(font, { adjust_display_appearance: { kind: "wrist", field: "opacity", direction: -1 } });
  assert.equal(opacity.vr_overlay.wrist.opacity, 0.85);
  const opacityCoarse = applyVrDashboardAction(settings, { adjust_display_appearance: { kind: "wrist", field: "opacity", direction: -1, coarse: true } });
  assert.equal(opacityCoarse.vr_overlay.wrist.opacity, 0.8);
  const widthCoarse = applyVrDashboardAction(settings, { adjust_display_appearance: { kind: "headset", field: "width_m", direction: 1, coarse: true } });
  assert.equal(widthCoarse.vr_overlay.headset.width_m, 1.35);
  assert.equal(
    applyVrDashboardAction(settings, { adjust_display_appearance: { kind: "wrist", field: "background_opacity" as never, direction: -1 } }),
    settings,
  );
  const clamped = applyVrDashboardAction(
    { ...settings, vr_overlay: { ...settings.vr_overlay, wrist: { ...settings.vr_overlay.wrist, font_size_px: 19 } } },
    { adjust_display_appearance: { kind: "wrist", field: "font_size_px", direction: -1, coarse: true } },
  );
  assert.equal(clamped.vr_overlay.wrist.font_size_px, 18);
  assert.equal(applyVrDashboardAction(settings, "toggle_wrist_follow_view"), settings);
  const world = { ...settings, vr_overlay: { ...settings.vr_overlay, wrist: { ...settings.vr_overlay.wrist, anchor_mode: "world" as const } } };
  assert.equal(applyVrDashboardAction(world, "toggle_wrist_follow_view").vr_overlay.wrist.follow_view, true);
});

test("restoring VR position preserves visibility, appearance, sources and the other overlay", () => {
  for (const kind of ["headset", "wrist"] as const) {
    const changed = { ...settings, vr_overlay: { ...settings.vr_overlay, [kind]: { ...settings.vr_overlay[kind], offset_x_m: 0.4, pitch_deg: 45, opacity: 0.4, enabled: false } } };
    const next = applyVrDashboardAction(changed, { reset_display_position: kind });
    assert.equal(next.vr_overlay[kind].offset_x_m, settings.vr_overlay[kind].offset_x_m);
    assert.equal(next.vr_overlay[kind].pitch_deg, settings.vr_overlay[kind].pitch_deg);
    assert.equal(next.vr_overlay[kind].opacity, 0.4);
    assert.equal(next.vr_overlay[kind].enabled, false);
    assert.equal(next.vr_overlay[kind].include_speaker, settings.vr_overlay[kind].include_speaker);
    assert.equal(next.vr_overlay[kind === "headset" ? "wrist" : "headset"], settings.vr_overlay[kind === "headset" ? "wrist" : "headset"]);
    assert.equal(applyVrDashboardAction(settings, { reset_display_position: kind }), settings);
  }
});

test("dashboard wrist hand action sets hand without changing headset settings", () => {
  const right = applyVrDashboardAction(settings, { set_wrist_hand: "right" });
  const dominant = applyVrDashboardAction(right, { set_wrist_hand: "dominant" });
  const left = applyVrDashboardAction(dominant, { set_wrist_hand: "left" });

  assert.equal(right.vr_overlay.wrist.hand, "right");
  assert.equal(dominant.vr_overlay.wrist.hand, "dominant");
  assert.equal(left.vr_overlay.wrist.hand, "left");
  assert.equal(left.vr_overlay.headset, settings.vr_overlay.headset);
});

test("dashboard OCR toggles change root VR settings without enabling desktop mode", () => {
  const enabled = applyVrDashboardAction(settings, "toggle_ocr");
  const gesture = applyVrDashboardAction(enabled, "toggle_ocr_gesture");
  assert.equal(enabled.ocr.enabled, true);
  assert.equal(enabled.ocr.desktop_enabled, false);
  assert.equal(enabled.vr_overlay, settings.vr_overlay);
  assert.equal(gesture.ocr.hand_gesture_enabled, false);
  assert.equal(gesture.ocr.enabled, true);
});


test("dashboard OCR actions cannot bypass the master switch", () => {
  const disabled = { ...settings, ocr: { ...settings.ocr, master_enabled: false } };
  for (const action of ["toggle_ocr", "toggle_ocr_gesture"] as const) {
    assert.equal(applyVrDashboardAction(disabled, action), disabled);
  }
  assert.notEqual(applyVrDashboardAction(disabled, "toggle_headset"), disabled);
});

test("dashboard UniText toggles preserve unrelated settings and block enabling on OSC inbound port conflict", () => {
  const fields = [
    ["toggle_unitext", "enabled"],
    ["toggle_unitext_include_microphone", "include_microphone"],
    ["toggle_unitext_mute_sync", "mute_sync_enabled"],
    ["toggle_unitext_include_speaker", "include_speaker"],
    ["toggle_unitext_preserve_original", "preserve_original_text"],
  ] as const;
  for (const [action, key] of fields) {
    const next = applyVrDashboardAction(settings, action);
    assert.deepEqual(next.unitext, { ...settings.unitext, [key]: !settings.unitext[key] });
    assert.equal(next.osc, settings.osc);
    assert.equal(next.vr_overlay, settings.vr_overlay);
  }

  const conflictInboundPort = {
    ...settings,
    osc: {
      ...settings.osc,
      inbound: { enabled: true, port: 9000, intercept_chatbox_input: true, forward_unmatched: true },
    },
  } as unknown as Settings;
  assert.equal(applyVrDashboardAction(conflictInboundPort, "toggle_unitext"), conflictInboundPort);

  const conflict9001 = {
    ...settings,
    osc: {
      ...settings.osc,
      inbound: { enabled: true, port: 9001, intercept_chatbox_input: true, forward_unmatched: true },
    },
  } as unknown as Settings;
  assert.equal(applyVrDashboardAction(conflict9001, "toggle_unitext"), conflict9001);

  const alreadyEnabledWithConflict = {
    ...conflictInboundPort,
    unitext: { ...settings.unitext, enabled: true },
  };
  assert.equal(applyVrDashboardAction(alreadyEnabledWithConflict, "toggle_unitext").unitext.enabled, false);
});

test("dashboard actions cannot reactivate unavailable modules", () => {
  const disabledVr = { ...settings, features: { ...settings.features, vr_overlay: false } };
  assert.equal(applyVrDashboardAction(disabledVr, "toggle_master"), disabledVr);
  assert.equal(applyVrDashboardAction(disabledVr, { toggle_recognition_language: { group: "speaker", value: "en" } }), disabledVr);
  assert.equal(applyVrDashboardAction(disabledVr, "toggle_unitext"), disabledVr);
  const disabledModules = { ...settings, features: { ...settings.features, ocr: false } };
  for (const action of ["toggle_ocr", "toggle_ocr_gesture"] as const) {
    assert.equal(applyVrDashboardAction(disabledModules, action), disabledModules);
  }
  const disabledUnitext = { ...settings, features: { ...settings.features, unitext: false } };
  for (const action of [
    "toggle_unitext",
    "toggle_unitext_include_microphone",
    "toggle_unitext_mute_sync",
    "toggle_unitext_include_speaker",
    "toggle_unitext_preserve_original",
  ] as const) {
    assert.equal(applyVrDashboardAction(disabledUnitext, action), disabledUnitext);
  }
  for (const action of ["toggle_osc", "toggle_osc_mute_sync", { set_osc_strategy: "all_languages" }] as const) {
    assert.notEqual(applyVrDashboardAction(disabledModules, action), disabledModules);
  }
  assert.notEqual(applyVrDashboardAction(disabledModules, "toggle_headset"), disabledModules);
});

test("dashboard wrist menu opacity action steps, clamps, and preserves unrelated settings", () => {
  const fineDown = applyVrDashboardAction(settings, { adjust_wrist_menu_opacity: { direction: -1 } });
  assert.equal(fineDown.vr_overlay.wrist_menu.opacity, 0.95);
  assert.equal(fineDown.vr_overlay.wrist_menu.hand, settings.vr_overlay.wrist_menu.hand);
  assert.equal(fineDown.vr_overlay.wrist_menu.items, settings.vr_overlay.wrist_menu.items);
  assert.equal(fineDown.vr_overlay.headset, settings.vr_overlay.headset);
  assert.equal(fineDown.vr_overlay.wrist, settings.vr_overlay.wrist);

  const coarseDown = applyVrDashboardAction(fineDown, { adjust_wrist_menu_opacity: { direction: -1, coarse: true } });
  assert.equal(coarseDown.vr_overlay.wrist_menu.opacity, 0.85);

  const fineUp = applyVrDashboardAction(coarseDown, { adjust_wrist_menu_opacity: { direction: 1 } });
  assert.equal(fineUp.vr_overlay.wrist_menu.opacity, 0.9);

  const coarseUp = applyVrDashboardAction(fineUp, { adjust_wrist_menu_opacity: { direction: 1, coarse: true } });
  assert.equal(coarseUp.vr_overlay.wrist_menu.opacity, 1);

  // Boundary clamping and no-op reference equality at min/max and invalid directions.
  assert.equal(applyVrDashboardAction(settings, { adjust_wrist_menu_opacity: { direction: 1 } }), settings);
  const atMin = {
    ...settings,
    vr_overlay: {
      ...settings.vr_overlay,
      wrist_menu: { ...settings.vr_overlay.wrist_menu, opacity: 0.1 },
    },
  };
  assert.equal(applyVrDashboardAction(atMin, { adjust_wrist_menu_opacity: { direction: -1 } }), atMin);
  const nearMin = {
    ...settings,
    vr_overlay: {
      ...settings.vr_overlay,
      wrist_menu: { ...settings.vr_overlay.wrist_menu, opacity: 0.15 },
    },
  };
  assert.equal(
    applyVrDashboardAction(nearMin, { adjust_wrist_menu_opacity: { direction: -1, coarse: true } }).vr_overlay.wrist_menu.opacity,
    0.1,
  );
  assert.equal(applyVrDashboardAction(fineDown, { adjust_wrist_menu_opacity: { direction: 0 } }), fineDown);
  assert.equal(applyVrDashboardAction(fineDown, { adjust_wrist_menu_opacity: { direction: 2 } }), fineDown);
});
