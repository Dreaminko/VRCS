import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { build } from "esbuild";
import { createInstance } from "i18next";

type JsonObject = Record<string, unknown>;

interface VNode {
  type: unknown;
  props: Record<string, unknown>;
}

const localeDirectory = new URL("../src/i18n/locales/", import.meta.url);
const localeNames = readdirSync(localeDirectory)
  .filter((filename) => filename.endsWith(".json"))
  .map((filename) => filename.replace(/\.json$/, ""))
  .sort();

function loadLocale(name: string): JsonObject {
  return JSON.parse(
    readFileSync(new URL(`../src/i18n/locales/${name}.json`, import.meta.url), "utf8"),
  ) as JsonObject;
}

function collectNodes(node: unknown, predicate: (vnode: VNode) => boolean, out: VNode[] = []): VNode[] {
  if (!node || typeof node !== "object") return out;
  if (Array.isArray(node)) {
    for (const child of node) collectNodes(child, predicate, out);
    return out;
  }
  const vnode = node as VNode;
  if ("type" in vnode && "props" in vnode && vnode.props && typeof vnode.props === "object") {
    if (predicate(vnode)) out.push(vnode);
    collectNodes(vnode.props.children, predicate, out);
  }
  return out;
}

function createHooks() {
  const slots: unknown[] = [];
  let index = 0;
  return {
    reset() {
      index = 0;
    },
    hooks: {
      useId() {
        return "dropdown-test-id";
      },
      useState(initial: unknown) {
        const slot = index++;
        if (!(slot in slots)) slots[slot] = typeof initial === "function" ? initial() : initial;
        return [slots[slot], (value: unknown) => {
          slots[slot] = typeof value === "function" ? value(slots[slot]) : value;
        }];
      },
      useReducer(reducer: (state: unknown, action: unknown) => unknown, initial: unknown) {
        const slot = index++;
        if (!(slot in slots)) slots[slot] = initial;
        return [slots[slot], (action: unknown) => {
          slots[slot] = reducer(slots[slot], action);
        }];
      },
      useRef(initial: unknown) {
        const slot = index++;
        if (!(slot in slots)) slots[slot] = { current: initial };
        return slots[slot];
      },
      useMemo<T>(callback: () => T, deps: unknown[]) {
        const slot = index++;
        const previous = slots[slot] as { deps: unknown[]; value: T } | undefined;
        if (!previous || deps.some((dep, i) => !Object.is(dep, previous.deps[i]))) {
          slots[slot] = { deps, value: callback() };
        }
        return (slots[slot] as { value: T }).value;
      },
      useCallback<T>(callback: T, deps: unknown[]) {
        const slot = index++;
        const previous = slots[slot] as { deps: unknown[]; value: T } | undefined;
        if (!previous || deps.some((dep, i) => !Object.is(dep, previous.deps[i]))) {
          slots[slot] = { deps, value: callback };
        }
        return (slots[slot] as { value: T }).value;
      },
      useEffect() {},
      useLayoutEffect() {},
    },
  };
}

async function createTranslator() {
  const i18n = createInstance();
  await i18n.init({
    resources: Object.fromEntries(localeNames.map((name) => [name, {
      translation: loadLocale(name).translation as JsonObject,
    }])),
    lng: "en-US",
    fallbackLng: "en-US",
    interpolation: { escapeValue: false },
  });
  return i18n;
}

test("DropdownField supplies localized fallback copy for missing or whitespace-only props in every locale", async () => {
  const i18n = await createTranslator();
  let translate: (key: string) => string = (key) => i18n.t(key);
  const hookState = createHooks();
  const key = `dropdownDefaultsTest${Math.random().toString(36).slice(2)}`;

  Object.assign(globalThis, {
    [key]: {
      hooks: hookState.hooks,
      useTranslation: () => ({ t: (k: string) => translate(k) }),
      jsx(type: unknown, props: Record<string, unknown>) {
        return { type, props };
      },
    },
  });

  const bundle = await build({
    entryPoints: [fileURLToPath(new URL("../src/shared/ui/DropdownField.tsx", import.meta.url))],
    bundle: true,
    write: false,
    format: "esm",
    platform: "node",
    jsx: "automatic",
    plugins: [{
      name: "dropdown-field-stubs",
      setup(builder) {
        builder.onResolve({
          filter: /^(react|react\/jsx-runtime|react-dom|react-i18next|lucide-react)$|\/use-dismissible-layer$|\/use-dropdown-menu$/,
        }, (args) => ({ path: args.path, namespace: "test" }));
        builder.onLoad({ filter: /.*/, namespace: "test" }, (args) => {
          if (args.path === "react") {
            return { contents: `export const {useCallback, useEffect, useId, useLayoutEffect, useMemo, useReducer, useRef, useState} = globalThis.${key}.hooks;` };
          }
          if (args.path === "react/jsx-runtime") {
            return { contents: `export const jsx = globalThis.${key}.jsx; export const jsxs = globalThis.${key}.jsx; export const Fragment = Symbol("Fragment");` };
          }
          if (args.path === "react-dom") {
            return { contents: "export const createPortal = (node) => node; export const flushSync = (fn) => fn();" };
          }
          if (args.path === "react-i18next") {
            return { contents: `export const useTranslation = () => globalThis.${key}.useTranslation();` };
          }
          if (args.path === "lucide-react") {
            return { contents: "export const Check = () => null; export const ChevronDown = () => null; export const Search = () => null;" };
          }
          if (args.path.endsWith("use-dismissible-layer")) {
            return { contents: "export const useDismissibleLayer = () => {};" };
          }
          return {
            contents: 'export const useDropdownMenu = () => ({ menuRef: { current: null }, menuMounted: true, floatingPosition: { top: 0, left: 0 }, floatingSide: "bottom" });',
          };
        });
      },
    }],
  });

  const { DropdownField } = await import(
    `data:text/javascript;base64,${Buffer.from(bundle.outputFiles[0].text).toString("base64")}`
  ) as typeof import("../src/shared/ui/DropdownField.tsx");

  try {
    const renderDropdown = (props: Partial<Parameters<typeof DropdownField>[0]> = {}) => {
      hookState.reset();
      return DropdownField({
        label: "Test picker",
        value: "",
        options: [],
        searchable: true,
        onChange: () => {},
        ...props,
      }) as unknown as VNode;
    };

    for (const locale of localeNames) {
      await i18n.changeLanguage(locale);
      const expectedPlaceholder = i18n.t("common.dropdownSearchPlaceholder");
      const expectedEmpty = i18n.t("common.dropdownEmpty");
      assert.ok(expectedPlaceholder.trim() && expectedPlaceholder !== "common.dropdownSearchPlaceholder", `${locale} default search placeholder`);
      assert.ok(expectedEmpty.trim() && expectedEmpty !== "common.dropdownEmpty", `${locale} default empty label`);

      for (const variant of [
        { searchPlaceholder: undefined, emptyLabel: undefined },
        { searchPlaceholder: "   ", emptyLabel: "\t\n " },
      ]) {
        const tree = renderDropdown(variant);
        const searchInput = collectNodes(tree, (node) => node.type === "input" && node.props.className === "dropdown-search")[0];
        const emptyParagraph = collectNodes(tree, (node) => node.type === "p" && node.props.className === "dropdown-empty")[0];
        assert.ok(searchInput, `${locale}: expected search input`);
        assert.ok(emptyParagraph, `${locale}: expected empty paragraph`);
        assert.equal(searchInput.props.placeholder, expectedPlaceholder);
        assert.equal(searchInput.props["aria-label"], expectedPlaceholder);
        assert.equal(emptyParagraph.props.children, expectedEmpty);
      }
    }

    // Caller-supplied strings are preserved without override.
    await i18n.changeLanguage("en-US");
    const customTree = renderDropdown({
      searchPlaceholder: "Search languages…",
      emptyLabel: "No matching languages",
    });
    const customInput = collectNodes(customTree, (node) => node.type === "input" && node.props.className === "dropdown-search")[0];
    const customEmpty = collectNodes(customTree, (node) => node.type === "p" && node.props.className === "dropdown-empty")[0];
    assert.equal(customInput.props.placeholder, "Search languages…");
    assert.equal(customInput.props["aria-label"], "Search languages…");
    assert.equal(customEmpty.props.children, "No matching languages");

    // Search input aria-label falls back to label if resolved placeholder is empty.
    translate = () => "";
    const fallbackAriaTree = renderDropdown({ label: "Recognition source" });
    const fallbackInput = collectNodes(fallbackAriaTree, (node) => node.type === "input" && node.props.className === "dropdown-search")[0];
    assert.equal(fallbackInput.props["aria-label"], "Recognition source");
  } finally {
    Reflect.deleteProperty(globalThis, key);
  }
});

test("RecognitionSettingsSection, ModelSelectionField, and GlobalSearchFilters pass localized copy to searchable DropdownFields", async () => {
  const i18n = await createTranslator();

  // Verify all new caller keys resolve to non-empty translations in every locale.
  const callerKeys = [
    "settings.recognition.sourceSearchPlaceholder",
    "settings.recognition.sourceEmpty",
    "settings.modelAssignments.profileSearchPlaceholder",
    "settings.modelAssignments.profileEmpty",
    "globalSearch.filters.speakerEmpty",
    "globalSearch.filters.languageEmpty",
  ];
  for (const locale of localeNames) {
    await i18n.changeLanguage(locale);
    for (const k of callerKeys) {
      const value = i18n.t(k);
      assert.ok(value.trim() && value !== k, `${locale}:${k} must be translated`);
    }
  }

  // Render RecognitionSettingsSection and inspect captured DropdownField props.
  {
    const capturedDropdowns: Record<string, unknown>[] = [];
    const DropdownStub = (props: Record<string, unknown>) => {
      capturedDropdowns.push(props);
      return null;
    };
    const key = `recognitionDropdownTest${Math.random().toString(36).slice(2)}`;
    Object.assign(globalThis, {
      [key]: {
        DropdownStub,
        jsx(type: unknown, props: Record<string, unknown>) {
          if (type === DropdownStub) capturedDropdowns.push(props);
          return { type, props };
        },
      },
    });
    const bundle = await build({
      entryPoints: [fileURLToPath(new URL("../src/settings/sections/RecognitionSettingsSection.tsx", import.meta.url))],
      bundle: true,
      write: false,
      format: "esm",
      platform: "node",
      jsx: "automatic",
      plugins: [{
        name: "recognition-dropdown-stubs",
        setup(builder) {
          builder.onResolve({
            filter: /^(react\/jsx-runtime|react-i18next|lucide-react)$|\/DropdownField$|\/CloudProviderSettings$|\/ManagedQwenSettings$|\/RecognitionLanguageSelect$|\/VadSettings$|\/ProviderIconBadge$|\/capabilities$/,
          }, (args) => ({ path: args.path, namespace: "test" }));
          builder.onLoad({ filter: /.*/, namespace: "test" }, (args) => {
            if (args.path === "react/jsx-runtime") {
              return { contents: `export const jsx = globalThis.${key}.jsx; export const jsxs = globalThis.${key}.jsx; export const Fragment = Symbol("Fragment");` };
            }
            if (args.path === "react-i18next") {
              return { contents: "const t = key => key; export const useTranslation = () => ({ t });" };
            }
            if (args.path === "lucide-react") {
              return { contents: "export const AudioLines = () => null; export const HardDrive = () => null; export const Languages = () => null;" };
            }
            if (args.path.endsWith("DropdownField")) {
              return { contents: `export const DropdownField = globalThis.${key}.DropdownStub;` };
            }
            if (args.path.endsWith("capabilities")) {
              return { contents: "export const CapabilityNotice = () => null; export const usePlatformCapabilities = () => ({ core: { inference: { qwen_cpu: { supported: true } } } });" };
            }
            return {
              contents: [
                "export const CloudProviderSettings = () => null;",
                "export const ManagedQwenSettings = () => null;",
                "export const RecognitionLanguagesGroup = () => null;",
                "export const VadSettings = () => null;",
                "export const ProviderIconBadge = () => null;",
              ].join("\n"),
            };
          });
        },
      }],
    });
    const { RecognitionSettingsSection } = await import(
      `data:text/javascript;base64,${Buffer.from(bundle.outputFiles[0].text).toString("base64")}`
    ) as typeof import("../src/settings/sections/RecognitionSettingsSection.tsx");
    Reflect.deleteProperty(globalThis, key);

    RecognitionSettingsSection({
      draft: {
        asr: {
          backend: "qwen_local_managed",
          profile_id: null,
          service: null,
          service_settings: {},
          speaker_languages: ["auto"],
          microphone_languages: ["auto"],
        },
        vad: {},
      } as never,
      apiProfiles: [],
      providerDefinitions: [],
      modelStatus: "ready",
      models: { qwen: [], qwenReady: true, qwenRuntime: null } as never,
      actions: {
        updateRecognitionSource: () => {},
        updateAsr: () => {},
        updateRecognitionService: () => {},
        updateManagedQwen: () => {},
        updateVad: () => {},
      } as never,
    });

    const sourceDropdown = capturedDropdowns.find((entry) => entry.searchable === true);
    assert.ok(sourceDropdown, "expected searchable recognition source DropdownField");
    assert.equal(sourceDropdown.searchPlaceholder, "settings.recognition.sourceSearchPlaceholder");
    assert.equal(sourceDropdown.emptyLabel, "settings.recognition.sourceEmpty");
  }

  // Render GlobalSearchFilters and verify speaker and language dropdowns receive emptyLabel props.
  {
    const hookState = createHooks();
    const capturedDropdowns: Record<string, unknown>[] = [];
    const DropdownStub = (props: Record<string, unknown>) => {
      capturedDropdowns.push(props);
      return null;
    };
    const key = `globalSearchDropdownTest${Math.random().toString(36).slice(2)}`;
    Object.assign(globalThis, {
      [key]: {
        hooks: hookState.hooks,
        DropdownStub,
        jsx(type: unknown, props: Record<string, unknown>) {
          if (type === DropdownStub) capturedDropdowns.push(props);
          return { type, props };
        },
      },
    });
    const bundle = await build({
      entryPoints: [fileURLToPath(new URL("../src/search/GlobalSearchFilters.tsx", import.meta.url))],
      bundle: true,
      write: false,
      format: "esm",
      platform: "node",
      jsx: "automatic",
      plugins: [{
        name: "global-search-dropdown-stubs",
        setup(builder) {
          builder.onResolve({
            filter: /^(react|react\/jsx-runtime|react-i18next|lucide-react)$|\/DropdownField$|\/translation-languages$/,
          }, (args) => ({ path: args.path, namespace: "test" }));
          builder.onLoad({ filter: /.*/, namespace: "test" }, (args) => {
            if (args.path === "react") {
              return { contents: `export const {useMemo} = globalThis.${key}.hooks;` };
            }
            if (args.path === "react/jsx-runtime") {
              return { contents: `export const jsx = globalThis.${key}.jsx; export const jsxs = globalThis.${key}.jsx; export const Fragment = Symbol("Fragment");` };
            }
            if (args.path === "react-i18next") {
              return { contents: 'const t = key => key; export const useTranslation = () => ({ t, i18n: { resolvedLanguage: "en-US" } });' };
            }
            if (args.path === "lucide-react") {
              return { contents: "export const ArrowUpDown = () => null; export const AudioLines = () => null; export const CalendarDays = () => null; export const Languages = () => null; export const RotateCcw = () => null; export const ScanSearch = () => null; export const Users = () => null; export const X = () => null;" };
            }
            if (args.path.endsWith("DropdownField")) {
              return { contents: `export const DropdownField = globalThis.${key}.DropdownStub;` };
            }
            return {
              contents: [
                "export const canonicalLanguageTag = code => code;",
                "export const languageSearchText = (_lang, code) => code;",
                "export const localizedLanguageName = code => code;",
                "export const translationLanguage = () => null;",
              ].join("\n"),
            };
          });
        },
      }],
    });
    const { GlobalSearchFilters } = await import(
      `data:text/javascript;base64,${Buffer.from(bundle.outputFiles[0].text).toString("base64")}`
    ) as typeof import("../src/search/GlobalSearchFilters.tsx");
    Reflect.deleteProperty(globalThis, key);

    const sevenSpeakers = Array.from({ length: 7 }, (_, i) => ({ id: `s${i}`, label: `Speaker ${i}`, count: 1 }));
    const sevenLanguages = ["en", "ja", "zh-CN", "ko", "fr", "de", "es"];
    hookState.reset();
    GlobalSearchFilters({
      visible: true,
      expanded: true,
      activeFilterCount: 0,
      filters: {
        currentConversationOnly: false,
        source: "",
        speakerId: "",
        language: "",
        matchIn: "all",
        datePreset: "all",
        sort: "relevance",
      },
      facets: {
        speakers: sevenSpeakers,
        languages: sevenLanguages,
      },
      hasSelectedConversation: true,
      onChange: () => {},
      onReset: () => {},
    });

    const speakerDropdown = capturedDropdowns.find((entry) => entry.label === "globalSearch.filters.speaker");
    const languageDropdown = capturedDropdowns.find((entry) => entry.label === "globalSearch.filters.language");
    assert.ok(speakerDropdown, "expected speaker filter DropdownField");
    assert.ok(languageDropdown, "expected language filter DropdownField");
    assert.equal(speakerDropdown.searchable, true);
    assert.equal(speakerDropdown.emptyLabel, "globalSearch.filters.speakerEmpty");
    assert.equal(languageDropdown.searchable, true);
    assert.equal(languageDropdown.emptyLabel, "globalSearch.filters.languageEmpty");
  }

  // Render ModelBindingEditor in cloud mode and verify profile DropdownField receives searchPlaceholder & emptyLabel.
  {
    const hookState = createHooks();
    const capturedDropdowns: Record<string, unknown>[] = [];
    const DropdownStub = (props: Record<string, unknown>) => {
      capturedDropdowns.push(props);
      return null;
    };
    const key = `modelSelectionDropdownTest${Math.random().toString(36).slice(2)}`;
    Object.assign(globalThis, {
      [key]: {
        hooks: hookState.hooks,
        DropdownStub,
        jsx(type: unknown, props: Record<string, unknown>) {
          if (type === DropdownStub) capturedDropdowns.push(props);
          return { type, props };
        },
      },
    });
    const bundle = await build({
      entryPoints: [fileURLToPath(new URL("../src/settings/api/ModelSelectionField.tsx", import.meta.url))],
      bundle: true,
      write: false,
      format: "esm",
      platform: "node",
      jsx: "automatic",
      plugins: [{
        name: "model-selection-dropdown-stubs",
        setup(builder) {
          builder.onResolve({
            filter: /^(react|react\/jsx-runtime|react-i18next|lucide-react)$|\/DropdownField$|\/InlineAlert$|\/ProviderIconBadge$|\/capabilities$|\/SettingsDialog$|\/useProfileModels$|\/local-llama-api$|\/ReasoningControlField$/,
          }, (args) => ({ path: args.path, namespace: "test" }));
          builder.onLoad({ filter: /.*/, namespace: "test" }, (args) => {
            if (args.path === "react") {
              return { contents: `export const {useEffect, useMemo, useRef, useState} = globalThis.${key}.hooks; export const useLayoutEffect = useEffect;` };
            }
            if (args.path === "react/jsx-runtime") {
              return { contents: `export const jsx = globalThis.${key}.jsx; export const jsxs = globalThis.${key}.jsx; export const Fragment = Symbol("Fragment");` };
            }
            if (args.path === "react-i18next") {
              return { contents: 'const t = key => key; export const useTranslation = () => ({ t, i18n: { resolvedLanguage: "en-US" } });' };
            }
            if (args.path === "lucide-react") {
              return { contents: "export const Cloud = () => null; export const Cpu = () => null; export const Pencil = () => null; export const RefreshCw = () => null;" };
            }
            if (args.path.endsWith("DropdownField")) {
              return { contents: `export const DropdownField = globalThis.${key}.DropdownStub; export const EditableDropdownField = () => null;` };
            }
            if (args.path.endsWith("capabilities")) {
              return { contents: "export const CapabilityNotice = () => null; export const usePlatformCapabilities = () => ({ core: null });" };
            }
            if (args.path.endsWith("SettingsDialog")) {
              return { contents: "export const SettingsDialog = ({ children }) => (typeof children === 'function' ? children({ requestClose: () => {} }) : children);" };
            }
            if (args.path.endsWith("useProfileModels")) {
              return { contents: "export const useProfileModels = () => ({ models: [], modelDetails: {}, loading: false, error: null, refresh: async () => {} });" };
            }
            if (args.path.endsWith("local-llama-api")) {
              return {
                contents: [
                  'export const MANAGED_LLAMA_PROFILE_ID = "managed-llama";',
                  "export const isLocalLlamaProfile = () => false;",
                  "export const localLlamaModelsForCapability = () => [];",
                  "export const useLocalLlamaModels = () => ({ models: [], loading: false });",
                ].join("\n"),
              };
            }
            return {
              contents: [
                "export const InlineAlert = () => null;",
                "export const LocalModelIconBadge = () => null;",
                "export const ProviderIconBadge = () => null;",
                "export const ReasoningControlField = () => null;",
              ].join("\n"),
            };
          });
        },
      }],
    });
    const { ModelBindingEditor } = await import(
      `data:text/javascript;base64,${Buffer.from(bundle.outputFiles[0].text).toString("base64")}`
    ) as typeof import("../src/settings/api/ModelSelectionField.tsx");
    Reflect.deleteProperty(globalThis, key);

    hookState.reset();
    ModelBindingEditor({
      capability: "text_translation",
      value: {
        backend: "api",
        profile_id: null,
        model: "",
        use_default_model: false,
        thinking_enabled: false,
        reasoning_control: null,
      } as never,
      profiles: [],
      localModels: [],
      localLoading: false,
      floatingLayer: "dialog",
      onChange: () => {},
    });

    const profileDropdown = capturedDropdowns.find((entry) => entry.label === "settings.translation.profile");
    assert.ok(profileDropdown, "expected cloud API profile DropdownField");
    assert.equal(profileDropdown.searchable, true);
    assert.equal(profileDropdown.searchPlaceholder, "settings.modelAssignments.profileSearchPlaceholder");
    assert.equal(profileDropdown.emptyLabel, "settings.modelAssignments.profileEmpty");
  }
});
