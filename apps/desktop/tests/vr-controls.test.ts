import assert from "node:assert/strict";
import { fileURLToPath } from "node:url";
import test from "node:test";
import { build } from "esbuild";

import { createCaptureController } from "../src/capture/capture-control.ts";
import { createSettingsAutosave } from "../src/settings/settings-autosave.ts";
import { applyControlAction, createControlExecutor, photoGestureControlState } from "../src/vr-controls/actions.ts";
import type { ControlSnapshot } from "../src/vr-controls/protocol.ts";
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

function createVrBridgeHookHarness() {
  const states: unknown[] = [];
  const refs: Array<{ current: unknown }> = [];
  const memos: Array<{ deps?: unknown[]; value: unknown }> = [];
  const effects: Array<{ deps?: unknown[]; cleanup?: () => void }> = [];
  let stateIndex = 0;
  let refIndex = 0;
  let memoIndex = 0;
  let effectIndex = 0;
  let pendingEffects: Array<{ index: number; callback: () => void | (() => void); deps?: unknown[] }> = [];

  const depsChanged = (prev?: unknown[], next?: unknown[]) =>
    !prev || !next || prev.length !== next.length || next.some((dep, i) => !Object.is(dep, prev[i]));

  const hooks = {
    useState<T>(initial: T | (() => T)) {
      const idx = stateIndex++;
      if (!(idx in states)) {
        states[idx] = typeof initial === "function" ? (initial as () => T)() : initial;
      }
      const setState = (next: T | ((previous: T) => T)) => {
        states[idx] = typeof next === "function"
          ? (next as (previous: T) => T)(states[idx] as T)
          : next;
      };
      return [states[idx] as T, setState] as const;
    },
    useRef<T>(initial: T) {
      const idx = refIndex++;
      if (!(idx in refs)) refs[idx] = { current: initial };
      return refs[idx] as { current: T };
    },
    useMemo<T>(factory: () => T, deps?: unknown[]) {
      const idx = memoIndex++;
      const previous = memos[idx];
      if (!previous || depsChanged(previous.deps, deps)) {
        const value = factory();
        memos[idx] = { deps, value };
        return value;
      }
      return previous.value as T;
    },
    useEffect(callback: () => void | (() => void), deps?: unknown[]) {
      const idx = effectIndex++;
      pendingEffects.push({ index: idx, callback, deps });
    },
    useEffectEvent<T extends (...args: never[]) => unknown>(fn: T): T {
      const ref = hooks.useRef(fn);
      ref.current = fn;
      return ((...args: never[]) => ref.current(...args)) as T;
    },
  };

  return Object.assign(hooks, {
    render<T>(fn: () => T): T {
      stateIndex = 0;
      refIndex = 0;
      memoIndex = 0;
      effectIndex = 0;
      pendingEffects = [];
      const result = fn();
      for (const pending of pendingEffects) {
        const previous = effects[pending.index];
        if (!previous || depsChanged(previous.deps, pending.deps)) {
          previous?.cleanup?.();
          const cleanup = pending.callback();
          effects[pending.index] = {
            deps: pending.deps,
            cleanup: typeof cleanup === "function" ? cleanup : undefined,
          };
        }
      }
      return result;
    },
    unmount() {
      for (const effect of effects) {
        effect?.cleanup?.();
      }
      effects.length = 0;
    },
  });
}

test("useVrControlBridge republishes the UniText wrist item when only features.unitext toggles", async (t) => {
  const key = `vrControlBridgeTest${Math.random().toString(36).slice(2)}`;
  const harness = createVrBridgeHookHarness();
  const publishedSnapshots: Array<{ command: string; view: ControlSnapshot }> = [];
  const translate = (translationKey: string) => translationKey;
  let revisionCounter = 0;

  const previousDocument = globalThis.document;
  const previousWindow = globalThis.window;
  const previousMutationObserver = globalThis.MutationObserver;

  class StubMutationObserver {
    observe() {}
    disconnect() {}
  }

  Object.assign(globalThis, {
    document: { documentElement: { dataset: { theme: "dark" } } },
    window: {
      setTimeout: globalThis.setTimeout.bind(globalThis),
      clearTimeout: globalThis.clearTimeout.bind(globalThis),
      setInterval: globalThis.setInterval.bind(globalThis),
      clearInterval: globalThis.clearInterval.bind(globalThis),
    },
    MutationObserver: StubMutationObserver,
    [key]: {
      react: harness,
      t: translate,
      isTauri: () => true,
      listen: async () => () => {},
      invoke: async (command: string, payload?: { view?: ControlSnapshot }) => {
        if (command === "vr_overlay_control_ready" && payload?.view) {
          revisionCounter += 1;
          publishedSnapshots.push({ command, view: payload.view });
          return { ...payload.view, owner_epoch: 1, revision: revisionCounter };
        }
        if (command === "vr_overlay_control_update" && payload?.view) {
          revisionCounter += 1;
          publishedSnapshots.push({ command, view: payload.view });
          return { ...payload.view, revision: revisionCounter };
        }
        return undefined;
      },
    },
  });

  t.after(() => {
    harness.unmount();
    Reflect.deleteProperty(globalThis, key);
    if (previousDocument === undefined) Reflect.deleteProperty(globalThis, "document");
    else Object.assign(globalThis, { document: previousDocument });
    if (previousWindow === undefined) Reflect.deleteProperty(globalThis, "window");
    else Object.assign(globalThis, { window: previousWindow });
    if (previousMutationObserver === undefined) Reflect.deleteProperty(globalThis, "MutationObserver");
    else Object.assign(globalThis, { MutationObserver: previousMutationObserver });
  });

  const bundle = await build({
    entryPoints: [fileURLToPath(new URL("../src/vr-controls/useVrControlBridge.ts", import.meta.url))],
    bundle: true,
    write: false,
    format: "esm",
    platform: "node",
    define: { "import.meta.env.VITE_VRCS_SESSION_TOKEN": '""' },
    plugins: [{
      name: "vr-control-bridge-test-stubs",
      setup(pluginBuild) {
        pluginBuild.onResolve({ filter: /^(react|react-i18next|@tauri-apps\/api\/core|@tauri-apps\/api\/event)$/ }, (args) => ({
          path: args.path,
          namespace: "stub",
        }));
        pluginBuild.onLoad({ filter: /.*/, namespace: "stub" }, (args) => {
          if (args.path === "react") {
            return {
              contents: `export const { useEffect, useEffectEvent, useMemo, useRef, useState } = globalThis.${key}.react; export const useCallback = (fn) => fn; export const useSyncExternalStore = (_sub, getSnapshot) => getSnapshot();`,
            };
          }
          if (args.path === "react-i18next") {
            return { contents: `export const useTranslation = () => ({ t: globalThis.${key}.t });` };
          }
          if (args.path === "@tauri-apps/api/core") {
            return { contents: `export const invoke = (...args) => globalThis.${key}.invoke(...args); export const isTauri = () => globalThis.${key}.isTauri();` };
          }
          return { contents: `export const listen = (...args) => globalThis.${key}.listen(...args);` };
        });
      },
    }],
  });

  const code = bundle.outputFiles[0]?.text ?? "";
  const mod = await import(`data:text/javascript;base64,${Buffer.from(code, "utf8").toString("base64")}`) as {
    useVrControlBridge: (options: Record<string, unknown>) => number;
  };

  let currentSettings = {
    ...settings(),
    features: {
      vr_overlay: true,
      ocr: true,
      visual_question_answering: false,
      osc_inbound: false,
      unitext: true,
      automation: false,
    },
    audio: { output: { mode: "system", player_audio: { enabled: false } }, microphone: { mode: "default" } },
    vrchat_chatbox: { enabled: false },
    osc: { enabled: false, port: 9001, mute_sync_enabled: false, inbound: { enabled: false, port: 9002 } },
    unitext: { enabled: true, port: 9000 },
    translation: { mode: "disabled" },
    vision: { enabled: false, vr_enabled: false },
  } as unknown as Settings;

  const playerAudioStart = { notice: null, preparation: null, decide: () => {} };
  const renderBridge = () => harness.render(() => mod.useVrControlBridge({
    settings: currentSettings,
    getSettings: () => currentSettings,
    update: async (apply: (s: Settings) => Settings) => {
      currentSettings = apply(currentSettings);
      return currentSettings;
    },
    available: true,
    sceneCapture: false,
    requested: false,
    getRequested: () => false,
    running: false,
    busy: false,
    setCaptureRunning: async () => true,
    playerAudioStart,
  }));

  renderBridge();
  // Wait for async mount registration (listen + vr_overlay_control_ready + setEpoch).
  for (let i = 0; i < 10; i++) await Promise.resolve();
  assert.equal(renderBridge(), 1);
  assert.equal(publishedSnapshots.length, 1);
  assert.equal(publishedSnapshots[0].command, "vr_overlay_control_ready");
  assert.deepEqual(publishedSnapshots[0].view.items[6], {
    requested: true,
    effective: true,
    available: true,
    busy: false,
    label: "settings.unitext.title",
    reason: null,
    hidden: false,
  });

  // Toggle ONLY settings.features.unitext to false while keeping unitext.enabled = true.
  currentSettings = {
    ...currentSettings,
    features: { ...currentSettings.features, unitext: false },
  } as unknown as Settings;
  renderBridge();
  for (let i = 0; i < 5; i++) await Promise.resolve();

  assert.equal(publishedSnapshots.length, 2);
  assert.equal(publishedSnapshots[1].command, "vr_overlay_control_update");
  assert.deepEqual(publishedSnapshots[1].view.items[6], {
    requested: true,
    effective: false,
    available: false,
    busy: false,
    label: "settings.unitext.title",
    reason: "settings.vrOverlay.wristMenuFeatureDisabled",
    hidden: true,
  });

  // Toggle ONLY settings.features.unitext back to true.
  currentSettings = {
    ...currentSettings,
    features: { ...currentSettings.features, unitext: true },
  } as unknown as Settings;
  renderBridge();
  for (let i = 0; i < 5; i++) await Promise.resolve();

  assert.equal(publishedSnapshots.length, 3);
  assert.equal(publishedSnapshots[2].command, "vr_overlay_control_update");
  assert.deepEqual(publishedSnapshots[2].view.items[6], {
    requested: true,
    effective: true,
    available: true,
    busy: false,
    label: "settings.unitext.title",
    reason: null,
    hidden: false,
  });
});
