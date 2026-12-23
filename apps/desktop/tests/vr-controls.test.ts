import assert from "node:assert/strict";
import test from "node:test";

import { createCaptureController } from "../src/capture/capture-control.ts";
import { createSettingsAutosave } from "../src/settings/settings-autosave.ts";
import { applyControlAction, createControlExecutor, photoGestureControlState } from "../src/vr-controls/actions.ts";
import { DEFAULT_OCR_SETTINGS, DEFAULT_VR_OVERLAY_SETTINGS } from "../src/settings/vr-overlay-settings.ts";
import type { Settings } from "../src/settings/types.ts";

function settings(): Settings {
  return {
    features: { vr_overlay: true },
    vr_overlay: structuredClone(DEFAULT_VR_OVERLAY_SETTINGS),
    ocr: structuredClone(DEFAULT_OCR_SETTINGS),
    osc: { enabled: false, port: 9001 },
  } as Settings;
}

test("content controls change only their requested layer", () => {
  const current = settings();
  const next = applyControlAction(current, { set_wrist_enabled: false });
  assert.equal(next.vr_overlay.wrist.enabled, false);
  assert.equal(next.vr_overlay.headset, current.vr_overlay.headset);
  assert.equal(next.osc, current.osc);
  assert.equal(applyControlAction(next, { set_wrist_enabled: false }), next);
});

test("OSC remains available without optional feature switches", () => {
  const current = settings();
  const next = applyControlAction(current, { set_osc_enabled: true });
  assert.equal(next.osc.enabled, true);
  assert.equal(next.features, current.features);
  assert.equal(current.osc.enabled, false);
});

test("network capture control invokes setNetworkCaptureRunning without touching settings", async () => {
  let called: boolean | null = null;
  const execute = createControlExecutor({
    update: async () => { throw new Error("Network capture control must not mutate settings"); },
    setCaptureRunning: async () => { throw new Error("Must not toggle transcription"); },
    setNetworkCaptureRunning: async (target) => { called = target; return true; },
  });
  await execute({ set_network_capture_running: true });
  assert.equal(called, true);
});

test("the photo gesture control saves either state without changing OCR or other layers", async () => {
  let current = settings();
  const original = current;
  const execute = createControlExecutor({
    update: async (apply) => { current = apply(current); return current; },
    setCaptureRunning: async () => { throw new Error("Gesture controls must not start capture"); },
  });
  for (const enabled of [false, true]) {
    await execute({ set_ocr_gesture_enabled: enabled });
    assert.equal(current.ocr.hand_gesture_enabled, enabled);
    assert.deepEqual(current.ocr, { ...original.ocr, hand_gesture_enabled: enabled });
    assert.equal(current.vr_overlay, original.vr_overlay);
    assert.equal(current.osc, original.osc);
    assert.equal(current.features, original.features);
    assert.equal(applyControlAction(current, { set_ocr_gesture_enabled: enabled }), current);
  }
  assert.equal(original.ocr.hand_gesture_enabled, true);
});

test("the photo gesture control rejects a save that did not apply its target", async () => {
  const execute = createControlExecutor({
    update: async () => settings(),
    setCaptureRunning: async () => true,
  });
  await assert.rejects(execute({ set_ocr_gesture_enabled: false }), /not applied/);
});

test("photoGestureControlState hides the toggle only when both OCR and VQA features are off", () => {
  assert.deepEqual(photoGestureControlState(null), { hidden: true, available: false });

  const bothOff = settings();
  bothOff.features = { ...bothOff.features, ocr: false, visual_question_answering: false };
  bothOff.ocr = { ...bothOff.ocr, master_enabled: true };
  bothOff.vision = { enabled: true } as Settings["vision"];
  assert.deepEqual(photoGestureControlState(bothOff), { hidden: true, available: false });

  const ocrOnly = settings();
  ocrOnly.features = { ...ocrOnly.features, ocr: true, visual_question_answering: false };
  ocrOnly.ocr = { ...ocrOnly.ocr, master_enabled: false };
  ocrOnly.vision = { enabled: true } as Settings["vision"];
  assert.deepEqual(photoGestureControlState(ocrOnly), { hidden: false, available: false });
  ocrOnly.ocr.master_enabled = true;
  assert.deepEqual(photoGestureControlState(ocrOnly), { hidden: false, available: true });

  const vqaOnly = settings();
  vqaOnly.features = { ...vqaOnly.features, ocr: false, visual_question_answering: true };
  vqaOnly.ocr = { ...vqaOnly.ocr, master_enabled: true };
  vqaOnly.vision = { enabled: false } as Settings["vision"];
  assert.deepEqual(photoGestureControlState(vqaOnly), { hidden: false, available: false });
  vqaOnly.vision.enabled = true;
  assert.deepEqual(photoGestureControlState(vqaOnly), { hidden: false, available: true });

  const bothOn = settings();
  bothOn.features = { ...bothOn.features, ocr: true, visual_question_answering: true };
  bothOn.ocr = { ...bothOn.ocr, master_enabled: false };
  bothOn.vision = { enabled: false } as Settings["vision"];
  assert.deepEqual(photoGestureControlState(bothOn), { hidden: false, available: false });
  bothOn.vision.enabled = true;
  assert.deepEqual(photoGestureControlState(bothOn), { hidden: false, available: true });
  bothOn.vision.enabled = false;
  bothOn.ocr.master_enabled = true;
  assert.deepEqual(photoGestureControlState(bothOn), { hidden: false, available: true });

  const partialWithoutVision = settings();
  partialWithoutVision.features = { ...partialWithoutVision.features, ocr: false, visual_question_answering: true };
  assert.deepEqual(photoGestureControlState(partialWithoutVision), { hidden: false, available: false });
});

test("dialogue placement saves anchor and follow preference together without changing other layers", async () => {
  const current = settings();
  let writes = 0;
  const action = { set_dialogue_placement: { mode: "world" as const, follow_view: true } };
  const execute = createControlExecutor({
    update: async (apply) => {
      writes++;
      const next = apply(current);
      assert.equal(next.vr_overlay.wrist.anchor_mode, "world");
      assert.equal(next.vr_overlay.wrist.follow_view, true);
      assert.equal(next.vr_overlay.headset, current.vr_overlay.headset);
      assert.equal(next.osc, current.osc);
      assert.equal(current.vr_overlay.wrist.anchor_mode, "wrist");
      assert.equal(current.vr_overlay.wrist.follow_view, false);
      assert.equal(applyControlAction(next, action), next);
      return next;
    },
    setCaptureRunning: async () => true,
  });
  await execute(action);
  assert.equal(writes, 1);
});

test("dialogue placement rejects a save that drops the follow preference", async () => {
  const current = settings();
  current.vr_overlay.wrist.anchor_mode = "world";
  const execute = createControlExecutor({ update: async () => current, setCaptureRunning: async () => true });
  await assert.rejects(execute({ set_dialogue_placement: { mode: "world", follow_view: true } }), /not applied/);
});

test("queued controls rebase a conflicted save and do not overwrite unrelated settings", async () => {
  let current = settings();
  let writes = 0;
  const save = createSettingsAutosave<Settings>({
    getCurrent: () => current,
    persist: async (next) => {
      writes++;
      if (writes === 1) throw { status: 409 };
      current = next;
      return next;
    },
    reload: async () => { current = { ...current, osc: { ...current.osc, port: 9002 } }; return current; },
    onOptimistic: () => undefined,
    onCommit: () => undefined,
    onError: () => undefined,
  });
  const execute = createControlExecutor({
    update: save.update,
    setCaptureRunning: async () => true,
  });
  await Promise.all([
    execute({ set_wrist_enabled: false }),
    execute({ set_headset_enabled: false }),
  ]);
  assert.equal(current.osc.port, 9002);
  assert.equal(current.vr_overlay.wrist.enabled, false);
  assert.equal(current.vr_overlay.headset.enabled, false);
  assert.equal(writes, 3);
});

test("a VR control preserves a desktop edit that is still saving", async () => {
  let current = settings();
  let release!: () => void;
  const gate = new Promise<void>((resolve) => { release = resolve; });
  let writes = 0;
  const save = createSettingsAutosave<Settings>({
    getCurrent: () => current,
    persist: async (next) => {
      if (++writes === 1) await gate;
      current = next;
      return next;
    },
    onOptimistic: () => undefined,
    onCommit: () => undefined,
    onError: () => undefined,
  });
  const execute = createControlExecutor({
    update: save.update,
    setCaptureRunning: async () => true,
  });
  const desktop = save({ ...current, osc: { ...current.osc, port: 9002 } });
  const wrist = execute({ set_osc_enabled: true });
  await Promise.resolve();
  release();
  await Promise.all([desktop, wrist]);
  assert.equal(current.osc.port, 9002);
  assert.equal(current.osc.enabled, true);
});

test("a control cannot acknowledge a save that did not apply its target", async () => {
  const execute = createControlExecutor({
    update: async () => settings(),
    setCaptureRunning: async () => true,
  });
  await assert.rejects(execute({ set_osc_enabled: true }), /not applied/);
});

test("capture lock includes conversation creation and satisfied targets do nothing", async () => {
  let running = false;
  let creates = 0;
  let starts = 0;
  const pending: boolean[] = [];
  let release!: () => void;
  const gate = new Promise<void>((resolve) => { release = resolve; });
  const control = createCaptureController({
    available: () => true,
    running: () => running,
    newConversation: () => true,
    createConversation: async () => { creates++; await gate; return true; },
    setRunning: async (target) => { starts++; running = target; return true; },
    onPending: (value) => pending.push(value),
  });
  const first = control.setRunning(true);
  const second = control.setRunning(true);
  assert.equal(creates, 1);
  assert.deepEqual(pending, [true]);
  release();
  assert.deepEqual(await Promise.all([first, second]), [true, true]);
  assert.equal(starts, 1);
  assert.equal(await control.setRunning(true), true);
  assert.equal(creates, 1);
  assert.equal(starts, 1);
  await control.setRunning(false);
  assert.equal(creates, 1);
  assert.equal(running, false);
  assert.deepEqual(pending, [true, false, true, false]);
});

test("failed conversation creation never starts capture and releases pending", async () => {
  let starts = 0;
  const control = createCaptureController({
    available: () => true, running: () => false, newConversation: () => true,
    createConversation: async () => false,
    setRunning: async () => { starts++; return true; },
    onPending: () => undefined,
  });
  assert.equal(await control.setRunning(true), false);
  assert.equal(starts, 0);
  assert.equal(await control.setRunning(false), true);
});

test("capture consent completes before creating a conversation or starting any input", async () => {
  const calls: string[] = [];
  let decide!: (allowed: boolean) => void;
  const control = createCaptureController({available:()=>true, running:()=>false, newConversation:()=>true,
    beforeStart:()=>new Promise<boolean>(resolve=>{calls.push("notice");decide=resolve;}),
    createConversation:async()=>{calls.push("conversation");return true;},
    setRunning:async()=>{calls.push("capture");return true;}, onPending:()=>{}});
  const first=control.setRunning(true), duplicate=control.setRunning(true);
  assert.equal(first,duplicate);
  assert.deepEqual(calls,["notice"]);
  decide(false);
  assert.equal(await first,false);
  assert.deepEqual(calls,["notice"]);
  const next=control.setRunning(true);
  decide(true);
  assert.equal(await next,true);
  assert.deepEqual(calls,["notice","notice","conversation","capture"]);
});

test("expanded wrist quick-action controls toggle UniText, mute sync, translation, OCR, and Vision", () => {
  const base = {
    ...settings(),
    features: { vr_overlay: true, ocr: true, visual_question_answering: true, osc_inbound: true, unitext: true },
    osc: { enabled: false, port: 9001, mute_sync_enabled: false, inbound: { enabled: false, port: 9002 } },
    unitext: { enabled: false, port: 9001 },
    translation: { mode: "disabled" },
    vision: { enabled: true, vr_enabled: false },
  } as unknown as Settings;

  assert.equal(applyControlAction(base, { set_unitext_enabled: true }).unitext.enabled, true);
  assert.equal(applyControlAction(base, { set_osc_mute_sync_enabled: true }).osc.mute_sync_enabled, true);
  assert.equal(applyControlAction(base, { set_auto_translation_enabled: true }).translation.mode, "automatic");
  assert.equal(applyControlAction(base, { set_ocr_enabled: true }).ocr.enabled, true);
  assert.equal(applyControlAction(base, { set_vision_enabled: true }).vision.vr_enabled, true);

  const unitextFeatureDisabled = {
    ...base,
    features: { ...base.features, unitext: false },
  } as unknown as Settings;
  assert.equal(applyControlAction(unitextFeatureDisabled, { set_unitext_enabled: true }), unitextFeatureDisabled);

  const conflict = {
    ...base,
    osc: { ...base.osc, inbound: { enabled: true, port: 9001 } },
  } as unknown as Settings;
  assert.equal(applyControlAction(conflict, { set_unitext_enabled: true }), conflict);

  const conflictInboundFeatureDisabled = {
    ...conflict,
    features: { ...conflict.features, osc_inbound: false },
  } as unknown as Settings;
  assert.equal(applyControlAction(conflictInboundFeatureDisabled, { set_unitext_enabled: true }).unitext.enabled, true);
});
