import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

import { shouldMountVrBridges, shouldMountVrPlayerDisplayBridge } from "../src/app/vr-bridge-gating.ts";
import type { Capability, DesktopCapabilities, PlatformState } from "../src/core-client/capabilities.tsx";
import {
  mergePendingGlobalSearchOptions,
  resolveGlobalSearchShortcut,
} from "../src/search/global-search-activation.ts";
import { observeAndHighlightSetting } from "../src/settings/settings-highlight.ts";
import type { Settings } from "../src/settings/types.ts";
import { createLazyModuleLoader } from "../src/shared/lazy-module.ts";

const testDirectory = dirname(fileURLToPath(import.meta.url));
const desktopSrc = join(testDirectory, "..", "src");

function capability(supported: boolean, available = supported): Capability {
  return { supported, available, reason_code: supported ? null : "unsupported" };
}

function desktopCapabilities(vr: Partial<DesktopCapabilities["vr"]> = {}): DesktopCapabilities {
  return {
    os: "linux",
    arch: "x86_64",
    session_type: "wayland",
    screenshot: capability(true),
    always_on_top: capability(true),
    global_shortcuts: capability(true),
    shortcut_bindings: null,
    vr: {
      subtitles: vr.subtitles ?? capability(false),
      controller_input: vr.controller_input ?? capability(false),
      scene_capture: vr.scene_capture ?? capability(false),
    },
  };
}

function vrSettings(featureEnabled: boolean, overlayEnabled: boolean): Settings {
  return {
    features: { vr_overlay: featureEnabled },
    vr_overlay: { enabled: overlayEnabled },
  } as Settings;
}

test("createLazyModuleLoader caches resolved promises and clears rejected promises for retry", async () => {
  let attempts = 0;
  const loader = createLazyModuleLoader(async () => {
    attempts += 1;
    if (attempts === 1) throw new Error("chunk load failed");
    return { ready: true, attempt: attempts };
  });

  await assert.rejects(loader(), /chunk load failed/);
  const firstSuccess = await loader();
  const secondSuccess = await loader();

  assert.deepEqual(firstSuccess, { ready: true, attempt: 2 });
  assert.equal(secondSuccess, firstSuccess);
  assert.equal(attempts, 2);
});

test("shouldMountVrBridges gates mounting on desktop VR capabilities or vr_overlay feature flag", () => {
  const noCaps: PlatformState = { core: null, desktop: null };
  const nonVrCaps: PlatformState = { core: null, desktop: desktopCapabilities() };
  const controllerCaps: PlatformState = {
    core: null,
    desktop: desktopCapabilities({ controller_input: capability(true) }),
  };

  assert.equal(shouldMountVrBridges(noCaps, null), false);
  assert.equal(shouldMountVrBridges(nonVrCaps, vrSettings(false, false)), false);
  assert.equal(shouldMountVrBridges(controllerCaps, null), true);
  assert.equal(shouldMountVrBridges(controllerCaps, vrSettings(false, false)), true);
  assert.equal(shouldMountVrBridges(nonVrCaps, vrSettings(true, false)), true);
  assert.equal(shouldMountVrBridges(noCaps, vrSettings(true, true)), true);
});

test("shouldMountVrPlayerDisplayBridge requires active bridges, positive control epoch, and enabled overlay", () => {
  assert.equal(shouldMountVrPlayerDisplayBridge(false, 1, vrSettings(true, true)), false);
  assert.equal(shouldMountVrPlayerDisplayBridge(true, 0, vrSettings(true, true)), false);
  assert.equal(shouldMountVrPlayerDisplayBridge(true, 1, vrSettings(false, true)), false);
  assert.equal(shouldMountVrPlayerDisplayBridge(true, 1, vrSettings(true, false)), false);
  assert.equal(shouldMountVrPlayerDisplayBridge(true, 2, vrSettings(true, true)), true);
});

test("resolveGlobalSearchShortcut maps Ctrl/Cmd+K and Ctrl/Cmd+F without matching Alt combos", () => {
  assert.deepEqual(
    resolveGlobalSearchShortcut(
      { ctrlKey: true, metaKey: false, altKey: false, key: "k" },
      { page: "live", learningAvailable: true, selectedConversationId: "c1" },
    ),
    { tab: "all" },
  );
  assert.equal(
    resolveGlobalSearchShortcut(
      { ctrlKey: true, metaKey: false, altKey: true, key: "k" },
      { page: "live", learningAvailable: true },
    ),
    null,
  );
  assert.deepEqual(
    resolveGlobalSearchShortcut(
      { ctrlKey: false, metaKey: true, altKey: false, key: "F" },
      { page: "learning", learningAvailable: true },
    ),
    { tab: "learning" },
  );
  assert.deepEqual(
    resolveGlobalSearchShortcut(
      { ctrlKey: true, metaKey: false, altKey: false, key: "f" },
      { page: "settings", learningAvailable: false },
    ),
    { tab: "settings" },
  );
  assert.deepEqual(
    resolveGlobalSearchShortcut(
      { ctrlKey: true, metaKey: false, altKey: false, key: "f" },
      { page: "live", learningAvailable: true, selectedConversationId: "conv-42" },
    ),
    { tab: "subtitles", currentConversationOnly: true },
  );
});

test("mergePendingGlobalSearchOptions preserves typed draft query and player filter handoff options", () => {
  const fromPlayerClick = mergePendingGlobalSearchOptions(null, {
    tab: "subtitles",
    currentConversationOnly: true,
    speakerId: "usr_123",
    filtersOpen: true,
    query: "",
  });
  assert.deepEqual(fromPlayerClick, {
    tab: "subtitles",
    currentConversationOnly: true,
    speakerId: "usr_123",
    filtersOpen: true,
    query: "",
  });

  const typedWhileLoading = mergePendingGlobalSearchOptions(
    { tab: "all" },
    { query: "translation" },
    "trans",
  );
  assert.deepEqual(typedWhileLoading, { tab: "all", query: "translation" });

  const preservesDraftWhenNextOmitsQuery = mergePendingGlobalSearchOptions(
    null,
    { tab: "settings" },
    "osc",
  );
  assert.deepEqual(preservesDraftWhenNextOmitsQuery, { tab: "settings", query: "osc" });
});

test("observeAndHighlightSetting waits for async lazy settings panel mount before scrolling and highlighting", () => {
  let mountedPanel: HTMLElement | null = null;
  const observerState: { callback: (() => void) | null; disconnected: boolean } = {
    callback: null,
    disconnected: false,
  };
  let scrolledWith: ScrollIntoViewOptions | null = null;
  const classes = new Set<string>();
  const timers = new Map<number, { fn: () => void; ms: number }>();
  let nextTimerId = 1;

  const container = {
    classList: {
      add: (name: string) => classes.add(name),
      remove: (name: string) => classes.delete(name),
    },
    offsetWidth: 120,
    scrollIntoView: (opts: ScrollIntoViewOptions) => {
      scrolledWith = opts;
    },
  } as unknown as HTMLElement;

  const label = {
    textContent: "VR Overlay",
    closest: () => container,
  } as unknown as HTMLElement;

  const panel = {
    querySelectorAll: (selector: string) => (selector.includes("label") ? [label] : []),
  } as unknown as HTMLElement;

  const dispose = observeAndHighlightSetting({
    panelId: "settings-panel-vr_overlay",
    targetText: "VR Overlay",
    observeRoot: {} as Node,
    reducedMotion: true,
    getElementById: (id) => (id === "settings-panel-vr_overlay" ? mountedPanel : null),
    createObserver: (cb) => {
      observerState.callback = cb;
      return {
        observe: () => undefined,
        disconnect: () => {
          observerState.disconnected = true;
        },
      };
    },
    requestFrame: (cb) => {
      cb();
      return 1;
    },
    cancelFrame: () => undefined,
    setTimer: (fn, ms) => {
      const id = nextTimerId++;
      timers.set(id, { fn, ms });
      return id;
    },
    clearTimer: (id) => {
      timers.delete(id);
    },
  });

  // Panel is not mounted yet; observer should be waiting.
  assert.ok(observerState.callback !== null, "MutationObserver should be registered while lazy section is loading");
  assert.equal(classes.has("settings-search-highlight"), false);
  assert.equal(observerState.disconnected, false);

  // Simulate lazy section mounting asynchronously.
  mountedPanel = panel;
  observerState.callback();

  assert.equal(observerState.disconnected, true, "Observer should disconnect once target is highlighted");
  assert.deepEqual(scrolledWith, { behavior: "auto", block: "center" });
  assert.equal(classes.has("settings-search-highlight"), true);

  // Trigger highlight expiration timer.
  for (const { fn, ms } of timers.values()) {
    if (ms === 1600) fn();
  }
  assert.equal(classes.has("settings-search-highlight"), false);

  dispose();
});

test("settings sections are statically imported while global search popover and VR bridges stay lazy-loaded", () => {
  const settingsPanel = readFileSync(join(desktopSrc, "settings/SettingsPanel.tsx"), "utf8");
  const sectionNames = [
    "ApiSettingsSection",
    "CaptureSettingsSection",
    "GlossarySettingsSection",
    "LearningSettingsSection",
    "RecognitionSettingsSection",
    "ConnectionSettingsSection",
    "AboutSettingsSection",
    "SystemSettingsSection",
    "TranslationSettingsSection",
    "OcrSettingsSection",
    "VrOverlaySettingsSection",
  ];
  for (const name of sectionNames) {
    assert.match(
      settingsPanel,
      new RegExp(`^import\\s+(?!type\\b).*\\b${name}\\b`, "m"),
      `SettingsPanel.tsx must statically import ${name}`,
    );
  }
  assert.doesNotMatch(settingsPanel, /\bSuspense\b/);
  assert.doesNotMatch(settingsPanel, /\blazy\(/);
  assert.doesNotMatch(settingsPanel, /section-loaders/);

  const desktopShell = readFileSync(join(desktopSrc, "app/DesktopShell.tsx"), "utf8");
  const globalSearch = readFileSync(join(desktopSrc, "search/GlobalSearch.tsx"), "utf8");
  for (const source of [desktopShell, globalSearch]) {
    assert.doesNotMatch(source, /^import\s+(?!type\b).*settings-index/m);
    assert.doesNotMatch(source, /^import\s+(?!type\b).*useGlobalSearch/m);
    assert.doesNotMatch(source, /^import\s+(?!type\b).*GlobalSearchPopover/m);
  }

  const appSource = readFileSync(join(desktopSrc, "app/App.tsx"), "utf8");
  for (const bridge of ["useVrDashboardBridge", "useVrControlBridge", "useVrPlayerDisplayBridge"]) {
    assert.doesNotMatch(
      appSource,
      new RegExp(`^import\\s+(?!type\\b).*\\b${bridge}\\b`, "m"),
      `App.tsx must not statically import ${bridge}`,
    );
  }

  const selectionToolOverlays = readFileSync(join(desktopSrc, "app/SelectionToolOverlays.tsx"), "utf8");
  assert.doesNotMatch(
    selectionToolOverlays,
    /^import\s+(?!type\b).*\bSelectionAiPopover\b/m,
    "SelectionToolOverlays.tsx must not statically import SelectionAiPopover",
  );

  const softwareUpdateSettings = readFileSync(join(desktopSrc, "updates/SoftwareUpdateSettings.tsx"), "utf8");
  assert.doesNotMatch(
    softwareUpdateSettings,
    /^import\s+(?!type\b).*\bChangelogDialog\b/m,
    "SoftwareUpdateSettings.tsx must not statically import ChangelogDialog",
  );
});
