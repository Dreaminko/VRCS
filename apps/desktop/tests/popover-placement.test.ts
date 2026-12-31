import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import test from "node:test";
import { build } from "esbuild";
import { computePosition, flip, hide, offset, shift, size } from "@floating-ui/react";
import type { MiddlewareData, Placement, Strategy } from "@floating-ui/react";

import { INTERFACE_LAYOUT_CHANGE_EVENT } from "../src/shared/interface-scale-event.ts";
import {
  buildCollisionPadding,
  createPointVirtualElement,
  createRangeVirtualElement,
  createRectVirtualElement,
  parseCssLengthPx,
  readFloatingViewportInsets,
  resolveFloatingSide,
  toFloatingPlacement,
} from "../src/shared/hooks/use-floating-layer.ts";

const desktopDirectory = join(dirname(fileURLToPath(import.meta.url)), "..");

function createMockPlatform(viewportWidth: number, viewportHeight: number) {
  return {
    getElementRects: async ({
      reference,
      floating,
    }: {
      reference: { getBoundingClientRect: () => DOMRect };
      floating: { width: number; height: number };
    }) => {
      const refRect = reference.getBoundingClientRect();
      return {
        reference: {
          x: refRect.left,
          y: refRect.top,
          width: refRect.width,
          height: refRect.height,
        },
        floating: {
          x: 0,
          y: 0,
          width: floating.width,
          height: floating.height,
        },
      };
    },
    getClippingRect: async () => ({
      x: 0,
      y: 0,
      width: viewportWidth,
      height: viewportHeight,
    }),
    getDimensions: async (element: { width: number; height: number }) => ({
      width: element.width,
      height: element.height,
    }),
    getDocumentElement: () => ({}),
    getOffsetParent: async () => null,
    getScale: async () => ({ x: 1, y: 1 }),
    convertOffsetParentRelativeRectToViewportRelativeRect: async ({ rect }: { rect: unknown }) => rect,
    isElement: () => true,
    isRTL: async () => false,
  };
}

test("resolveFloatingSide and toFloatingPlacement map preferred and resolved sides consistently", () => {
  assert.equal(toFloatingPlacement("auto"), "bottom");
  assert.equal(toFloatingPlacement("below"), "bottom");
  assert.equal(toFloatingPlacement("above"), "top");
  assert.equal(toFloatingPlacement("left"), "left-start");
  assert.equal(toFloatingPlacement("right"), "right-start");

  assert.equal(resolveFloatingSide("bottom"), "below");
  assert.equal(resolveFloatingSide("bottom-start"), "below");
  assert.equal(resolveFloatingSide("top"), "above");
  assert.equal(resolveFloatingSide("top-end"), "above");
  assert.equal(resolveFloatingSide("left-start"), "left");
  assert.equal(resolveFloatingSide("right-start"), "right");
});

test("parseCssLengthPx parses resolved pixels and calc sums safely", () => {
  assert.equal(parseCssLengthPx("54px", 40), 54);
  assert.equal(parseCssLengthPx(" 96.4px ", 0), 96);
  assert.equal(parseCssLengthPx("calc(24px + 60px + 12px)", 0), 96);
  assert.equal(parseCssLengthPx("-10px", 0), 0);
  assert.equal(parseCssLengthPx("", 40), 40);
  assert.equal(parseCssLengthPx(null, 40), 40);
});

test("virtual element builders wrap points, rects, and fallback anchors as DOMRects", () => {
  const point = createPointVirtualElement(120, 240);
  const pointRect = point.getBoundingClientRect();
  assert.equal(pointRect.left, 120);
  assert.equal(pointRect.top, 240);
  assert.equal(pointRect.width, 0);
  assert.equal(pointRect.height, 0);

  const rectEl = createRectVirtualElement({ top: 100, bottom: 130, left: 20, right: 220 });
  const rect = rectEl.getBoundingClientRect();
  assert.equal(rect.top, 100);
  assert.equal(rect.bottom, 130);
  assert.equal(rect.width, 200);
  assert.equal(rect.height, 30);

  const fallback = createRangeVirtualElement(null, { top: 200, bottom: 224, centerX: 350, left: 320, right: 380 });
  assert.ok(fallback);
  const fallbackRect = fallback.getBoundingClientRect();
  assert.equal(fallbackRect.left, 320);
  assert.equal(fallbackRect.top, 200);
  assert.equal(fallbackRect.width, 60);
  assert.equal(fallbackRect.height, 24);
});

test("Floating UI middleware flips above when bottom inset leaves insufficient room below", async () => {
  const anchor = createRectVirtualElement({ top: 650, bottom: 682, left: 360, right: 480 });
  const floatingEl = { width: 300, height: 160 } as unknown as HTMLElement;

  const withoutBottomInset = await computePosition(anchor, floatingEl, {
    platform: createMockPlatform(1024, 880) as never,
    placement: "bottom",
    middleware: [
      offset(10),
      flip({ padding: buildCollisionPadding(12, { top: 44, bottom: 0 }) }),
      shift({ padding: buildCollisionPadding(12, { top: 44, bottom: 0 }) }),
    ],
  });
  assert.equal(resolveFloatingSide(withoutBottomInset.placement), "below");

  const withBottomInset = await computePosition(anchor, floatingEl, {
    platform: createMockPlatform(1024, 880) as never,
    placement: "bottom",
    middleware: [
      offset(10),
      flip({ padding: buildCollisionPadding(12, { top: 44, bottom: 84 }) }),
      shift({ padding: buildCollisionPadding(12, { top: 44, bottom: 84 }) }),
    ],
  });
  assert.equal(resolveFloatingSide(withBottomInset.placement), "above");
});

test("Floating UI middleware shifts inside viewport edges and reports available size and anchor hiding", async () => {
  const anchor = createRectVirtualElement({ top: 260, bottom: 284, left: 320, right: 380 });
  const floatingEl = { width: 360, height: 180 } as unknown as HTMLElement;
  const padding = buildCollisionPadding(12, { top: 40, bottom: 0 });
  let measuredAvailable = { width: 0, height: 0 };

  const result = await computePosition(anchor, floatingEl, {
    platform: createMockPlatform(400, 420) as never,
    placement: "bottom",
    middleware: [
      offset(10),
      flip({ padding }),
      shift({ padding }),
      size({
        padding,
        apply({ availableWidth, availableHeight }) {
          measuredAvailable = {
            width: Math.floor(availableWidth),
            height: Math.floor(availableHeight),
          };
        },
      }),
      hide({ padding: { top: 40, bottom: 0, left: 0, right: 0 } }),
    ],
  });

  assert.equal(resolveFloatingSide(result.placement), "above");
  assert.ok(result.x >= 12);
  assert.ok(result.x + 360 <= 400 - 12);
  assert.equal(measuredAvailable.width, 376);
  assert.equal(result.middlewareData.hide?.referenceHidden, false);

  const hiddenAnchor = createRectVirtualElement({ top: 10, bottom: 38, left: 100, right: 150 });
  const hiddenResult = await computePosition(hiddenAnchor, floatingEl, {
    platform: createMockPlatform(800, 600) as never,
    placement: "bottom",
    middleware: [
      hide({ padding: { top: 40, bottom: 0, left: 0, right: 0 } }),
    ],
  });
  assert.equal(hiddenResult.middlewareData.hide?.referenceHidden, true);
});

test("use-floating-layer.ts reads CSS custom properties without scraping chrome DOM selectors", () => {
  const hookSource = readFileSync(
    join(desktopDirectory, "src", "shared", "hooks", "use-floating-layer.ts"),
    "utf8",
  );
  assert.doesNotMatch(hookSource, /document\.querySelector/);
  assert.doesNotMatch(hookSource, /\.window-chrome\.window-chrome-has-center|\.bottom-dock|\.chatbox-composer/);
  assert.match(hookSource, /--floating-inset-top/);
  assert.match(hookSource, /--floating-inset-bottom/);

  const baseCss = readFileSync(
    join(desktopDirectory, "src", "styles", "base.css"),
    "utf8",
  );
  assert.match(baseCss, /--floating-inset-top:\s*40px;/);
  assert.match(baseCss, /--floating-inset-bottom:\s*0px;/);

  const defaults = readFloatingViewportInsets(null);
  assert.deepEqual(defaults, { top: 40, bottom: 0 });
});

interface EffectEntry {
  deps: unknown[] | undefined;
  cleanup: (() => void) | void;
  pending: (() => (() => void) | void) | null;
}

function createHookRunner() {
  const slots: unknown[] = [];
  const layoutEffects: EffectEntry[] = [];
  const passiveEffects: EffectEntry[] = [];
  let index = 0;
  let dirty = false;

  const depsChanged = (prev: unknown[] | undefined, next: unknown[] | undefined) => {
    if (!prev || !next) return true;
    if (prev.length !== next.length) return true;
    return next.some((dep, i) => !Object.is(dep, prev[i]));
  };

  const hooks = {
    useState<T>(initial: T | (() => T)) {
      const slot = index++;
      if (!(slot in slots)) {
        slots[slot] = typeof initial === "function" ? (initial as () => T)() : initial;
      }
      const setState = (next: T | ((prev: T) => T)) => {
        const current = slots[slot] as T;
        const resolved = typeof next === "function" ? (next as (prev: T) => T)(current) : next;
        if (!Object.is(current, resolved)) {
          slots[slot] = resolved;
          dirty = true;
        }
      };
      return [slots[slot] as T, setState] as const;
    },
    useRef<T>(initial: T) {
      const slot = index++;
      if (!(slot in slots)) {
        slots[slot] = { current: initial };
      }
      return slots[slot] as { current: T };
    },
    useMemo<T>(factory: () => T, deps: unknown[]) {
      const slot = index++;
      const previous = slots[slot] as { deps: unknown[]; value: T } | undefined;
      if (!previous || depsChanged(previous.deps, deps)) {
        slots[slot] = { deps, value: factory() };
      }
      return (slots[slot] as { value: T }).value;
    },
    useCallback<T>(fn: T, deps: unknown[]) {
      const slot = index++;
      const previous = slots[slot] as { deps: unknown[]; value: T } | undefined;
      if (!previous || depsChanged(previous.deps, deps)) {
        slots[slot] = { deps, value: fn };
      }
      return (slots[slot] as { value: T }).value;
    },
    useLayoutEffect(effect: () => (() => void) | void, deps?: unknown[]) {
      const slot = index++;
      const entry = (slots[slot] as EffectEntry | undefined) ?? { deps: undefined, cleanup: undefined, pending: null };
      slots[slot] = entry;
      if (entry.deps === undefined || depsChanged(entry.deps, deps)) {
        entry.deps = deps;
        entry.pending = effect;
        if (!layoutEffects.includes(entry)) layoutEffects.push(entry);
      }
    },
    useEffect(effect: () => (() => void) | void, deps?: unknown[]) {
      const slot = index++;
      const entry = (slots[slot] as EffectEntry | undefined) ?? { deps: undefined, cleanup: undefined, pending: null };
      slots[slot] = entry;
      if (entry.deps === undefined || depsChanged(entry.deps, deps)) {
        entry.deps = deps;
        entry.pending = effect;
        if (!passiveEffects.includes(entry)) passiveEffects.push(entry);
      }
    },
  };

  const flushEffects = (list: EffectEntry[]) => {
    for (const entry of list) {
      if (entry.pending) {
        const run = entry.pending;
        entry.pending = null;
        if (typeof entry.cleanup === "function") entry.cleanup();
        entry.cleanup = run();
      }
    }
  };

  function run<T>(renderFn: () => T): T {
    let result!: T;
    for (let pass = 0; pass < 12; pass++) {
      dirty = false;
      index = 0;
      result = renderFn();
      flushEffects(layoutEffects);
      if (dirty) continue;
      flushEffects(passiveEffects);
      if (!dirty) return result;
    }
    throw new Error("Hook runner exceeded maximum render passes");
  }

  function unmount() {
    for (const entry of [...layoutEffects, ...passiveEffects]) {
      if (typeof entry.cleanup === "function") {
        entry.cleanup();
        entry.cleanup = undefined;
      }
    }
  }

  return { hooks, run, unmount };
}

interface MockFloatingResult {
  x: number;
  y: number;
  strategy: Strategy;
  placement: Placement;
  isPositioned: boolean;
  middlewareData: MiddlewareData;
  update: () => void;
  refs: {
    setReference: (node: unknown) => void;
    setFloating: (node: unknown) => void;
  };
  context: Record<string, unknown>;
}

async function loadFloatingLayerHook(options: {
  hooks: ReturnType<typeof createHookRunner>["hooks"];
  useFloating: () => MockFloatingResult;
  useInteractions: () => {
    getReferenceProps: () => Record<string, unknown>;
    getFloatingProps: () => Record<string, unknown>;
    getItemProps: () => Record<string, unknown>;
  };
}) {
  const key = `floatingLayerTest_${Math.random().toString(36).slice(2)}`;
  Object.assign(globalThis, {
    [key]: {
      hooks: options.hooks,
      useFloating: options.useFloating,
      useInteractions: options.useInteractions,
      useDismiss: () => ({}),
      noopMiddleware: () => ({ name: "noop", fn: () => ({}) }),
      autoUpdate: () => () => {},
    },
  });

  const bundle = await build({
    entryPoints: [fileURLToPath(new URL("../src/shared/hooks/use-floating-layer.ts", import.meta.url))],
    bundle: true,
    write: false,
    format: "esm",
    platform: "node",
    plugins: [{
      name: "floating-layer-test-stubs",
      setup(builder) {
        builder.onResolve({ filter: /^react$|^@floating-ui\/react$/ }, (args) => ({
          path: args.path,
          namespace: "test",
        }));
        builder.onLoad({ filter: /.*/, namespace: "test" }, (args) => {
          if (args.path === "react") {
            return {
              contents: `export const { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } = globalThis.${key}.hooks;`,
            };
          }
          return {
            contents: `
              export const arrow = (...a) => globalThis.${key}.noopMiddleware(...a);
              export const autoUpdate = globalThis.${key}.autoUpdate;
              export const flip = (...a) => globalThis.${key}.noopMiddleware(...a);
              export const hide = (...a) => globalThis.${key}.noopMiddleware(...a);
              export const offset = (...a) => globalThis.${key}.noopMiddleware(...a);
              export const shift = (...a) => globalThis.${key}.noopMiddleware(...a);
              export const size = (...a) => globalThis.${key}.noopMiddleware(...a);
              export const useDismiss = (...a) => globalThis.${key}.useDismiss(...a);
              export const useFloating = (...a) => globalThis.${key}.useFloating(...a);
              export const useInteractions = (...a) => globalThis.${key}.useInteractions(...a);
            `,
          };
        });
      },
    }],
  });

  const mod = await import(
    `data:text/javascript;base64,${Buffer.from(bundle.outputFiles[0].text).toString("base64")}`
  ) as typeof import("../src/shared/hooks/use-floating-layer.ts");

  return {
    useFloatingLayer: mod.useFloatingLayer,
    cleanup() {
      delete (globalThis as Record<string, unknown>)[key];
    },
  };
}

test("useFloatingLayer preserves last positioned state during exit transitions until anchor changes or reopen", async () => {
  const runner = createHookRunner();
  const refs = {
    setReference: () => {},
    setFloating: () => {},
  };
  const update = () => {};
  const interactions = {
    getReferenceProps: () => ({}),
    getFloatingProps: () => ({}),
    getItemProps: () => ({}),
  };

  let floatingState: MockFloatingResult = {
    x: 312,
    y: 184,
    strategy: "fixed",
    placement: "top-end",
    isPositioned: true,
    middlewareData: { arrow: { x: 44, y: 12, centerOffset: 0 } },
    update,
    refs,
    context: {},
  };

  const { useFloatingLayer, cleanup } = await loadFloatingLayerHook({
    hooks: runner.hooks,
    useFloating: () => floatingState,
    useInteractions: () => interactions,
  });

  try {
    const anchorA = createRectVirtualElement({ top: 200, bottom: 236, left: 40, right: 240 });
    const openResult = runner.run(() => useFloatingLayer({
      open: true,
      anchor: anchorA,
      placement: "bottom",
      viewportInsets: false,
    }));

    assert.equal(openResult.isPositioned, true);
    assert.deepEqual(openResult.positionStyle, { position: "fixed", top: 184, left: 312 });
    assert.equal(openResult.side, "above");
    assert.equal(openResult.placement, "top-end");
    assert.equal(openResult.arrowX, 44);
    assert.equal(openResult.arrowY, 12);

    // Simulate @floating-ui/react resetting isPositioned/coords/placement when open transitions to false
    floatingState = {
      x: 0,
      y: 0,
      strategy: "fixed",
      placement: "bottom",
      isPositioned: false,
      middlewareData: {},
      update,
      refs,
      context: {},
    };

    const closingResult = runner.run(() => useFloatingLayer({
      open: false,
      anchor: anchorA,
      placement: "bottom",
      viewportInsets: false,
    }));

    assert.equal(closingResult.isPositioned, true);
    assert.deepEqual(closingResult.positionStyle, { position: "fixed", top: 184, left: 312 });
    assert.equal(closingResult.positionStyle.visibility, undefined);
    assert.equal(closingResult.x, 312);
    assert.equal(closingResult.y, 184);
    assert.equal(closingResult.placement, "top-end");
    assert.equal(closingResult.side, "above");
    assert.equal(closingResult.arrowX, 44);
    assert.equal(closingResult.arrowY, 12);

    // Detached SubtitleAnalysisPopover left stays at positioned x instead of falling back to 16
    const detachedLeft = closingResult.isPositioned ? Math.round(closingResult.x) : 16;
    assert.equal(detachedLeft, 312);

    // ConversationHoverCard arrowTop uses preserved y instead of falling back to anchorRect.top
    const anchorRect = { top: 200, height: 36 };
    const anchorCenterY = anchorRect.top + anchorRect.height / 2;
    const arrowTop = Math.max(18, Math.min(anchorCenterY - (closingResult.isPositioned ? closingResult.y : anchorRect.top), 240 - 18));
    assert.equal(arrowTop, 34);

    // Re-opening before @floating-ui/react computes fresh coordinates hides until positioned
    const reopeningResult = runner.run(() => useFloatingLayer({
      open: true,
      anchor: anchorA,
      placement: "bottom",
      viewportInsets: false,
    }));
    assert.equal(reopeningResult.isPositioned, false);
    assert.deepEqual(reopeningResult.positionStyle, {
      position: "fixed",
      top: 0,
      left: 0,
      visibility: "hidden",
    });

    // Changing anchor while closed invalidates the cached snapshot
    const anchorB = createRectVirtualElement({ top: 320, bottom: 356, left: 40, right: 240 });
    const changedAnchorResult = runner.run(() => useFloatingLayer({
      open: false,
      anchor: anchorB,
      placement: "bottom",
      viewportInsets: false,
    }));
    assert.equal(changedAnchorResult.isPositioned, false);
    assert.deepEqual(changedAnchorResult.positionStyle, {
      position: "fixed",
      top: 0,
      left: 0,
      visibility: "hidden",
    });
  } finally {
    runner.unmount();
    cleanup();
  }
});

test("useFloatingLayer invalidates cached position when a RefObject anchor's current element changes", async () => {
  const runner = createHookRunner();
  const refs = { setReference: () => {}, setFloating: () => {} };
  const update = () => {};
  const interactions = {
    getReferenceProps: () => ({}),
    getFloatingProps: () => ({}),
    getItemProps: () => ({}),
  };

  let floatingState: MockFloatingResult = {
    x: 140,
    y: 96,
    strategy: "fixed",
    placement: "left-start",
    isPositioned: true,
    middlewareData: { arrow: { y: 20, centerOffset: 0 } },
    update,
    refs,
    context: {},
  };

  const { useFloatingLayer, cleanup } = await loadFloatingLayerHook({
    hooks: runner.hooks,
    useFloating: () => floatingState,
    useInteractions: () => interactions,
  });

  try {
    const elA = { id: "a" } as unknown as HTMLElement;
    const elB = { id: "b" } as unknown as HTMLElement;
    const anchorRef = { current: elA };

    runner.run(() => useFloatingLayer({
      open: true,
      anchor: anchorRef,
      viewportInsets: false,
    }));

    floatingState = {
      x: 0,
      y: 0,
      strategy: "fixed",
      placement: "bottom",
      isPositioned: false,
      middlewareData: {},
      update,
      refs,
      context: {},
    };

    const closingSameEl = runner.run(() => useFloatingLayer({
      open: false,
      anchor: anchorRef,
      viewportInsets: false,
    }));
    assert.equal(closingSameEl.isPositioned, true);
    assert.equal(closingSameEl.side, "left");
    assert.equal(closingSameEl.arrowY, 20);

    anchorRef.current = elB;
    const closingNewEl = runner.run(() => useFloatingLayer({
      open: false,
      anchor: anchorRef,
      viewportInsets: false,
    }));
    assert.equal(closingNewEl.isPositioned, false);
    assert.equal(closingNewEl.positionStyle.visibility, "hidden");
  } finally {
    runner.unmount();
    cleanup();
  }
});

test("useFloatingLayer memoizes return object and avoids re-subscribing layout listener on re-render", async () => {
  const runner = createHookRunner();
  const refs = { setReference: () => {}, setFloating: () => {} };
  let updateCalls = 0;
  const update = () => {
    updateCalls += 1;
  };
  const interactions = {
    getReferenceProps: () => ({}),
    getFloatingProps: () => ({}),
    getItemProps: () => ({}),
  };

  let floatingState: MockFloatingResult = {
    x: 200,
    y: 120,
    strategy: "fixed",
    placement: "bottom",
    isPositioned: true,
    middlewareData: {},
    update,
    refs,
    context: {},
  };

  const listeners = new Map<string, Set<EventListener>>();
  let addCount = 0;
  let removeCount = 0;
  const originalWindow = globalThis.window;
  Object.defineProperty(globalThis, "window", {
    configurable: true,
    value: {
      addEventListener(type: string, listener: EventListener) {
        if (type === INTERFACE_LAYOUT_CHANGE_EVENT) addCount += 1;
        const set = listeners.get(type) ?? new Set();
        set.add(listener);
        listeners.set(type, set);
      },
      removeEventListener(type: string, listener: EventListener) {
        if (type === INTERFACE_LAYOUT_CHANGE_EVENT) removeCount += 1;
        listeners.get(type)?.delete(listener);
      },
    },
  });

  const { useFloatingLayer, cleanup } = await loadFloatingLayerHook({
    hooks: runner.hooks,
    useFloating: () => floatingState,
    useInteractions: () => interactions,
  });

  try {
    const anchor = createPointVirtualElement(100, 100);
    const first = runner.run(() => useFloatingLayer({
      open: true,
      anchor,
      viewportInsets: false,
    }));
    const second = runner.run(() => useFloatingLayer({
      open: true,
      anchor,
      viewportInsets: false,
    }));

    assert.equal(Object.is(first, second), true);
    assert.equal(Object.is(first.positionStyle, second.positionStyle), true);
    assert.equal(addCount, 1);
    assert.equal(removeCount, 0);

    // Simulate useFloating returning a new object reference with the same stable update function
    floatingState = {
      ...floatingState,
      x: 210,
      y: 125,
    };
    runner.run(() => useFloatingLayer({
      open: true,
      anchor,
      viewportInsets: false,
    }));

    assert.equal(addCount, 1);
    assert.equal(removeCount, 0);

    // Dispatch layout change event and verify stable listener calls update() once
    for (const listener of listeners.get(INTERFACE_LAYOUT_CHANGE_EVENT) ?? []) {
      listener(new Event(INTERFACE_LAYOUT_CHANGE_EVENT));
    }
    assert.equal(updateCalls, 1);
  } finally {
    runner.unmount();
    cleanup();
    if (originalWindow === undefined) {
      delete (globalThis as { window?: unknown }).window;
    } else {
      Object.defineProperty(globalThis, "window", {
        configurable: true,
        value: originalWindow,
      });
    }
  }
});

test("ConversationHoverCard updates layout effect on floating.update rather than the unstable floating object", () => {
  const hoverCardSource = readFileSync(
    join(desktopDirectory, "src", "conversations", "ConversationHoverCard.tsx"),
    "utf8",
  );
  assert.match(
    hoverCardSource,
    /floating\.update\(\);\s*\}, \[[^\]]*floating\.update[^\]]*\]\);/,
  );
  assert.doesNotMatch(
    hoverCardSource,
    /floating\.update\(\);\s*\}, \[[^\]]*\bfloating,(?!\s*update)/,
  );
});

test("Popconfirm wires availableSize.height to maxHeight and scrolls popconfirm-body without clipping arrow", () => {
  const popconfirmSource = readFileSync(
    join(desktopDirectory, "src", "shared", "ui", "Popconfirm.tsx"),
    "utf8",
  );
  assert.match(popconfirmSource, /\bsize:\s*true\b/);
  assert.match(
    popconfirmSource,
    /maxHeight:\s*floating\.availableSize\s*\?\s*floating\.availableSize\.height\s*:\s*undefined/,
  );

  const popconfirmCss = readFileSync(
    join(desktopDirectory, "src", "styles", "components", "popconfirm.css"),
    "utf8",
  );
  const surfaceRule = popconfirmCss.match(/\.popconfirm-surface\s*\{([^}]*)\}/);
  assert.ok(surfaceRule, "Expected .popconfirm-surface rule in popconfirm.css");
  assert.match(surfaceRule[1], /grid-template-rows:\s*minmax\(0,\s*1fr\)\s+auto;/);
  assert.match(surfaceRule[1], /box-sizing:\s*border-box;/);
  assert.match(surfaceRule[1], /overflow:\s*visible;/);
  assert.doesNotMatch(surfaceRule[1], /overflow(?:-[xy])?:\s*(?:hidden|auto|scroll|clip)/);

  const bodyRule = popconfirmCss.match(/\.popconfirm-body\s*\{([^}]*)\}/);
  assert.ok(bodyRule, "Expected .popconfirm-body rule in popconfirm.css");
  assert.match(bodyRule[1], /min-height:\s*0;/);
  assert.match(bodyRule[1], /overflow-y:\s*auto;/);
  assert.match(bodyRule[1], /overscroll-behavior:\s*contain;/);
});

test("Floating UI size middleware bounds Popconfirm availableHeight on short viewports with insets", async () => {
  const anchor = createRectVirtualElement({ top: 140, bottom: 172, left: 200, right: 280 });
  const floatingEl = { width: 304, height: 320 } as unknown as HTMLElement;
  const insets = { top: 40, bottom: 64 };
  const margin = 16;
  const padding = buildCollisionPadding(margin, insets);
  let measuredAvailableHeight = 0;

  const result = await computePosition(anchor, floatingEl, {
    platform: createMockPlatform(640, 360) as never,
    placement: "bottom",
    middleware: [
      offset(8),
      flip({ padding, fallbackPlacements: ["top"] }),
      shift({ padding }),
      size({
        padding,
        apply({ availableHeight }) {
          measuredAvailableHeight = Math.max(0, Math.floor(availableHeight));
        },
      }),
    ],
  });

  // Viewport height is 360, top inset + margin = 56, bottom inset + margin = 80.
  // Anchor bottom is 172 + offset 8 = 180; remaining below is 360 - 80 - 180 = 100.
  // Anchor top is 140 - offset 8 = 132; remaining above is 132 - 56 = 76.
  // Available height must be strictly smaller than the 320px popover height and fit within the insets.
  assert.equal(resolveFloatingSide(result.placement), "below");
  assert.equal(measuredAvailableHeight, 100);
  assert.ok(result.y >= insets.top + margin);
  assert.ok(result.y + measuredAvailableHeight <= 360 - insets.bottom - margin);
});
