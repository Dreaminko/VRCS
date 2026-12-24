import assert from "node:assert/strict";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { build } from "esbuild";

import {
  MAX_MICROPHONE_THRESHOLD_DBFS,
  MIN_MICROPHONE_LEVEL_DBFS,
} from "../src/capture/microphone-calibration.ts";
import type { AudioLevel } from "../src/capture/types.ts";

interface MeterElementMock {
  properties: Map<string, string>;
  attributes: Map<string, string>;
  style: { setProperty(name: string, value: string): void };
  setAttribute(name: string, value: string): void;
}

function createMeterElementMock(): MeterElementMock {
  const properties = new Map<string, string>();
  const attributes = new Map<string, string>();
  return {
    properties,
    attributes,
    style: {
      setProperty(name: string, value: string) {
        properties.set(name, value);
      },
    },
    setAttribute(name: string, value: string) {
      attributes.set(name, value);
    },
  };
}

interface AudioLevelMeterModule {
  levelPercent: (value: number) => number;
  applyMeterElement: (element: MeterElementMock | null, rmsDbfs: number, peakDbfs: number) => void;
  useAudioLevelMeter: (options: {
    source: AudioLevel["source"];
    level?: AudioLevel | null;
    active: boolean;
    isSpeech: (sample: AudioLevel) => boolean;
  }) => {
    meterRef: { current: MeterElementMock | null };
    liveMode: boolean;
    rmsDbfs: number;
    speech: boolean;
    meterStyle: Record<string, string | number> | undefined;
  };
}

interface HookHarness {
  render: <T>(fn: () => T) => T;
  unmount: () => void;
  getState: <T>(index: number) => T;
}

function createHookHarness(): HookHarness {
  const states: unknown[] = [];
  const refs: Array<{ current: unknown }> = [];
  const effects: Array<{ deps?: unknown[]; cleanup?: () => void }> = [];
  let stateIndex = 0;
  let refIndex = 0;
  let effectIndex = 0;
  let pendingEffects: Array<{ index: number; callback: () => void | (() => void); deps?: unknown[] }> = [];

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
    useEffect(callback: () => void | (() => void), deps?: unknown[]) {
      const idx = effectIndex++;
      pendingEffects.push({ index: idx, callback, deps });
    },
  };

  return Object.assign(hooks, {
    render<T>(fn: () => T): T {
      stateIndex = 0;
      refIndex = 0;
      effectIndex = 0;
      pendingEffects = [];
      const result = fn();
      for (const pending of pendingEffects) {
        const previous = effects[pending.index];
        const changed = !previous
          || !pending.deps
          || !previous.deps
          || pending.deps.length !== previous.deps.length
          || pending.deps.some((dep, i) => !Object.is(dep, previous.deps![i]));
        if (changed) {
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
    getState<T>(index: number): T {
      return states[index] as T;
    },
  });
}

async function loadAudioLevelMeterModule(t: test.TestContext) {
  const key = `audioLevelMeterTest${Math.random().toString(36).slice(2)}`;
  const harness = createHookHarness();
  const listeners = new Map<AudioLevel["source"], Set<(sample: AudioLevel | null) => void>>();
  const currentLevels = new Map<AudioLevel["source"], AudioLevel | null>();
  let subscribeCount = 0;
  let unsubscribeCount = 0;

  Object.assign(globalThis, {
    [key]: {
      react: harness,
      getAudioLevel: (source: AudioLevel["source"]) => currentLevels.get(source) ?? null,
      subscribeAudioLevel: (source: AudioLevel["source"], listener: (sample: AudioLevel | null) => void) => {
        subscribeCount += 1;
        const set = listeners.get(source) ?? new Set();
        set.add(listener);
        listeners.set(source, set);
        return () => {
          unsubscribeCount += 1;
          set.delete(listener);
        };
      },
    },
  });
  t.after(() => {
    harness.unmount();
    Reflect.deleteProperty(globalThis, key);
  });

  const bundle = await build({
    entryPoints: [fileURLToPath(new URL("../src/settings/sections/AudioLevelMeterSetting.tsx", import.meta.url))],
    bundle: true,
    write: false,
    format: "esm",
    platform: "node",
    jsx: "automatic",
    plugins: [{
      name: "audio-level-meter-test-mocks",
      setup(builder) {
        builder.onResolve(
          { filter: /^(react|react\/jsx-runtime|react-i18next)$|\/core-client\/realtime-state$|SettingsControls$/ },
          (args) => ({ path: args.path, namespace: "mock" }),
        );
        builder.onLoad({ filter: /.*/, namespace: "mock" }, (args) => {
          if (args.path === "react") {
            return { contents: `export const { useEffect, useRef, useState } = globalThis.${key}.react;` };
          }
          if (args.path === "react/jsx-runtime") {
            return { contents: `export const Fragment = Symbol("Fragment"); export const jsx = () => null; export const jsxs = () => null;` };
          }
          if (args.path === "react-i18next") {
            return { contents: `export const useTranslation = () => ({ t: (k) => k });` };
          }
          if (args.path.endsWith("/core-client/realtime-state")) {
            return {
              contents: `
                export const getAudioLevel = (...a) => globalThis.${key}.getAudioLevel(...a);
                export const subscribeAudioLevel = (...a) => globalThis.${key}.subscribeAudioLevel(...a);
              `,
            };
          }
          return { contents: `export const RangeField = () => null;` };
        });
      },
    }],
  });

  const mod = await import(`data:text/javascript;base64,${Buffer.from(bundle.outputFiles[0].text).toString("base64")}`) as AudioLevelMeterModule;

  return {
    mod,
    harness,
    publish(sample: AudioLevel) {
      currentLevels.set(sample.source, sample);
      for (const listener of listeners.get(sample.source) ?? []) {
        listener(sample);
      }
    },
    getCounts: () => ({ subscribeCount, unsubscribeCount }),
  };
}

test("levelPercent clamps values to the microphone dBFS range and maps linearly to 0..100", async (t) => {
  const { mod } = await loadAudioLevelMeterModule(t);

  assert.equal(mod.levelPercent(MIN_MICROPHONE_LEVEL_DBFS - 25), 0);
  assert.equal(mod.levelPercent(MIN_MICROPHONE_LEVEL_DBFS), 0);
  assert.equal(mod.levelPercent((MIN_MICROPHONE_LEVEL_DBFS + MAX_MICROPHONE_THRESHOLD_DBFS) / 2), 50);
  assert.equal(mod.levelPercent(MAX_MICROPHONE_THRESHOLD_DBFS), 100);
  assert.equal(mod.levelPercent(MAX_MICROPHONE_THRESHOLD_DBFS + 25), 100);
});

test("applyMeterElement updates CSS custom properties and rounded aria-valuenow", async (t) => {
  const { mod } = await loadAudioLevelMeterModule(t);
  const element = createMeterElementMock();

  // Safely ignores null element.
  assert.doesNotThrow(() => mod.applyMeterElement(null, -45, -24));

  // Midpoint RMS (-45 dBFS => 50% => scale 0.5) and peak (-10 dBFS => 100%).
  mod.applyMeterElement(element, -45, -10);
  assert.equal(element.properties.get("--microphone-level-scale"), "0.5");
  assert.equal(element.properties.get("--microphone-peak"), "100%");
  assert.equal(element.attributes.get("aria-valuenow"), "-45");

  // Out-of-range values clamp CSS custom properties while aria-valuenow rounds rmsDbfs.
  mod.applyMeterElement(element, -82.6, 5);
  assert.equal(element.properties.get("--microphone-level-scale"), "0");
  assert.equal(element.properties.get("--microphone-peak"), "100%");
  assert.equal(element.attributes.get("aria-valuenow"), "-83");
});

test("useAudioLevelMeter skips subscriptions in controlled mode and returns inline meterStyle", async (t) => {
  const { mod, harness, getCounts } = await loadAudioLevelMeterModule(t);

  const sample: AudioLevel = { type: "audio_level", source: "microphone", rms_dbfs: -45, peak_dbfs: -10, speech: true };
  const result = harness.render(() => mod.useAudioLevelMeter({
    source: "microphone",
    level: sample,
    active: true,
    isSpeech: (s) => s.speech,
  }));

  assert.equal(result.liveMode, false);
  assert.equal(result.rmsDbfs, -45);
  assert.equal(result.speech, true);
  assert.deepEqual(result.meterStyle, {
    "--microphone-level-scale": 0.5,
    "--microphone-peak": "100%",
  });
  assert.equal(getCounts().subscribeCount, 0);
});

test("useAudioLevelMeter does not resubscribe on predicate updates and resets when inactive", async (t) => {
  const { mod, harness, publish, getCounts } = await loadAudioLevelMeterModule(t);
  const originalRaf = globalThis.requestAnimationFrame;
  const originalCaf = globalThis.cancelAnimationFrame;
  const scheduled = new Map<number, FrameRequestCallback>();
  let nextId = 1;
  globalThis.requestAnimationFrame = (cb) => {
    const id = nextId++;
    scheduled.set(id, cb);
    return id;
  };
  globalThis.cancelAnimationFrame = (id) => {
    scheduled.delete(id);
  };
  t.after(() => {
    globalThis.requestAnimationFrame = originalRaf;
    globalThis.cancelAnimationFrame = originalCaf;
  });

  const element = createMeterElementMock();
  let threshold = -40;
  let active = true;

  const renderHook = () => harness.render(() => {
    const result = mod.useAudioLevelMeter({
      source: "microphone",
      level: undefined,
      active,
      isSpeech: (s) => s.rms_dbfs >= threshold,
    });
    result.meterRef.current = element;
    return result;
  });

  const initial = renderHook();
  assert.equal(initial.liveMode, true);
  assert.equal(initial.meterStyle, undefined);
  assert.equal(getCounts().subscribeCount, 1);

  // Updating threshold / predicate must not resubscribe.
  threshold = -50;
  renderHook();
  assert.equal(getCounts().subscribeCount, 1);
  assert.equal(getCounts().unsubscribeCount, 0);

  // Publish live sample and flush rAF; new threshold (-50) should classify -45 dBFS as speech.
  publish({ type: "audio_level", source: "microphone", rms_dbfs: -45, peak_dbfs: -24, speech: false });
  assert.equal(scheduled.size, 1);
  for (const [id, cb] of [...scheduled.entries()]) {
    scheduled.delete(id);
    cb(16);
  }
  assert.equal(element.properties.get("--microphone-level-scale"), "0.5");
  assert.equal(element.attributes.get("aria-valuenow"), "-45");
  assert.equal(renderHook().speech, true);

  // Deactivating in live mode resets liveSpeech and resets the meter element to MIN_MICROPHONE_LEVEL_DBFS.
  active = false;
  renderHook();
  assert.equal(getCounts().unsubscribeCount, 1);
  assert.equal(element.properties.get("--microphone-level-scale"), "0");
  assert.equal(element.properties.get("--microphone-peak"), "0%");
  assert.equal(element.attributes.get("aria-valuenow"), String(MIN_MICROPHONE_LEVEL_DBFS));
  assert.equal(renderHook().speech, false);
});
