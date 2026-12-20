import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import vm from "node:vm";

import {
  CUSTOM_FONT_STORAGE_KEY,
  DEFAULT_CUSTOM_FONT,
  applyCustomFontToDocument,
  currentCustomFontPreference,
  formatCssFontFamily,
  initializeCustomFont,
  normalizeCustomFontPreference,
  readCustomFontPreference,
  sanitizeFontFamilyName,
  selectDefaultFont,
  selectSystemFont,
  subscribeCustomFontPreference,
  writeCustomFontPreference,
} from "../src/shared/custom-font.ts";
import { INTERFACE_LAYOUT_CHANGE_EVENT } from "../src/shared/interface-scale.ts";

const baseCss = readFileSync(new URL("../src/styles/base.css", import.meta.url), "utf8");
const themeBootJs = readFileSync(new URL("../public/theme-boot.js", import.meta.url), "utf8");

function installFakeWindow(storage = new Map<string, string>()) {
  const previousWindow = Object.getOwnPropertyDescriptor(globalThis, "window");
  const handlers = new Map<string, Set<(event: unknown) => void>>();
  const dispatched: string[] = [];
  Object.defineProperty(globalThis, "window", {
    configurable: true,
    value: {
      localStorage: {
        getItem: (key: string) => storage.get(key) ?? null,
        setItem: (key: string, value: string) => storage.set(key, value),
        removeItem: (key: string) => storage.delete(key),
      },
      matchMedia: () => ({ matches: false }),
      addEventListener: (type: string, handler: (event: unknown) => void) => {
        const set = handlers.get(type) ?? new Set();
        set.add(handler);
        handlers.set(type, set);
      },
      removeEventListener: (type: string, handler: (event: unknown) => void) => {
        handlers.get(type)?.delete(handler);
      },
      dispatchEvent: (event: { type: string }) => {
        dispatched.push(event.type);
        return true;
      },
    },
  });
  return {
    storage,
    handlers,
    dispatched,
    restore() {
      if (previousWindow) Object.defineProperty(globalThis, "window", previousWindow);
      else delete (globalThis as { window?: unknown }).window;
    },
  };
}

function installFakeDocument() {
  const previousDocument = Object.getOwnPropertyDescriptor(globalThis, "document");
  const attributes = new Map<string, string>();
  const styleProps = new Map<string, string>();
  Object.defineProperty(globalThis, "document", {
    configurable: true,
    value: {
      documentElement: {
        getAttribute: (name: string) => attributes.get(name) ?? null,
        setAttribute: (name: string, value: string) => attributes.set(name, value),
        removeAttribute: (name: string) => attributes.delete(name),
        style: {
          setProperty: (name: string, value: string) => styleProps.set(name, value),
          removeProperty: (name: string) => styleProps.delete(name),
        },
      },
    },
  });
  return {
    attributes,
    styleProps,
    restore() {
      if (previousDocument) Object.defineProperty(globalThis, "document", previousDocument);
      else delete (globalThis as { document?: unknown }).document;
    },
  };
}

test("sanitizes and formats CSS font family names safely", () => {
  assert.equal(sanitizeFontFamilyName("  Noto\u0000 Sans\n "), "Noto Sans");
  assert.equal(formatCssFontFamily("Segoe UI"), '"Segoe UI"');
  assert.equal(formatCssFontFamily('Weird "Font"\\Name'), '"Weird \\"Font\\"\\\\Name"');
  assert.equal(formatCssFontFamily("   \u0007\u001f  "), null);
});

test("normalizes persisted custom font preferences with default fallback", () => {
  assert.deepEqual(normalizeCustomFontPreference(null), DEFAULT_CUSTOM_FONT);
  assert.deepEqual(normalizeCustomFontPreference({ mode: "system", family: "" }), DEFAULT_CUSTOM_FONT);
  assert.deepEqual(
    normalizeCustomFontPreference({
      mode: "system",
      family: "Microsoft YaHei UI",
      displayName: "微软雅黑 UI",
    }),
    { mode: "system", family: "Microsoft YaHei UI", displayName: "微软雅黑 UI" },
  );
  assert.deepEqual(
    normalizeCustomFontPreference({
      mode: "file",
      family: "MyFont",
      fileName: "myfont.ttf",
      revision: 42,
    }),
    DEFAULT_CUSTOM_FONT,
  );
});

test("reads and writes custom font preference with invalid JSON and missing storage fallbacks", () => {
  const fake = installFakeWindow();
  try {
    assert.deepEqual(readCustomFontPreference(), DEFAULT_CUSTOM_FONT);

    fake.storage.set(CUSTOM_FONT_STORAGE_KEY, "{bad-json");
    assert.deepEqual(readCustomFontPreference(), DEFAULT_CUSTOM_FONT);

    writeCustomFontPreference({ mode: "system", family: "Cascadia Sans" });
    assert.deepEqual(readCustomFontPreference(), { mode: "system", family: "Cascadia Sans" });

    writeCustomFontPreference(DEFAULT_CUSTOM_FONT);
    assert.equal(fake.storage.has(CUSTOM_FONT_STORAGE_KEY), false);
    assert.deepEqual(readCustomFontPreference(), DEFAULT_CUSTOM_FONT);
  } finally {
    fake.restore();
  }

  const previousWindow = Object.getOwnPropertyDescriptor(globalThis, "window");
  delete (globalThis as { window?: unknown }).window;
  try {
    assert.deepEqual(readCustomFontPreference(), DEFAULT_CUSTOM_FONT);
    writeCustomFontPreference({ mode: "system", family: "Arial" });
  } finally {
    if (previousWindow) Object.defineProperty(globalThis, "window", previousWindow);
  }
});

test("applies and removes custom font attributes and CSS variable on document root", () => {
  const fakeWindow = installFakeWindow();
  const fakeDoc = installFakeDocument();
  try {
    applyCustomFontToDocument({ mode: "system", family: "Consolas" });
    assert.equal(fakeDoc.attributes.get("data-custom-font"), "true");
    assert.equal(fakeDoc.styleProps.get("--font-ui-custom"), '"Consolas"');
    assert.equal(fakeWindow.dispatched.at(-1), INTERFACE_LAYOUT_CHANGE_EVENT);

    applyCustomFontToDocument(DEFAULT_CUSTOM_FONT);
    assert.equal(fakeDoc.attributes.has("data-custom-font"), false);
    assert.equal(fakeDoc.styleProps.has("--font-ui-custom"), false);
  } finally {
    fakeDoc.restore();
    fakeWindow.restore();
  }
});

test("notifies subscribers for local updates and cross-window storage events", async () => {
  const fakeWindow = installFakeWindow();
  const fakeDoc = installFakeDocument();
  const events: string[] = [];
  try {
    const unsubscribe = subscribeCustomFontPreference(() => {
      const current = currentCustomFontPreference();
      events.push(current.mode === "default" ? "default" : `${current.mode}:${current.family}`);
    });
    assert.equal(fakeWindow.handlers.get("storage")?.size, 1);

    await selectSystemFont("Inter", "Inter");
    assert.deepEqual(events, ["system:Inter"]);

    fakeWindow.storage.set(
      CUSTOM_FONT_STORAGE_KEY,
      JSON.stringify({ mode: "system", family: "Sarasa Gothic SC" }),
    );
    for (const handler of fakeWindow.handlers.get("storage") ?? []) {
      handler({ key: CUSTOM_FONT_STORAGE_KEY });
    }
    assert.deepEqual(events, ["system:Inter", "system:Sarasa Gothic SC"]);

    await selectDefaultFont();
    assert.deepEqual(events, ["system:Inter", "system:Sarasa Gothic SC", "default"]);

    unsubscribe();
    assert.equal(fakeWindow.handlers.get("storage")?.size ?? 0, 0);
  } finally {
    fakeDoc.restore();
    fakeWindow.restore();
  }
});

test("keeps snapshot referentially stable and preserves initialized storage listener on unsubscribe", async () => {
  const fakeWindow = installFakeWindow();
  const fakeDoc = installFakeDocument();
  let cleanupInit: (() => void) | undefined;
  try {
    cleanupInit = initializeCustomFont();
    assert.equal(fakeWindow.handlers.get("storage")?.size, 1);

    await selectSystemFont("Segoe UI", "Segoe UI");
    assert.equal(Object.is(currentCustomFontPreference(), currentCustomFontPreference()), true);

    const unsubscribe = subscribeCustomFontPreference(() => undefined);
    assert.equal(fakeWindow.handlers.get("storage")?.size, 1);
    unsubscribe();
    assert.equal(fakeWindow.handlers.get("storage")?.size, 1);

    fakeWindow.storage.set(
      CUSTOM_FONT_STORAGE_KEY,
      JSON.stringify({ mode: "system", family: "Consolas" }),
    );
    for (const handler of fakeWindow.handlers.get("storage") ?? []) {
      handler({ key: CUSTOM_FONT_STORAGE_KEY });
    }
    assert.equal(fakeDoc.styleProps.get("--font-ui-custom"), '"Consolas"');

    cleanupInit();
    cleanupInit = undefined;
    assert.equal(fakeWindow.handlers.get("storage")?.size ?? 0, 0);
  } finally {
    cleanupInit?.();
    fakeDoc.restore();
    fakeWindow.restore();
  }
});

test("base.css overrides --font-ui and locale variables when data-custom-font is active", () => {
  assert.match(baseCss, /--font-ui-default:/);
  assert.match(baseCss, /--font-ui:\s*var\(--font-ui-default\);/);
  assert.match(baseCss, /:root\[data-custom-font="true"\]\s*\{[\s\S]*?--font-ui:\s*var\(--font-ui-custom\),\s*var\(--font-ui-default\)/);
  assert.match(baseCss, /:root\[data-custom-font="true"\]\s*\{[\s\S]*?--font-ui-zh-hans:\s*var\(--font-ui-custom\),\s*var\(--font-ui-zh-hans-default\)/);
  assert.match(baseCss, /:root\[data-custom-font="true"\]\s*\{[\s\S]*?--font-ui-ja:\s*var\(--font-ui-custom\),\s*var\(--font-ui-ja-default\)/);
});

test("theme-boot.js applies stored system font before first paint", () => {
  const attributes = new Map<string, string>();
  const styleProps = new Map<string, string>();
  const storage = new Map<string, string>([
    ["vrcs.theme", "dark"],
    [CUSTOM_FONT_STORAGE_KEY, JSON.stringify({ mode: "system", family: 'Noto "Sans' })],
  ]);
  const sandbox = {
    window: {
      localStorage: {
        getItem: (key: string) => storage.get(key) ?? null,
      },
      matchMedia: () => ({ matches: false }),
    },
    document: {
      documentElement: {
        setAttribute: (name: string, value: string) => attributes.set(name, value),
        style: {
          setProperty: (name: string, value: string) => styleProps.set(name, value),
        },
      },
    },
  };
  vm.runInNewContext(themeBootJs, sandbox);
  assert.equal(attributes.get("data-theme"), "dark");
  assert.equal(attributes.get("data-custom-font"), "true");
  assert.equal(styleProps.get("--font-ui-custom"), '"Noto \\"Sans"');
});
