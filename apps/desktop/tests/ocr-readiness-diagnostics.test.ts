import assert from "node:assert/strict";
import { fileURLToPath } from "node:url";
import test from "node:test";
import { build } from "esbuild";

import type { VrOcrModelStatus } from "../src/integrations/types.ts";
import type { ApiProfileView } from "../src/providers/types.ts";
import type { Settings } from "../src/settings/types.ts";
import { DEFAULT_OCR_SETTINGS, DEFAULT_VR_OVERLAY_SETTINGS } from "../src/settings/vr-overlay-settings.ts";
import { DEFAULT_VISION_SETTINGS } from "../src/settings/vision-settings.ts";

interface VNode {
  type: unknown;
  props: Record<string, unknown>;
}

function flushMicrotasks(turns = 8): Promise<void> {
  let chain = Promise.resolve();
  for (let i = 0; i < turns; i++) {
    chain = chain.then(() => undefined);
  }
  return chain;
}

function createHookRunner() {
  const slots: unknown[] = [];
  const cleanups = new Map<number, (() => void) | void>();
  let index = 0;
  let pendingEffects: Array<{ slot: number; callback: () => (() => void) | void }> = [];

  const hooks = {
    useState(initial: unknown) {
      const slot = index++;
      if (!(slot in slots)) slots[slot] = typeof initial === "function" ? initial() : initial;
      return [
        slots[slot],
        (value: unknown) => {
          slots[slot] = typeof value === "function" ? value(slots[slot]) : value;
        },
      ];
    },
    useRef(initial: unknown) {
      const slot = index++;
      if (!(slot in slots)) slots[slot] = { current: initial };
      return slots[slot];
    },
    useMemo<T>(callback: () => T, deps?: unknown[]) {
      const slot = index++;
      const previous = slots[slot] as { deps?: unknown[]; value: T } | undefined;
      if (!previous || !deps || !previous.deps || deps.some((dep, i) => !Object.is(dep, previous.deps![i]))) {
        slots[slot] = { deps, value: callback() };
      }
      return (slots[slot] as { value: T }).value;
    },
    useCallback<T>(callback: T, deps: unknown[]) {
      return hooks.useMemo(() => callback, deps);
    },
    useEffect(callback: () => (() => void) | void, deps?: unknown[]) {
      const slot = index++;
      const previous = slots[slot] as { deps?: unknown[] } | undefined;
      const shouldRun =
        !previous || !deps || !previous.deps || deps.some((dep, i) => !Object.is(dep, previous.deps![i]));
      slots[slot] = { deps };
      if (shouldRun) {
        pendingEffects.push({ slot, callback });
      }
    },
    useEffectEvent<T extends (...args: unknown[]) => unknown>(callback: T): T {
      return callback;
    },
    useLayoutEffect(callback: () => (() => void) | void, deps?: unknown[]) {
      return hooks.useEffect(callback, deps);
    },
    useReducer<S, A>(reducer: (state: S, action: A) => S, initialArg: S, init?: (arg: S) => S) {
      const slot = index++;
      if (!(slot in slots)) {
        slots[slot] = init ? init(initialArg) : initialArg;
      }
      const dispatch = (action: A) => {
        slots[slot] = reducer(slots[slot] as S, action);
      };
      return [slots[slot] as S, dispatch] as const;
    },
    useId() {
      return "test-id";
    },
  };

  return {
    hooks,
    render<T>(fn: () => T): T {
      index = 0;
      const output = fn();
      const effects = pendingEffects;
      pendingEffects = [];
      for (const { slot, callback } of effects) {
        cleanups.get(slot)?.();
        cleanups.set(slot, callback());
      }
      return output;
    },
    unmount() {
      for (const cleanup of cleanups.values()) {
        cleanup?.();
      }
      cleanups.clear();
      pendingEffects = [];
      slots.length = 0;
    },
  };
}

function expandTree(node: unknown): unknown {
  if (node == null || typeof node !== "object") return node;
  if (Array.isArray(node)) return node.map(expandTree);
  const vnode = node as VNode;
  if (typeof vnode.type === "function") {
    return expandTree((vnode.type as (props: Record<string, unknown>) => unknown)(vnode.props ?? {}));
  }
  const props = { ...(vnode.props ?? {}) };
  if ("children" in props) {
    props.children = expandTree(props.children);
  }
  return { type: vnode.type, props };
}

function findNodes(node: unknown, predicate: (vnode: VNode) => boolean, out: VNode[] = []): VNode[] {
  if (node == null || typeof node !== "object") return out;
  if (Array.isArray(node)) {
    for (const child of node) findNodes(child, predicate, out);
    return out;
  }
  const vnode = node as VNode;
  if (predicate(vnode)) out.push(vnode);
  if (vnode.props && "children" in vnode.props) {
    findNodes(vnode.props.children, predicate, out);
  }
  return out;
}

function textContent(node: unknown): string {
  if (node == null || typeof node === "boolean") return "";
  if (typeof node === "string" || typeof node === "number") return String(node);
  if (Array.isArray(node)) return node.map(textContent).join("");
  if (typeof node === "object" && "props" in node) {
    return textContent((node as VNode).props?.children);
  }
  return "";
}

function hasClass(vnode: VNode, className: string): boolean {
  const value = typeof vnode.props?.className === "string" ? vnode.props.className : "";
  return value.split(/\s+/).includes(className);
}

async function bundleOcrCard(
  t: test.TestContext,
  globals: {
    hooks: ReturnType<typeof createHookRunner>["hooks"];
    useOcrModels: () => {
      models: VrOcrModelStatus | null;
      loading: boolean;
      busy: boolean;
      removing: boolean;
      error: string;
      retry: () => Promise<VrOcrModelStatus | null>;
      download: () => Promise<boolean>;
      remove: () => Promise<boolean>;
    };
  },
) {
  const key = `ocrCardTest${Math.random().toString(36).slice(2)}`;
  Object.assign(globalThis, { [key]: globals });
  t.after(() => {
    Reflect.deleteProperty(globalThis, key);
  });

  const bundle = await build({
    entryPoints: [fileURLToPath(new URL("../src/settings/sections/OcrSettingsCard.tsx", import.meta.url))],
    bundle: true,
    write: false,
    format: "esm",
    platform: "node",
    jsx: "automatic",
    plugins: [{
      name: "ocr-card-test-mocks",
      setup(builder) {
        builder.onResolve(
          {
            filter: /^(react|react\/jsx-runtime|react-i18next|lucide-react|@floating-ui\/react)$|\/useOcrModels$|\/core-client\/transport$|\/core-client\/capabilities$|\/ocr\/api$|\/local-gpu$|\/UndoToast$|\/TranslationRouteList$|\/ShortcutField$|\/SettingsDisclosure$|\/ModelSelectionField$|\/LanguagePicker$/,
          },
          (args) => ({ path: args.path, namespace: "mock" }),
        );
        builder.onLoad({ filter: /.*/, namespace: "mock" }, (args) => {
          if (args.path === "@floating-ui/react") {
            return {
              contents: `
                const noop = () => ({});
                export const arrow = noop;
                export const autoUpdate = () => () => {};
                export const flip = noop;
                export const hide = noop;
                export const offset = noop;
                export const shift = noop;
                export const size = noop;
                export const safePolygon = noop;
                export const FloatingFocusManager = ({ children }) => children;
                export const useDismiss = noop;
                export const useHover = noop;
                export const useInteractions = () => ({ getReferenceProps: (p = {}) => p, getFloatingProps: (p = {}) => p });
                export const useFloating = () => ({ refs: { setReference: () => {}, setFloating: () => {} }, context: {}, x: 0, y: 0, strategy: "fixed", placement: "bottom", isPositioned: false, middlewareData: {}, update: () => {} });
              `,
            };
          }
          if (args.path === "react") {
            return { contents: `export const { useState, useReducer, useRef, useMemo, useCallback, useEffect, useEffectEvent, useLayoutEffect, useId } = globalThis.${key}.hooks;` };
          }
          if (args.path === "react/jsx-runtime") {
            return { contents: "export const Fragment = ({ children }) => children; export const jsx = (type, props) => ({ type, props }); export const jsxs = jsx;" };
          }
          if (args.path === "react-i18next") {
            return {
              contents: `
                const t = (k, opts) => opts && "progress" in opts ? k + ":" + opts.progress : k;
                export const useTranslation = () => ({ t, i18n: { resolvedLanguage: "en-US", language: "en-US" } });
              `,
            };
          }
          if (args.path === "lucide-react") {
            return {
              contents: `
                const icon = (name) => (props) => ({ type: "svg", props: { ...props, "data-icon": name } });
                export const ArrowRight = icon("ArrowRight");
                export const Check = icon("Check");
                export const ChevronDown = icon("ChevronDown");
                export const ChevronRight = icon("ChevronRight");
                export const ChevronUp = icon("ChevronUp");
                export const Eye = icon("Eye");
                export const Info = icon("Info");
                export const LoaderCircle = icon("LoaderCircle");
                export const Monitor = icon("Monitor");
                export const Plus = icon("Plus");
                export const RectangleGoggles = icon("RectangleGoggles");
                export const ScanEye = icon("ScanEye");
                export const ScanText = icon("ScanText");
                export const Search = icon("Search");
                export const Trash2 = icon("Trash2");
                export const TriangleAlert = icon("TriangleAlert");
                export const X = icon("X");
              `,
            };
          }
          if (args.path.endsWith("/useOcrModels")) {
            return { contents: `export const useOcrModels = () => globalThis.${key}.useOcrModels();` };
          }
          if (args.path.endsWith("/core-client/transport")) {
            return { contents: "export const request = async () => ({ requested_device: 'cpu', active_device: null, fallback_reason: null });" };
          }
          if (args.path.endsWith("/core-client/capabilities")) {
            return {
              contents: `
                export const usePlatformCapabilities = () => ({
                  core: { inference: { ocr_directml: { supported: false } } },
                  desktop: { screenshot: { available: true } },
                });
              `,
            };
          }
          if (args.path.endsWith("/ocr/api")) {
            return { contents: "export const scanDesktopOcr = async () => undefined;" };
          }
          if (args.path.endsWith("/local-gpu")) {
            return {
              contents: `
                export const FOLLOW_GLOBAL_GPU_VALUE = "__follow_global__";
                export const useLocalGpuInventory = () => ({ inventory: { directml: [] } });
                export const buildGpuSelectOptions = () => [];
              `,
            };
          }
          if (args.path.endsWith("/UndoToast")) {
            return { contents: "export const useUndoToast = () => ({ showUndoToast: () => undefined });" };
          }
          if (args.path.endsWith("/SettingsDisclosure")) {
            return { contents: "export const SettingsDisclosure = ({ open, children }) => open ? children : null;" };
          }
          return {
            contents: `
              export const TranslationRouteList = () => null;
              export const ShortcutField = () => null;
              export const ModelSelectionField = () => null;
              export const LanguagePicker = () => null;
            `,
          };
        });
      },
    }],
  });

  return import(
    `data:text/javascript;base64,${Buffer.from(bundle.outputFiles[0].text).toString("base64")}`
  ) as Promise<typeof import("../src/settings/sections/OcrSettingsCard.tsx")>;
}

async function bundleOcrSection(
  t: test.TestContext,
  globals: {
    hooks: ReturnType<typeof createHookRunner>["hooks"];
    vrNative: {
      getVrOverlayStatus: () => Promise<unknown>;
      listenVrOverlayStatus: (cb: (next: unknown) => void) => Promise<() => void>;
      openVrOcrBindings: () => Promise<void>;
    };
    ocrApi: {
      getDesktopOcrStatus: () => Promise<unknown>;
      listenDesktopOcrStatus: (cb: (next: unknown) => void) => Promise<() => void>;
    };
    capturedCardProps: Array<Record<string, unknown>>;
  },
) {
  const key = `ocrSectionTest${Math.random().toString(36).slice(2)}`;
  Object.assign(globalThis, { [key]: globals });
  t.after(() => {
    Reflect.deleteProperty(globalThis, key);
  });

  const bundle = await build({
    entryPoints: [fileURLToPath(new URL("../src/settings/sections/OcrSettingsSection.tsx", import.meta.url))],
    bundle: true,
    write: false,
    format: "esm",
    platform: "node",
    jsx: "automatic",
    plugins: [{
      name: "ocr-section-test-mocks",
      setup(builder) {
        builder.onResolve(
          {
            filter: /^(react|react\/jsx-runtime|react-i18next|lucide-react)$|\/vr-overlay-native$|\/ocr\/api$|\/core-client\/capabilities$|\.\/OcrSettingsCard$|\.\/VisionSettingsCard$|\.\.\/SettingsControls$/,
          },
          (args) => ({ path: args.path, namespace: "mock" }),
        );
        builder.onLoad({ filter: /.*/, namespace: "mock" }, (args) => {
          if (args.path === "react") {
            return { contents: `export const { useState, useRef, useMemo, useCallback, useEffect, useEffectEvent } = globalThis.${key}.hooks;` };
          }
          if (args.path === "react/jsx-runtime") {
            return { contents: "export const Fragment = ({ children }) => children; export const jsx = (type, props) => ({ type, props }); export const jsxs = jsx;" };
          }
          if (args.path === "react-i18next") {
            return { contents: "const t = (k, opts) => (opts && 'defaultValue' in opts ? opts.defaultValue : k); export const useTranslation = () => ({ t });" };
          }
          if (args.path === "lucide-react") {
            return {
              contents: `
                const icon = (name) => (props) => ({ type: "svg", props: { ...props, "data-icon": name } });
                export const ArrowRight = icon("ArrowRight");
                export const Gamepad2 = icon("Gamepad2");
                export const HardDrive = icon("HardDrive");
                export const Info = icon("Info");
                export const ScanEye = icon("ScanEye");
                export const TriangleAlert = icon("TriangleAlert");
                export const X = icon("X");
              `,
            };
          }
          if (args.path.endsWith("/vr-overlay-native")) {
            return { contents: `export const { getVrOverlayStatus, listenVrOverlayStatus, openVrOcrBindings } = globalThis.${key}.vrNative;` };
          }
          if (args.path.endsWith("/ocr/api")) {
            return { contents: `export const { getDesktopOcrStatus, listenDesktopOcrStatus } = globalThis.${key}.ocrApi;` };
          }
          if (args.path.endsWith("/core-client/capabilities")) {
            return {
              contents: `
                export const usePlatformCapabilities = () => ({
                  desktop: { screenshot: { available: true }, vr: { scene_capture: { supported: true } } },
                });
                export const CapabilityNotice = () => null;
                export const CapabilitySection = ({ children }) => children;
              `,
            };
          }
          if (args.path === "./OcrSettingsCard") {
            return {
              contents: `
                export const OcrSettingsCard = (props) => {
                  globalThis.${key}.capturedCardProps.push(props);
                  return { type: "div", props: { "data-testid": "ocr-card" } };
                };
              `,
            };
          }
          if (args.path === "./VisionSettingsCard") {
            return { contents: "export const VisionSettingsCard = () => null;" };
          }
          return { contents: "export const PreferenceToggle = () => null;" };
        });
      },
    }],
  });

  return import(
    `data:text/javascript;base64,${Buffer.from(bundle.outputFiles[0].text).toString("base64")}`
  ) as Promise<typeof import("../src/settings/sections/OcrSettingsSection.tsx")>;
}

test("OcrSettingsCard renders loading, error+retry, missing/downloading/error local model hints, vision hint, tooltips, and interactive enabled toggles", async (t) => {
  const originalDocument = (globalThis as Record<string, unknown>).document;
  Object.assign(globalThis, {
    document: {
      hidden: false,
      addEventListener: () => undefined,
      removeEventListener: () => undefined,
    },
  });
  t.after(() => {
    if (originalDocument === undefined) {
      Reflect.deleteProperty(globalThis, "document");
    } else {
      Object.assign(globalThis, { document: originalDocument });
    }
  });
  const runner = createHookRunner();
  t.after(() => runner.unmount());

  let retries = 0;
  let hookState: {
    models: VrOcrModelStatus | null;
    loading: boolean;
    error: string;
  } = {
    models: null,
    loading: true,
    error: "",
  };

  const { OcrSettingsCard } = await bundleOcrCard(t, {
    hooks: runner.hooks,
    useOcrModels: () => ({
      ...hookState,
      busy: false,
      removing: false,
      retry: async () => {
        retries += 1;
        return null;
      },
      download: async () => false,
      remove: async () => false,
    }),
  });

  let localModelsOpened = 0;
  let modelAssignmentsOpened = 0;

  const renderCard = (overrides: {
    config?: Partial<typeof DEFAULT_OCR_SETTINGS>;
    profiles?: ApiProfileView[];
  } = {}) => {
    runner.unmount();
    return expandTree(
      runner.render(() =>
        OcrSettingsCard({
          vrAvailable: true,
          config: { ...DEFAULT_OCR_SETTINGS, master_enabled: true, ...overrides.config },
          profiles: overrides.profiles ?? [],
          disabled: false,
          desktopStatus: null,
          onManageLocalModels: () => { localModelsOpened += 1; },
          onOpenModelAssignments: () => { modelAssignmentsOpened += 1; },
          onChange: () => undefined,
        }),
      ),
    );
  };

  // 1. Loading state on first mount
  let tree = renderCard();
  let hints = findNodes(tree, (n) => hasClass(n, "ocr-readiness-hint"));
  assert.equal(hints.length, 2, "both Desktop and VR sections should show loading hint");
  assert.equal(hints[0].props.role, "status");
  assert.ok(textContent(hints[0]).includes("settings.vrOcr.readiness.loading"));
  assert.equal(findNodes(tree, (n) => hasClass(n, "inline-alert")).length, 0);

  let desktopSwitch = findNodes(tree, (n) => n.type === "button" && n.props.role === "switch" && n.props["aria-label"] === "settings.ocr.desktopEnabled")[0];
  let vrSwitch = findNodes(tree, (n) => n.type === "button" && n.props.role === "switch" && n.props["aria-label"] === "settings.vrOcr.enable")[0];
  assert.equal(desktopSwitch.props.disabled, true);
  assert.equal(vrSwitch.props.disabled, true);
  assert.equal(desktopSwitch.props["aria-description"], "settings.vrOcr.readiness.loading");
  assert.equal(vrSwitch.props["aria-description"], "settings.vrOcr.readiness.loading");

  // 2. Request failure -> InlineAlert with Retry button
  hookState = { models: null, loading: false, error: "Core unreachable" };
  tree = renderCard();
  const alerts = findNodes(tree, (n) => hasClass(n, "inline-alert"));
  assert.equal(alerts.length, 1);
  assert.equal(alerts[0].props.role, "alert");
  assert.ok(textContent(alerts[0]).includes("Core unreachable"));
  const retryButton = findNodes(alerts[0], (n) => n.type === "button" && hasClass(n, "inline-alert-action"))[0];
  assert.ok(retryButton, "error alert should include a Retry button");
  assert.ok(textContent(retryButton).includes("common.retry"));
  (retryButton.props.onClick as () => void)();
  assert.equal(retries, 1);

  // 3. Local model missing -> inline hint + Manage local models button
  hookState = {
    models: { state: "missing", downloaded_bytes: 0, total_bytes: 100, error: null },
    loading: false,
    error: "",
  };
  tree = renderCard();
  hints = findNodes(tree, (n) => hasClass(n, "ocr-readiness-hint"));
  assert.equal(hints.length, 2);
  assert.ok(textContent(hints[0]).includes("settings.vrOcr.readiness.localModelMissing"));
  const manageButton = findNodes(hints[0], (n) => n.type === "button" && hasClass(n, "ocr-readiness-hint-action"))[0];
  assert.ok(manageButton);
  assert.ok(textContent(manageButton).includes("settings.modelAssignments.manageLocalModels"));
  (manageButton.props.onClick as () => void)();
  assert.equal(localModelsOpened, 1);

  // 4. Local model downloading -> progress percentage notice
  hookState = {
    models: { state: "downloading", downloaded_bytes: 42, total_bytes: 100, error: null },
    loading: false,
    error: "",
  };
  tree = renderCard();
  hints = findNodes(tree, (n) => hasClass(n, "ocr-readiness-hint"));
  assert.equal(hints.length, 2);
  assert.ok(textContent(hints[0]).includes("settings.vrOcr.readiness.localModelDownloading:42"));

  // 5. Local model error -> InlineAlert with Retry + Manage local models button
  hookState = {
    models: { state: "error", downloaded_bytes: 10, total_bytes: 100, error: "Checksum mismatch" },
    loading: false,
    error: "",
  };
  tree = renderCard();
  const modelErrorAlerts = findNodes(tree, (n) => hasClass(n, "inline-alert"));
  assert.equal(modelErrorAlerts.length, 1);
  assert.ok(textContent(modelErrorAlerts[0]).includes("Checksum mismatch"));
  const modelRetryBtn = findNodes(modelErrorAlerts[0], (n) => n.type === "button" && hasClass(n, "inline-alert-action"))[0];
  (modelRetryBtn.props.onClick as () => void)();
  assert.equal(retries, 2);
  hints = findNodes(tree, (n) => hasClass(n, "ocr-readiness-hint"));
  const errorManageBtn = findNodes(hints[0], (n) => n.type === "button" && hasClass(n, "ocr-readiness-hint-action"))[0];
  assert.ok(errorManageBtn);
  (errorManageBtn.props.onClick as () => void)();
  assert.equal(localModelsOpened, 2);

  // 6. Vision model mode without valid profile/model -> Open model assignments button
  tree = renderCard({ config: { use_vision_model: true } });
  hints = findNodes(tree, (n) => hasClass(n, "ocr-readiness-hint"));
  assert.equal(hints.length, 2);
  assert.ok(textContent(hints[0]).includes("settings.vrOcr.readiness.visionModelMissing"));
  const assignBtn = findNodes(hints[0], (n) => n.type === "button" && hasClass(n, "ocr-readiness-hint-action"))[0];
  assert.ok(assignBtn);
  assert.ok(textContent(assignBtn).includes("settings.translation.goToModelAssignments"));
  (assignBtn.props.onClick as () => void)();
  assert.equal(modelAssignmentsOpened, 1);

  // 7. Already-enabled toggles stay interactive even when !ocrReady
  tree = renderCard({ config: { use_vision_model: true, desktop_enabled: true, enabled: true } });
  desktopSwitch = findNodes(tree, (n) => n.type === "button" && n.props.role === "switch" && n.props["aria-label"] === "settings.ocr.desktopEnabled")[0];
  vrSwitch = findNodes(tree, (n) => n.type === "button" && n.props.role === "switch" && n.props["aria-label"] === "settings.vrOcr.enable")[0];
  assert.equal(desktopSwitch.props.disabled, false);
  assert.equal(vrSwitch.props.disabled, false);
  assert.equal(desktopSwitch.props["aria-description"], undefined);
  assert.equal(vrSwitch.props["aria-description"], undefined);
});

test("OcrSettingsSection shows retryable InlineAlert on status failure, recovers on retry, and forwards setup callbacks", async (t) => {
  const runner = createHookRunner();
  t.after(() => runner.unmount());

  let desktopStatusCalls = 0;
  let shouldFail = true;
  const capturedCardProps: Array<Record<string, unknown>> = [];

  const { OcrSettingsSection } = await bundleOcrSection(t, {
    hooks: runner.hooks,
    vrNative: {
      getVrOverlayStatus: async () => ({ ocr: { state: "ready" } }),
      listenVrOverlayStatus: async () => () => undefined,
      openVrOcrBindings: async () => undefined,
    },
    ocrApi: {
      getDesktopOcrStatus: async () => {
        desktopStatusCalls += 1;
        if (shouldFail) throw new Error("");
        return { state: "idle", shortcut_error: null };
      },
      listenDesktopOcrStatus: async () => () => undefined,
    },
    capturedCardProps,
  });

  const onManageLocalModels = () => undefined;
  const onOpenModelAssignments = () => undefined;
  const draft = {
    features: { ocr: true, vr_overlay: true, visual_question_answering: false },
    ocr: DEFAULT_OCR_SETTINGS,
    vision: DEFAULT_VISION_SETTINGS,
    vr_overlay: DEFAULT_VR_OVERLAY_SETTINGS,
    model_defaults: {
      translation: { profile_id: null, model: "" },
      vision: { profile_id: null, model: "" },
    },
    local_inference: { gpu_preference: "auto" },
  } as unknown as Settings;

  const renderSection = () => expandTree(
    runner.render(() =>
      OcrSettingsSection({
        vrAvailable: true,
        draft,
        profiles: [],
        applySettings: () => undefined,
        onManageLocalModels,
        onOpenModelAssignments,
      }),
    ),
  );

  let tree = renderSection();
  await flushMicrotasks();
  tree = renderSection();

  assert.equal(desktopStatusCalls, 1);
  assert.equal(capturedCardProps.at(-1)?.onManageLocalModels, onManageLocalModels);
  assert.equal(capturedCardProps.at(-1)?.onOpenModelAssignments, onOpenModelAssignments);

  const alerts = findNodes(tree, (n) => hasClass(n, "inline-alert"));
  assert.equal(alerts.length, 1);
  assert.equal(alerts[0].props.role, "alert");
  assert.ok(textContent(alerts[0]).includes("settings.vrOcr.statusFailed"));

  const retryButton = findNodes(alerts[0], (n) => n.type === "button" && hasClass(n, "inline-alert-action"))[0];
  assert.ok(retryButton);
  shouldFail = false;
  (retryButton.props.onClick as () => void)();
  tree = renderSection();
  await flushMicrotasks();
  tree = renderSection();

  assert.equal(desktopStatusCalls, 2);
  assert.equal(findNodes(tree, (n) => hasClass(n, "inline-alert")).length, 0, "error alert should clear after successful retry");
});
