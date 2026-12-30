import assert from "node:assert/strict";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { build } from "esbuild";

import {
  buildTargetRouteKeys,
  updateTargetLanguageAtIndex,
} from "../src/settings/translation/language-settings.ts";
import { DEFAULT_OCR_SETTINGS } from "../src/settings/vr-overlay-settings.ts";
import type { TranslationTargetSettings } from "../src/settings/types.ts";

interface MockNode {
  type: unknown;
  key?: string | number | null;
  props: Record<string, unknown>;
}

function makeTarget(target_language: string): TranslationTargetSettings {
  return {
    target_language,
    backend: "api",
    profile_id: null,
    model: "",
    use_default_model: true,
    thinking_enabled: false,
  };
}

function collectNodes(node: unknown, predicate: (entry: MockNode) => boolean, output: MockNode[] = []): MockNode[] {
  if (!node || typeof node !== "object") return output;
  if (Array.isArray(node)) {
    for (const child of node) collectNodes(child, predicate, output);
    return output;
  }
  const entry = node as MockNode;
  if (predicate(entry)) output.push(entry);
  if (entry.props && "children" in entry.props) {
    collectNodes(entry.props.children, predicate, output);
  }
  return output;
}

async function bundleLanguagePicker(t: test.TestContext) {
  const key = `langPickerTest${Math.random().toString(36).slice(2)}`;
  Object.assign(globalThis, { [key]: {} });
  t.after(() => {
    Reflect.deleteProperty(globalThis, key);
  });

  const bundle = await build({
    entryPoints: [fileURLToPath(new URL("../src/shared/ui/LanguagePicker.tsx", import.meta.url))],
    bundle: true,
    write: false,
    format: "esm",
    platform: "node",
    jsx: "automatic",
    plugins: [{
      name: "language-picker-mocks",
      setup(builder) {
        builder.onResolve(
          { filter: /^(react|react\/jsx-runtime|react-i18next)$|\.\/DropdownField$/ },
          (args) => ({ path: args.path, namespace: "mock" }),
        );
        builder.onLoad({ filter: /.*/, namespace: "mock" }, (args) => {
          if (args.path === "react") {
            return { contents: "export const useMemo = (fn) => fn();" };
          }
          if (args.path === "react/jsx-runtime") {
            return {
              contents: "export const Fragment = ({ children }) => children; export const jsx = (type, props, key) => ({ type, key, props }); export const jsxs = jsx;",
            };
          }
          if (args.path === "react-i18next") {
            return {
              contents: `
                export const useTranslation = () => ({
                  t: (k, opts) => opts?.code ? k + ":" + opts.code : k,
                  i18n: { resolvedLanguage: "en-US", language: "en-US" },
                });
              `,
            };
          }
          return {
            contents: "export const DropdownField = (props) => ({ type: 'DropdownField', props });",
          };
        });
      },
    }],
  });

  return import(
    `data:text/javascript;base64,${Buffer.from(bundle.outputFiles[0].text).toString("base64")}`
  ) as Promise<typeof import("../src/shared/ui/LanguagePicker.tsx")>;
}

async function bundleTranslationRouteList(
  t: test.TestContext,
  globals: {
    refs: Array<{ current: unknown }>;
    animatedKeys: string[][];
    scheduledRemovals: Array<{ key: string; commit: () => void }>;
    toasts: Array<{ message: string; onUndo: () => void }>;
  },
) {
  const key = `routeListTest${Math.random().toString(36).slice(2)}`;
  Object.assign(globalThis, { [key]: globals });
  t.after(() => {
    Reflect.deleteProperty(globalThis, key);
  });

  const bundle = await build({
    entryPoints: [fileURLToPath(new URL("../src/settings/translation/TranslationRouteList.tsx", import.meta.url))],
    bundle: true,
    write: false,
    format: "esm",
    platform: "node",
    jsx: "automatic",
    plugins: [{
      name: "route-list-mocks",
      setup(builder) {
        builder.onResolve(
          { filter: /^(react|react\/jsx-runtime|react-i18next|lucide-react)$|\/use-animated-list$|\/LanguagePicker$|\/UndoToast$/ },
          (args) => ({ path: args.path, namespace: "mock" }),
        );
        builder.onLoad({ filter: /.*/, namespace: "mock" }, (args) => {
          if (args.path === "react") {
            return {
              contents: `
                let refCursor = 0;
                export const useRef = (initial) => {
                  const refs = globalThis.${key}.refs;
                  if (!refs[refCursor]) refs[refCursor] = { current: initial };
                  const ref = refs[refCursor];
                  refCursor = (refCursor + 1) % 2;
                  return ref;
                };
              `,
            };
          }
          if (args.path === "react/jsx-runtime") {
            return {
              contents: "export const Fragment = ({ children }) => children; export const jsx = (type, props, key) => ({ type, key, props }); export const jsxs = jsx;",
            };
          }
          if (args.path === "react-i18next") {
            return {
              contents: `
                export const useTranslation = () => ({
                  t: (k, opts) => opts?.language ? k + ":" + opts.language : k,
                  i18n: { resolvedLanguage: "en-US", language: "en-US" },
                });
              `,
            };
          }
          if (args.path === "lucide-react") {
            return {
              contents: `
                const icon = (name) => (props) => ({ type: "svg", props: { ...props, "data-icon": name } });
                export const ArrowDown = icon("ArrowDown");
                export const ArrowUp = icon("ArrowUp");
                export const Plus = icon("Plus");
                export const Trash2 = icon("Trash2");
              `,
            };
          }
          if (args.path.endsWith("/use-animated-list")) {
            return {
              contents: `
                export const useAnimatedList = (keys) => {
                  globalThis.${key}.animatedKeys.push([...keys]);
                  return {
                    bindContainerRef: () => undefined,
                    bindItemRef: (itemKey) => () => itemKey,
                    isRemoving: () => false,
                    scheduleRemove: (itemKey, commit) => {
                      globalThis.${key}.scheduledRemovals.push({ key: itemKey, commit });
                      commit();
                    },
                  };
                };
              `,
            };
          }
          if (args.path.endsWith("/UndoToast")) {
            return {
              contents: `
                export const useUndoToast = () => ({
                  showUndoToast: (toast) => { globalThis.${key}.toasts.push(toast); },
                });
              `,
            };
          }
          return {
            contents: "export const LanguagePicker = (props) => ({ type: 'LanguagePicker', props });",
          };
        });
      },
    }],
  });

  return import(
    `data:text/javascript;base64,${Buffer.from(bundle.outputFiles[0].text).toString("base64")}`
  ) as Promise<typeof import("../src/settings/translation/TranslationRouteList.tsx")>;
}

async function bundleOcrSettingsCard(t: test.TestContext) {
  const key = `ocrCardDupTest${Math.random().toString(36).slice(2)}`;
  Object.assign(globalThis, { [key]: {} });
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
      name: "ocr-card-dup-mocks",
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
            return {
              contents: `
                export const useState = (init) => [typeof init === "function" ? init() : init, () => undefined];
                export const useRef = (init) => ({ current: init });
                export const useEffect = () => undefined;
                export const useLayoutEffect = () => undefined;
                export const useMemo = (fn) => fn();
                export const useCallback = (fn) => fn;
                export const useId = () => "mock-id";
              `,
            };
          }
          if (args.path === "react/jsx-runtime") {
            return {
              contents: "export const Fragment = ({ children }) => children; export const jsx = (type, props, key) => ({ type, key, props }); export const jsxs = jsx;",
            };
          }
          if (args.path === "react-i18next") {
            return {
              contents: `
                export const useTranslation = () => ({
                  t: (k) => k,
                  i18n: { resolvedLanguage: "en-US", language: "en-US" },
                });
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
            return { contents: "export const useOcrModels = () => ({ models: null, loading: false, error: '', retry: async () => undefined });" };
          }
          if (args.path.endsWith("/core-client/transport")) {
            return { contents: "export const request = async () => null;" };
          }
          if (args.path.endsWith("/core-client/capabilities")) {
            return {
              contents: "export const usePlatformCapabilities = () => ({ core: { inference: { ocr_directml: { supported: false } } }, desktop: { screenshot: { available: true } } });",
            };
          }
          if (args.path.endsWith("/ocr/api")) {
            return { contents: "export const scanDesktopOcr = async () => undefined;" };
          }
          if (args.path.endsWith("/local-gpu")) {
            return {
              contents: "export const FOLLOW_GLOBAL_GPU_VALUE = '__follow__'; export const useLocalGpuInventory = () => ({ inventory: { directml: [] } }); export const buildGpuSelectOptions = () => [];",
            };
          }
          if (args.path.endsWith("/UndoToast")) {
            return { contents: "export const useUndoToast = () => ({ showUndoToast: () => undefined });" };
          }
          if (args.path.endsWith("/SettingsDisclosure")) {
            return { contents: "export const SettingsDisclosure = ({ open, children }) => open ? children : null;" };
          }
          if (args.path.endsWith("/LanguagePicker")) {
            return { contents: "export const LanguagePicker = (props) => ({ type: 'LanguagePicker', props });" };
          }
          return {
            contents: "export const TranslationRouteList = () => null; export const ShortcutField = () => null; export const ModelSelectionField = () => null;",
          };
        });
      },
    }],
  });

  return import(
    `data:text/javascript;base64,${Buffer.from(bundle.outputFiles[0].text).toString("base64")}`
  ) as Promise<typeof import("../src/settings/sections/OcrSettingsCard.tsx")>;
}

test("LanguagePicker rejects excluded, available, and current canonical codes in createOption while allowing unused BCP-47 tags", async (t) => {
  const { LanguagePicker } = await bundleLanguagePicker(t);

  const tree = LanguagePicker({
    label: "Target language",
    value: "pt-br",
    languageCodes: ["en", "ja", "fr-ca"],
    excludedLanguageCodes: ["zh-Hans", "ko", "es-mx"],
    allowCustom: true,
    compact: true,
    onChange: () => undefined,
  }) as unknown as MockNode;

  const createOption = tree.props.createOption as (query: string) => { value: string; label: string; description: string } | null;
  assert.equal(typeof createOption, "function");

  // Excluded codes (exact and non-canonical casing)
  assert.equal(createOption("zh-Hans"), null);
  assert.equal(createOption("zh-hans"), null);
  assert.equal(createOption("KO"), null);
  assert.equal(createOption("es-MX"), null);

  // Already available languageCodes (exact and non-canonical casing)
  assert.equal(createOption("en"), null);
  assert.equal(createOption("EN"), null);
  assert.equal(createOption("fr-CA"), null);

  // Current value (canonicalized)
  assert.equal(createOption("pt-BR"), null);
  assert.equal(createOption("pt-br"), null);

  // Invalid tags
  assert.equal(createOption("not a language"), null);
  assert.equal(createOption(""), null);

  // Valid unused custom BCP-47 tag
  const custom = createOption("tlh-latn");
  assert.ok(custom);
  assert.equal(custom.value, "tlh-Latn");
  assert.equal(custom.description, "translation.languagePicker.useCustom:tlh-Latn");

  // Optional excludedLanguageCodes omitted
  const treeWithoutExclusions = LanguagePicker({
    label: "Single language",
    value: "ja",
    languageCodes: ["ja", "en"],
    allowCustom: true,
    compact: true,
    onChange: () => undefined,
  }) as unknown as MockNode;
  const createWithoutExclusions = treeWithoutExclusions.props.createOption as (query: string) => { value: string } | null;
  assert.equal(createWithoutExclusions("ja"), null);
  assert.equal(createWithoutExclusions("zh-hans")?.value, "zh-Hans");
});

test("buildTargetRouteKeys generates unique keys for duplicate targets while keeping unique target keys stable across reorder", () => {
  const uniqueKeys = buildTargetRouteKeys([makeTarget("ja"), makeTarget("en")]);
  const reorderedKeys = buildTargetRouteKeys([makeTarget("en"), makeTarget("ja")]);
  assert.deepEqual(reorderedKeys, [uniqueKeys[1], uniqueKeys[0]]);

  const duplicateKeys = buildTargetRouteKeys([makeTarget("ja"), makeTarget("ja"), makeTarget("en")]);
  assert.equal(new Set(duplicateKeys).size, 3);
  assert.notEqual(duplicateKeys[0], duplicateKeys[1]);
});

test("updateTargetLanguageAtIndex blocks canonical duplicates on sibling rows and allows valid updates", () => {
  const initial = [makeTarget("zh-Hans"), makeTarget("en")];
  assert.equal(updateTargetLanguageAtIndex(initial, 1, "zh-hans"), initial);
  assert.equal(updateTargetLanguageAtIndex(initial, 1, "zh-Hans"), initial);

  const updated = updateTargetLanguageAtIndex(initial, 1, "tlh-Latn");
  assert.notEqual(updated, initial);
  assert.deepEqual(updated.map((item) => item.target_language), ["zh-Hans", "tlh-Latn"]);
});

test("TranslationRouteList guards duplicate edits, keeps row keys unique, and deletes duplicate rows by index", async (t) => {
  const globals = {
    refs: [] as Array<{ current: unknown }>,
    animatedKeys: [] as string[][],
    scheduledRemovals: [] as Array<{ key: string; commit: () => void }>,
    toasts: [] as Array<{ message: string; onUndo: () => void }>,
  };
  const { TranslationRouteList } = await bundleTranslationRouteList(t, globals);

  let currentTargets = [makeTarget("zh-Hans"), makeTarget("zh-Hans")];
  let changeCalls = 0;
  const onChange = (next: TranslationTargetSettings[]) => {
    changeCalls += 1;
    currentTargets = next;
  };

  const tree = TranslationRouteList({
    title: "Speaker",
    targets: currentTargets,
    profiles: [],
    disabled: false,
    onChange,
  }) as unknown as MockNode;

  // Unique keys for useAnimatedList and rendered rows
  assert.equal(globals.animatedKeys.length, 1);
  assert.equal(new Set(globals.animatedKeys[0]).size, 2);

  const rows = collectNodes(tree, (node) => node.type === "div" && node.props.className === "translation-route-row");
  assert.equal(rows.length, 2);
  assert.notEqual(rows[0].key, rows[1].key);
  assert.deepEqual([rows[0].key, rows[1].key], globals.animatedKeys[0]);

  // Sibling target_language values passed to excludedLanguageCodes and onChange guarded
  const pickers = collectNodes(
    tree,
    (node) => typeof node.type === "function" && node.type.name === "LanguagePicker",
  );
  assert.equal(pickers.length, 2);
  assert.deepEqual(pickers[0].props.excludedLanguageCodes, ["zh-Hans"]);
  assert.deepEqual(pickers[1].props.excludedLanguageCodes, ["zh-Hans"]);

  (pickers[1].props.onChange as (lang: string) => void)("zh-hans");
  assert.equal(changeCalls, 0);
  assert.deepEqual(currentTargets.map((item) => item.target_language), ["zh-Hans", "zh-Hans"]);

  // Clicking Delete on second duplicate row removes only that row and shows Undo toast
  const deleteButtons = collectNodes(
    tree,
    (node) => node.type === "button" && node.props["aria-label"] === "common.delete",
  );
  assert.equal(deleteButtons.length, 2);
  (deleteButtons[1].props.onClick as () => void)();

  assert.equal(changeCalls, 1);
  assert.equal(currentTargets.length, 1);
  assert.equal(currentTargets[0].target_language, "zh-Hans");
  assert.equal(globals.toasts.length, 1);

  // Attempting to delete when only 1 target remains is blocked by latest.length <= 1 guard
  globals.refs[0].current = currentTargets;
  (deleteButtons[0].props.onClick as () => void)();
  assert.equal(changeCalls, 1);
  assert.equal(currentTargets.length, 1);
});

test("OcrSettingsCard passes excludedLanguageCodes and ignores duplicate canonical language updates in Vision mode", async (t) => {
  const { OcrSettingsCard } = await bundleOcrSettingsCard(t);

  const targets = [makeTarget("zh-Hans"), makeTarget("en")];
  const patches: Array<Partial<typeof DEFAULT_OCR_SETTINGS>> = [];

  const tree = OcrSettingsCard({
    vrAvailable: false,
    config: {
      ...DEFAULT_OCR_SETTINGS,
      master_enabled: true,
      use_vision_model: true,
      targets,
    },
    profiles: [],
    disabled: false,
    desktopStatus: null,
    onChange: (patch) => patches.push(patch),
  }) as unknown as MockNode;

  const pickers = collectNodes(
    tree,
    (node) => typeof node.type === "function" && node.type.name === "LanguagePicker",
  );
  assert.equal(pickers.length, 2);
  assert.deepEqual(pickers[0].props.excludedLanguageCodes, ["en"]);
  assert.deepEqual(pickers[1].props.excludedLanguageCodes, ["zh-Hans"]);

  // Duplicate canonical code is ignored
  (pickers[1].props.onChange as (lang: string) => void)("zh-hans");
  assert.equal(patches.length, 0);

  // Unused language updates only the edited row
  (pickers[1].props.onChange as (lang: string) => void)("ja");
  assert.equal(patches.length, 1);
  assert.deepEqual(
    patches[0].targets?.map((item) => item.target_language),
    ["zh-Hans", "ja"],
  );
});
