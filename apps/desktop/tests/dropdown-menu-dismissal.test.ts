import assert from "node:assert/strict";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { build } from "esbuild";

interface MockAnimation {
  keyframes: unknown[];
  options: { duration?: number; easing?: string; fill?: string };
  cancelled: boolean;
  finished: Promise<void>;
  finish: () => void;
  cancel: () => void;
}

function createMockAnimation(
  keyframes: unknown[],
  options: { duration?: number; easing?: string; fill?: string },
): MockAnimation {
  let resolveFinished!: () => void;
  let rejectFinished!: (reason?: unknown) => void;
  const finished = new Promise<void>((resolve, reject) => {
    resolveFinished = resolve;
    rejectFinished = reject;
  });
  // Avoid unhandled rejections when cancelled animations reject.
  void finished.catch(() => {});

  const animation: MockAnimation = {
    keyframes,
    options,
    cancelled: false,
    finished,
    finish() {
      resolveFinished();
    },
    cancel() {
      if (animation.cancelled) return;
      animation.cancelled = true;
      rejectFinished(new Error("Animation cancelled"));
    },
  };
  return animation;
}

function createMockMenuElement(side: "above" | "below" = "below") {
  const animations: MockAnimation[] = [];
  const element = {
    dataset: { side },
    animate(keyframes: unknown[], options: { duration?: number; easing?: string; fill?: string }) {
      const animation = createMockAnimation(keyframes, options);
      animations.push(animation);
      return animation as unknown as Animation;
    },
  };
  return { element: element as unknown as HTMLDivElement, animations };
}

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

  function run<T>(renderFn: () => T, afterRender?: (result: T) => void): T {
    let result!: T;
    for (let pass = 0; pass < 12; pass++) {
      dirty = false;
      index = 0;
      result = renderFn();
      afterRender?.(result);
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

async function flushMicrotasks() {
  await Promise.resolve();
  await Promise.resolve();
}

async function loadDropdownMenuHook(options: {
  hooks: ReturnType<typeof createHookRunner>["hooks"];
  getLayerState: (open: boolean) => {
    isPositioned: boolean;
    x: number;
    y: number;
    side: "above" | "below";
    availableSize: { width: number; height: number } | null;
  };
  getReducedMotion: () => boolean;
}) {
  const key = `dropdownMenuDismissalTest_${Math.random().toString(36).slice(2)}`;
  const setFloatingCalls: Array<HTMLElement | null> = [];
  const floatingRefs = {
    setFloating(el: HTMLElement | null) {
      setFloatingCalls.push(el);
    },
  };

  Object.assign(globalThis, {
    [key]: {
      hooks: options.hooks,
      prefersReducedMotion: () => options.getReducedMotion(),
      useFloatingLayer(params: { open: boolean }) {
        const state = options.getLayerState(params.open);
        return {
          ...state,
          refs: floatingRefs,
        };
      },
    },
  });

  const bundle = await build({
    entryPoints: [fileURLToPath(new URL("../src/shared/hooks/use-dropdown-menu.ts", import.meta.url))],
    bundle: true,
    write: false,
    format: "esm",
    platform: "node",
    plugins: [{
      name: "dropdown-menu-test-stubs",
      setup(builder) {
        builder.onResolve({
          filter: /^react$|\/use-floating-layer$|\/app-motion$/,
        }, (args) => ({ path: args.path, namespace: "test" }));
        builder.onLoad({ filter: /.*/, namespace: "test" }, (args) => {
          if (args.path === "react") {
            return {
              contents: `export const { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } = globalThis.${key}.hooks;`,
            };
          }
          if (args.path.endsWith("use-floating-layer")) {
            return {
              contents: `export const useFloatingLayer = (params) => globalThis.${key}.useFloatingLayer(params);`,
            };
          }
          return {
            contents: `export const prefersReducedMotion = () => globalThis.${key}.prefersReducedMotion();`,
          };
        });
      },
    }],
  });

  const mod = await import(
    `data:text/javascript;base64,${Buffer.from(bundle.outputFiles[0].text).toString("base64")}`
  ) as typeof import("../src/shared/hooks/use-dropdown-menu.ts");

  return {
    useDropdownMenu: mod.useDropdownMenu,
    setFloatingCalls,
    cleanup() {
      Reflect.deleteProperty(globalThis, key);
    },
  };
}

async function loadDropdownMenuMotionHook(options: {
  hooks: ReturnType<typeof createHookRunner>["hooks"];
  getReducedMotion: () => boolean;
}) {
  const key = `dropdownMenuMotionTest_${Math.random().toString(36).slice(2)}`;
  Object.assign(globalThis, {
    [key]: {
      hooks: options.hooks,
      prefersReducedMotion: () => options.getReducedMotion(),
    },
  });

  const bundle = await build({
    entryPoints: [fileURLToPath(new URL("../src/shared/hooks/use-dropdown-menu-motion.ts", import.meta.url))],
    bundle: true,
    write: false,
    format: "esm",
    platform: "node",
    plugins: [{
      name: "dropdown-menu-motion-test-stubs",
      setup(builder) {
        builder.onResolve({
          filter: /^react$|\/app-motion$/,
        }, (args) => ({ path: args.path, namespace: "test" }));
        builder.onLoad({ filter: /.*/, namespace: "test" }, (args) => {
          if (args.path === "react") {
            return {
              contents: `export const { useEffect, useLayoutEffect, useRef, useState } = globalThis.${key}.hooks;`,
            };
          }
          return {
            contents: `export const prefersReducedMotion = () => globalThis.${key}.prefersReducedMotion();`,
          };
        });
      },
    }],
  });

  const mod = await import(
    `data:text/javascript;base64,${Buffer.from(bundle.outputFiles[0].text).toString("base64")}`
  ) as typeof import("../src/shared/hooks/use-dropdown-menu-motion.ts");

  return {
    useDropdownMenuMotion: mod.useDropdownMenuMotion,
    cleanup() {
      Reflect.deleteProperty(globalThis, key);
    },
  };
}

test("floating dropdown dismisses cleanly when layer.isPositioned resets to false on close", async () => {
  const runner = createHookRunner();
  let positionedWhileOpen = false;
  const layerSide: "above" | "below" = "below";
  const stableAvailableSize = { width: 320, height: 260 };

  const originalGetComputedStyle = globalThis.getComputedStyle;
  Object.assign(globalThis, {
    getComputedStyle: () => ({ opacity: "0.65", transform: "translateY(-2px) scale(0.99, 0.98)" }),
  });

  const loaded = await loadDropdownMenuHook({
    hooks: runner.hooks,
    getLayerState: (layerOpen) => ({
      // Mirrors @floating-ui/react's useFloating: isPositioned resets to false immediately when open becomes false.
      isPositioned: layerOpen && positionedWhileOpen,
      x: 120,
      y: 240,
      side: layerSide,
      availableSize: stableAvailableSize,
    }),
    getReducedMotion: () => false,
  });

  const anchorRef = {
    current: {
      getBoundingClientRect: () => ({ width: 200, top: 200, bottom: 234, left: 120, right: 320 }),
    } as unknown as HTMLElement,
  };
  const { element: menuEl, animations } = createMockMenuElement("below");

  const renderMenu = (open: boolean) =>
    runner.run(
      () => loaded.useDropdownMenu(open, {
        floating: true,
        anchorRef,
        onClose: () => {},
      }),
      (result) => {
        const shouldRender = result.menuMounted && result.floatingPosition !== null;
        result.menuRef.current = shouldRender ? menuEl : null;
      },
    );

  try {
    // 1. Initial closed state.
    let state = renderMenu(false);
    assert.equal(state.menuMounted, false);
    assert.equal(state.floatingPosition, null);

    // 2. Open before positioning completes: mounted with visibility hidden, no animation yet.
    state = renderMenu(true);
    assert.equal(state.menuMounted, true);
    assert.equal(state.floatingPosition?.visibility, "hidden");
    assert.equal(animations.length, 0);

    // 3. Positioning completes: entry animation runs and real coordinates are applied.
    positionedWhileOpen = true;
    state = renderMenu(true);
    assert.equal(state.menuMounted, true);
    assert.equal(state.floatingPosition?.visibility, undefined);
    assert.equal(state.floatingPosition?.left, 120);
    assert.equal(state.floatingPosition?.top, 240);
    assert.equal(animations.length, 1);
    assert.equal(animations[0].options.duration, 180);

    // Finish entry animation.
    animations[0].finish();
    await flushMicrotasks();

    // 4. Dismiss menu (open: true -> false): layer.isPositioned resets to false,
    //    but exit animation must still run while keeping the last position.
    state = renderMenu(false);
    assert.equal(state.menuMounted, true);
    assert.equal(state.floatingPosition?.left, 120);
    assert.equal(state.floatingPosition?.top, 240);
    assert.equal(animations.length, 2);
    assert.equal(animations[1].options.duration, 120);

    // 5. Exit animation finishes -> menu unmounts and lastPosition clears.
    animations[1].finish();
    await flushMicrotasks();
    state = renderMenu(false);
    assert.equal(state.menuMounted, false);
    assert.equal(state.floatingPosition, null);
  } finally {
    runner.unmount();
    loaded.cleanup();
    if (originalGetComputedStyle === undefined) {
      Reflect.deleteProperty(globalThis, "getComputedStyle");
    } else {
      Object.assign(globalThis, { getComputedStyle: originalGetComputedStyle });
    }
  }
});

test("floating dropdown closes cleanly when dismissed before positioning completes", async () => {
  const runner = createHookRunner();
  const loaded = await loadDropdownMenuHook({
    hooks: runner.hooks,
    getLayerState: () => ({
      isPositioned: false,
      x: 0,
      y: 0,
      side: "below",
      availableSize: null,
    }),
    getReducedMotion: () => false,
  });

  const anchorRef = {
    current: {
      getBoundingClientRect: () => ({ width: 180, top: 100, bottom: 132, left: 40, right: 220 }),
    } as unknown as HTMLElement,
  };
  const { element: menuEl, animations } = createMockMenuElement("below");

  const renderMenu = (open: boolean) =>
    runner.run(
      () => loaded.useDropdownMenu(open, {
        floating: true,
        anchorRef,
        onClose: () => {},
      }),
      (result) => {
        const shouldRender = result.menuMounted && result.floatingPosition !== null;
        result.menuRef.current = shouldRender ? menuEl : null;
      },
    );

  try {
    let state = renderMenu(true);
    assert.equal(state.menuMounted, true);
    assert.equal(state.floatingPosition?.visibility, "hidden");
    assert.equal(animations.length, 0);

    // Close before positioning ever completes.
    state = renderMenu(false);
    assert.equal(state.menuMounted, false);
    assert.equal(state.floatingPosition, null);
    assert.equal(animations.length, 0);
  } finally {
    runner.unmount();
    loaded.cleanup();
  }
});

test("floating dropdown dismisses immediately under reduced motion", async () => {
  const runner = createHookRunner();
  let positionedWhileOpen = false;
  const stableAvailableSize = { width: 240, height: 200 };

  const loaded = await loadDropdownMenuHook({
    hooks: runner.hooks,
    getLayerState: (layerOpen) => ({
      isPositioned: layerOpen && positionedWhileOpen,
      x: 60,
      y: 120,
      side: "below",
      availableSize: stableAvailableSize,
    }),
    getReducedMotion: () => true,
  });

  const anchorRef = {
    current: {
      getBoundingClientRect: () => ({ width: 180, top: 80, bottom: 112, left: 60, right: 240 }),
    } as unknown as HTMLElement,
  };
  const { element: menuEl, animations } = createMockMenuElement("below");

  const renderMenu = (open: boolean) =>
    runner.run(
      () => loaded.useDropdownMenu(open, {
        floating: true,
        anchorRef,
        onClose: () => {},
      }),
      (result) => {
        const shouldRender = result.menuMounted && result.floatingPosition !== null;
        result.menuRef.current = shouldRender ? menuEl : null;
      },
    );

  try {
    positionedWhileOpen = true;
    let state = renderMenu(true);
    assert.equal(state.menuMounted, true);
    assert.equal(state.floatingPosition?.left, 60);
    assert.equal(animations.length, 0);

    state = renderMenu(false);
    assert.equal(state.menuMounted, false);
    assert.equal(state.floatingPosition, null);
    assert.equal(animations.length, 0);
  } finally {
    runner.unmount();
    loaded.cleanup();
  }
});

test("floating dropdown preserves position and animates smoothly on interrupted exit reopen", async () => {
  const runner = createHookRunner();
  let positionedWhileOpen = false;
  const layerSide: "above" | "below" = "above";
  const stableAvailableSize = { width: 260, height: 220 };

  const originalGetComputedStyle = globalThis.getComputedStyle;
  Object.assign(globalThis, {
    getComputedStyle: () => ({ opacity: "0.7", transform: "translateY(2px) scale(0.99, 0.98)" }),
  });

  const loaded = await loadDropdownMenuHook({
    hooks: runner.hooks,
    getLayerState: (layerOpen) => ({
      isPositioned: layerOpen && positionedWhileOpen,
      x: 80,
      y: 140,
      side: layerOpen && positionedWhileOpen ? layerSide : "below",
      availableSize: stableAvailableSize,
    }),
    getReducedMotion: () => false,
  });

  const anchorRef = {
    current: {
      getBoundingClientRect: () => ({ width: 200, top: 400, bottom: 432, left: 80, right: 280 }),
    } as unknown as HTMLElement,
  };
  const { element: menuEl, animations } = createMockMenuElement("above");

  const renderMenu = (open: boolean) =>
    runner.run(
      () => loaded.useDropdownMenu(open, {
        floating: true,
        anchorRef,
        onClose: () => {},
      }),
      (result) => {
        const shouldRender = result.menuMounted && result.floatingPosition !== null;
        result.menuRef.current = shouldRender ? menuEl : null;
      },
    );

  try {
    positionedWhileOpen = true;
    let state = renderMenu(true);
    assert.equal(state.floatingSide, "above");
    assert.equal(state.floatingPosition?.left, 80);
    assert.equal(state.floatingPosition?.top, 140);
    animations[0].finish();
    await flushMicrotasks();

    // Start exit (layer.isPositioned resets to false).
    state = renderMenu(false);
    assert.equal(state.menuMounted, true);
    assert.equal(state.floatingSide, "above");
    assert.equal(animations.length, 2);

    // Reopen mid-exit while @floating-ui/react has not repositioned yet.
    positionedWhileOpen = false;
    state = renderMenu(true);
    assert.equal(state.menuMounted, true);
    assert.equal(state.floatingSide, "above");
    assert.equal(state.floatingPosition?.visibility, undefined);
    assert.equal(state.floatingPosition?.left, 80);
    assert.equal(state.floatingPosition?.top, 140);
    assert.equal(animations.length, 3);
    assert.equal(animations[1].cancelled, true);
    assert.equal(animations[2].options.duration, 180);
  } finally {
    runner.unmount();
    loaded.cleanup();
    if (originalGetComputedStyle === undefined) {
      Reflect.deleteProperty(globalThis, "getComputedStyle");
    } else {
      Object.assign(globalThis, { getComputedStyle: originalGetComputedStyle });
    }
  }
});

test("useDropdownMenuMotion clears retained when closing while menu is missing or not ready", async () => {
  const runner = createHookRunner();
  const originalGetComputedStyle = globalThis.getComputedStyle;
  Object.assign(globalThis, {
    getComputedStyle: () => ({ opacity: "1", transform: "none" }),
  });

  const loaded = await loadDropdownMenuMotionHook({
    hooks: runner.hooks,
    getReducedMotion: () => false,
  });

  const { element: menuEl, animations } = createMockMenuElement("below");

  try {
    // Open and arm retention.
    let state = runner.run(
      () => loaded.useDropdownMenuMotion(true, true),
      (result) => {
        result.menuRef.current = menuEl;
      },
    );
    assert.equal(state.mounted, true);
    assert.equal(animations.length, 1);

    // Close when ready drops to false: must clear retained instead of staying mounted.
    state = runner.run(
      () => loaded.useDropdownMenuMotion(false, false),
      (result) => {
        result.menuRef.current = result.mounted ? menuEl : null;
      },
    );
    assert.equal(state.mounted, false);

    // Open again and arm retention.
    state = runner.run(
      () => loaded.useDropdownMenuMotion(true, true),
      (result) => {
        result.menuRef.current = menuEl;
      },
    );
    assert.equal(state.mounted, true);

    // Close when menuRef.current is null: must also clear retained.
    state = runner.run(
      () => loaded.useDropdownMenuMotion(false, true),
      (result) => {
        result.menuRef.current = null;
      },
    );
    assert.equal(state.mounted, false);
  } finally {
    runner.unmount();
    loaded.cleanup();
    if (originalGetComputedStyle === undefined) {
      Reflect.deleteProperty(globalThis, "getComputedStyle");
    } else {
      Object.assign(globalThis, { getComputedStyle: originalGetComputedStyle });
    }
  }
});
