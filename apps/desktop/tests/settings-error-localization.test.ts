import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import test from "node:test";
import { build } from "esbuild";
import { createInstance, type i18n as I18nInstance } from "i18next";

import { localizedError, matchBackendErrorKey } from "../src/shared/app-utils.ts";
import { ApiError } from "../src/shared/protocol/api-error.ts";
import type { QwenModelRecord, QwenRuntimeStatus } from "../src/providers/types.ts";
import type { LocalLlamaModelsState } from "../src/settings/local-llama-api.ts";
import type { Settings } from "../src/settings/types.ts";
import type { VrOcrModelStatus, VrOcrSettings } from "../src/integrations/types.ts";
import { DEFAULT_OCR_WRIST_SETTINGS } from "../src/settings/vr-overlay-settings.ts";

const LOCALES = ["en-US", "ja-JP", "zh-CN", "zh-Hant"] as const;
const NON_ENGLISH_LOCALES = ["ja-JP", "zh-CN", "zh-Hant"] as const;

type JsonObject = Record<string, unknown>;

function loadLocale(name: string): JsonObject {
  return JSON.parse(
    readFileSync(new URL(`../src/i18n/locales/${name}.json`, import.meta.url), "utf8"),
  ) as JsonObject;
}

async function createI18nForLocale(locale: string): Promise<I18nInstance> {
  const i18n = createInstance();
  await i18n.init({
    resources: Object.fromEntries(LOCALES.map((name) => [name, {
      translation: loadLocale(name).translation as JsonObject,
    }])),
    lng: locale,
    fallbackLng: "en-US",
    interpolation: { escapeValue: false },
  });
  return i18n;
}

interface VNode {
  type: unknown;
  props: Record<string, unknown>;
}

function flushMicrotasks(turns = 10): Promise<void> {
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
    useEffectEvent<T>(callback: T) {
      return callback;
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

function primaryTextExcludingDetails(node: unknown): string {
  if (node == null || typeof node === "boolean") return "";
  if (typeof node === "string" || typeof node === "number") return String(node);
  if (Array.isArray(node)) return node.map(primaryTextExcludingDetails).join("");
  if (typeof node === "object" && "type" in node && "props" in node) {
    const vnode = node as VNode;
    if (vnode.type === "details") return "";
    return primaryTextExcludingDetails(vnode.props?.children);
  }
  return "";
}

function assertLocalizedWithCollapsedDetails(
  tree: unknown,
  rawError: string,
  expectedLocalized: string,
  expectedSummary: string,
  contextLabel: string,
) {
  const primary = primaryTextExcludingDetails(tree);
  assert.ok(
    primary.includes(expectedLocalized),
    `${contextLabel}: expected primary text to include "${expectedLocalized}", got: ${primary}`,
  );
  assert.ok(
    !primary.includes(rawError),
    `${contextLabel}: primary text must not expose raw backend error "${rawError}", got: ${primary}`,
  );

  const detailsNodes = findNodes(tree, (n) => n.type === "details");
  assert.ok(detailsNodes.length >= 1, `${contextLabel}: expected at least one <details> disclosure`);
  const matchingDetails = detailsNodes.find((node) => textContent(node).includes(rawError));
  assert.ok(matchingDetails, `${contextLabel}: expected a <details> containing raw error "${rawError}"`);
  assert.ok(!matchingDetails.props.open, `${contextLabel}: <details> must be collapsed by default`);

  const summaries = findNodes(matchingDetails, (n) => n.type === "summary");
  assert.equal(summaries.length, 1, `${contextLabel}: expected <summary> inside <details>`);
  assert.equal(summaries[0].props.className, "error-detail-summary");
  assert.equal(textContent(summaries[0]), expectedSummary);

  const chevrons = findNodes(
    summaries[0],
    (n) => n.type === "svg" && n.props.className === "error-detail-chevron",
  );
  assert.equal(chevrons.length, 1, `${contextLabel}: expected chevron SVG inside <summary>`);
  assert.equal(chevrons[0].props["aria-hidden"], "true");

  const bodies = findNodes(
    matchingDetails,
    (n) => n.type === "div" && n.props.className === "error-detail-body",
  );
  assert.equal(bodies.length, 1, `${contextLabel}: expected .error-detail-body wrapper inside <details>`);

  const codes = findNodes(bodies[0], (n) => n.type === "code");
  assert.equal(codes.length, 1, `${contextLabel}: expected <code> inside .error-detail-body`);
  assert.equal(textContent(codes[0]), rawError);
}

async function bundleComponent<T>(
  t: test.TestContext,
  entryUrl: URL,
  globals: Record<string, unknown>,
  extraMocks: Record<string, string> = {},
): Promise<T> {
  const key = `errLocTest${Math.random().toString(36).slice(2)}`;
  Object.assign(globalThis, { [key]: globals });
  t.after(() => {
    Reflect.deleteProperty(globalThis, key);
  });

  const bundle = await build({
    entryPoints: [fileURLToPath(entryUrl)],
    bundle: true,
    write: false,
    format: "esm",
    platform: "node",
    jsx: "automatic",
    plugins: [{
      name: "error-localization-test-mocks",
      setup(builder) {
        builder.onResolve(
          {
            filter: /^(react|react\/jsx-runtime|react-i18next|lucide-react|@tauri-apps\/api\/core|@tauri-apps\/plugin-dialog)$|\/providers\/api$|\/local-llama-api$|\/local-gpu$|\/useApiProfileCatalog$|\/integrations\/api$|\/core-client\/useCoreEventStream$|\/core-client\/transport$|\/core-client\/capabilities$|\/ocr\/api$|(?:^|\/)useOcrModels$|\/shared\/ui\/UndoToast$|\/shared\/ui\/ShortcutField$|\/shared\/ui\/LanguagePicker$|\/shared\/hooks\/use-confirm-action$|ConfirmDialog$|Popconfirm$|CustomLocalModelDialog$|ModelDirectorySetting$|SettingsControls$|SettingsDisclosure$|TranslationRouteList$|ModelSelectionField$|ApiCapabilitySelector$/,
          },
          (args) => ({ path: args.path, namespace: "mock" }),
        );
        builder.onLoad({ filter: /.*/, namespace: "mock" }, (args) => {
          for (const [suffix, contents] of Object.entries(extraMocks)) {
            if (args.path === suffix || args.path.endsWith(suffix)) {
              return { contents };
            }
          }
          if (args.path === "react") {
            return {
              contents: `export const { useState, useRef, useMemo, useCallback, useEffect, useEffectEvent } = globalThis.${key}.hooks;`,
            };
          }
          if (args.path === "react/jsx-runtime") {
            return {
              contents: "export const Fragment = ({ children }) => children; export const jsx = (type, props) => ({ type, props }); export const jsxs = jsx;",
            };
          }
          if (args.path === "react-i18next") {
            return {
              contents: `export const useTranslation = () => ({ t: globalThis.${key}.t, i18n: globalThis.${key}.i18n });`,
            };
          }
          if (args.path === "lucide-react") {
            return {
              contents: `
                const icon = (name) => (props) => ({ type: "svg", props: { ...props, "data-icon": name } });
                export const ArrowRight = icon("ArrowRight");
                export const AudioLines = icon("AudioLines");
                export const Box = icon("Box");
                export const Check = icon("Check");
                export const ChevronDown = icon("ChevronDown");
                export const Copy = icon("Copy");
                export const Cpu = icon("Cpu");
                export const Download = icon("Download");
                export const ExternalLink = icon("ExternalLink");
                export const Eye = icon("Eye");
                export const FlaskConical = icon("FlaskConical");
                export const FolderOpen = icon("FolderOpen");
                export const HardDrive = icon("HardDrive");
                export const Hash = icon("Hash");
                export const Image = icon("Image");
                export const Info = icon("Info");
                export const KeyRound = icon("KeyRound");
                export const Languages = icon("Languages");
                export const Layers = icon("Layers");
                export const Link2 = icon("Link2");
                export const LoaderCircle = icon("LoaderCircle");
                export const Monitor = icon("Monitor");
                export const Pencil = icon("Pencil");
                export const Play = icon("Play");
                export const Plug = icon("Plug");
                export const Plus = icon("Plus");
                export const RadioTower = icon("RadioTower");
                export const RectangleGoggles = icon("RectangleGoggles");
                export const RefreshCw = icon("RefreshCw");
                export const Save = icon("Save");
                export const ScanEye = icon("ScanEye");
                export const ScanText = icon("ScanText");
                export const Server = icon("Server");
                export const ShieldCheck = icon("ShieldCheck");
                export const Square = icon("Square");
                export const Trash2 = icon("Trash2");
                export const TriangleAlert = icon("TriangleAlert");
                export const Webhook = icon("Webhook");
                export const X = icon("X");
              `,
            };
          }
          if (args.path === "@tauri-apps/api/core") {
            return { contents: "export const invoke = async () => undefined; export const isTauri = () => false;" };
          }
          if (args.path === "@tauri-apps/plugin-dialog") {
            return { contents: "export const open = async () => null;" };
          }
          if (args.path.endsWith("/providers/api")) {
            return { contents: `export const providersApi = globalThis.${key}.providersApi ?? {};` };
          }
          if (args.path.endsWith("/local-llama-api")) {
            return {
              contents: `
                export const localLlamaApi = globalThis.${key}.localLlamaApi ?? {};
                export const refreshLocalLlamaModels = async () => undefined;
                export const splitLocalPath = (full) => ({ full, dir: "", file: full });
                export const isDedicatedTranslationProtocol = (protocol) => Boolean(protocol && protocol !== "standard_chat");
              `,
            };
          }
          if (args.path.endsWith("/local-gpu")) {
            return {
              contents: `
                export const FOLLOW_GLOBAL_GPU_VALUE = "__follow_global__";
                export const loadLocalGpuInventory = async () => ({ vulkan: [], directml: [] });
                export const notifyLocalRuntimeAvailable = () => undefined;
                export const resetLocalGpuInventory = () => undefined;
                export const useLocalGpuInventory = () => ({ inventory: { vulkan: [], directml: [] }, loading: false, refresh: async () => undefined });
                export const buildGpuSelectOptions = () => [];
                export const localGpuBackendLabel = () => "GPU";
              `,
            };
          }
          if (args.path.endsWith("/useApiProfileCatalog")) {
            return { contents: "export const refreshApiProfileCatalog = async () => undefined;" };
          }
          if (args.path.endsWith("/integrations/api")) {
            return { contents: `export const integrationsApi = globalThis.${key}.integrationsApi ?? {};` };
          }
          if (args.path.endsWith("/core-client/useCoreEventStream")) {
            return {
              contents: `
                export const subscribeCoreLanActiveRequestsUpdated = () => () => undefined;
                export const subscribeCoreLanPairingPinUpdated = () => () => undefined;
                export const subscribeCoreStreamResync = () => () => undefined;
              `,
            };
          }
          if (args.path.endsWith("/core-client/transport")) {
            return { contents: `export const request = async () => null;` };
          }
          if (args.path.endsWith("/core-client/capabilities")) {
            return {
              contents: `export const usePlatformCapabilities = () => ({ core: { inference: { ocr_directml: { supported: false } } }, desktop: { screenshot: { available: false } } });`,
            };
          }
          if (args.path.endsWith("/ocr/api")) {
            return { contents: `export const scanDesktopOcr = async () => undefined;` };
          }
          if (args.path.endsWith("useOcrModels")) {
            return { contents: `export const useOcrModels = () => globalThis.${key}.ocrModelsState;` };
          }
          if (args.path.endsWith("/shared/ui/UndoToast")) {
            return { contents: `export const useUndoToast = () => ({ showUndoToast: () => undefined });` };
          }
          if (args.path.endsWith("/shared/hooks/use-confirm-action")) {
            return { contents: `export const useConfirmAction = () => ({ confirm: () => undefined, dialog: null });` };
          }
          if (args.path.endsWith("SettingsDisclosure")) {
            return { contents: `export const SettingsDisclosure = ({ open, children }) => (open ? children : null);` };
          }
          if (args.path.endsWith("ApiCapabilitySelector")) {
            return {
              contents: `
                const icon = () => null;
                export const API_CAPABILITY_ICONS = { speech_to_text: icon, text_translation: icon, text_generation: icon };
              `,
            };
          }
          return {
            contents: `
              export const ConfirmDialog = () => null;
              export const Popconfirm = () => null;
              export const CustomLocalModelDialog = () => null;
              export const ModelDirectorySetting = () => null;
              export const PreferenceToggle = () => null;
              export const RangeField = () => null;
              export const Select = () => null;
              export const ShortcutField = () => null;
              export const LanguagePicker = () => null;
              export const TranslationRouteList = () => null;
              export const ModelSelectionField = () => null;
            `,
          };
        });
      },
    }],
  });

  return import(
    `data:text/javascript;base64,${Buffer.from(bundle.outputFiles[0].text).toString("base64")}`
  ) as Promise<T>;
}

test("all four locales define every new error key without raw English fallbacks or {{error}} interpolation", async () => {
  const requiredKeys = [
    "errors.backend.portInUse",
    "errors.backend.listenFailed",
    "errors.backend.invalidListenAddress",
    "errors.backend.downloadInterrupted",
    "errors.localLlama.runtimeDownloadFailed",
    "errors.localLlama.serverExited",
    "errors.asr.runtimeDownloadFailed",
    "errors.asr.runtimeFailed",
    "errors.asr.runtimeExited",
    "errors.asr.modelDownloadFailed",
    "errors.ocr.assetDownloadFailed",
    "errors.ocr.downloadInterrupted",
    "errors.externalApi.startFailed",
    "errors.externalApi.tokenRequired",
    "errors.lanServer.startFailed",
    "errors.lanServer.tokenRequired",
    "errors.mcp.startFailed",
    "errors.vrcx.connectionFailed",
    "errors.vrcx.heartbeatTimeout",
    "errors.vrcx.connectionClosed",
    "errors.vrcx.unavailable",
    "settings.system.externalApi.runtime.failed",
  ];

  const enI18n = await createI18nForLocale("en-US");
  const enValues = new Map<string, string>();
  for (const key of requiredKeys) {
    const value = enI18n.t(key);
    assert.ok(value.trim() && value !== key, `en-US:${key} must be defined`);
    enValues.set(key, value);
  }
  assert.ok(
    !enValues.get("settings.system.externalApi.runtime.failed")!.includes("{{error}}"),
    "en-US externalApi.runtime.failed must not interpolate {{error}}",
  );

  for (const locale of NON_ENGLISH_LOCALES) {
    const i18n = await createI18nForLocale(locale);
    for (const key of requiredKeys) {
      const value = i18n.t(key);
      assert.ok(value.trim() && value !== key, `${locale}:${key} must be defined`);
      assert.notEqual(value, enValues.get(key), `${locale}:${key} must be translated, not raw English`);
    }
    assert.ok(
      !i18n.t("settings.system.externalApi.runtime.failed").includes("{{error}}"),
      `${locale} externalApi.runtime.failed must not interpolate {{error}}`,
    );
  }
});

test("localizedError maps known backend prefixes across all locales and preserves ApiError/structured codes", async () => {
  const cases: Array<[string, string]> = [
    ["Failed to listen for External API on 127.0.0.1:8765: Address already in use (os error 98)", "errors.backend.portInUse"],
    ["Failed to listen for LAN server on 0.0.0.0:8769: Only one usage of each socket address is normally permitted. (os error 10048)", "errors.backend.portInUse"],
    ["Failed to listen for MCP on 127.0.0.1:8768: Permission denied (os error 13)", "errors.backend.listenFailed"],
    ["Invalid External API listen address: not-an-ip", "errors.backend.invalidListenAddress"],
    ["External API token is required for the configured listener", "errors.externalApi.tokenRequired"],
    ["LAN server token is required before starting the listener", "errors.lanServer.tokenRequired"],
    ["MCP token is required for the configured listener", "errors.mcp.token_required"],
    ["Local llama-server exited: exit status: 1", "errors.localLlama.serverExited"],
    ["Qwen ASR runtime exited: signal: 9", "errors.asr.runtimeExited"],
    ["OCR download task terminated unexpectedly", "errors.ocr.downloadInterrupted"],
    ["Download task terminated unexpectedly", "errors.backend.downloadInterrupted"],
    ["VRCX-0 heartbeat timed out", "errors.vrcx.heartbeatTimeout"],
    ["VRCX-0 connection closed", "errors.vrcx.connectionClosed"],
    ["VRCX-0 integration became unavailable", "errors.vrcx.unavailable"],
  ];

  for (const [raw, expectedKey] of cases) {
    assert.equal(matchBackendErrorKey(raw), expectedKey);
  }

  for (const locale of LOCALES) {
    const i18n = await createI18nForLocale(locale);
    const t = i18n.t.bind(i18n);

    for (const [raw, expectedKey] of cases) {
      assert.equal(localizedError(raw, t, "errors.localLlama.runtimeFailed"), t(expectedKey));
    }

    // Unknown raw string falls back to fallbackKey
    assert.equal(
      localizedError("unexpected raw socket failure", t, "errors.externalApi.startFailed"),
      t("errors.externalApi.startFailed"),
    );

    // Structured error code string still resolves directly
    assert.equal(
      localizedError("asr.cloud_connect_failed", t, "errors.asr.runtimeFailed"),
      t("errors.asr.cloud_connect_failed"),
    );

    // ApiError behavior is preserved
    const apiErr = new ApiError({
      code: "audio.device_in_use",
      detail: "AUDCLNT_E_DEVICE_IN_USE",
      status: 503,
    });
    assert.equal(
      localizedError(apiErr, t, "errors.asr.runtimeFailed"),
      `${t("errors.audio.device_in_use")}\n${t("errors.audio.diagnostic_detail", { detail: "AUDCLNT_E_DEVICE_IN_USE" })}`,
    );
  }
});

test("localizedError formats settings.recognition_language_unsupported with localized language names and appends detail for settings.invalid across all locales", async () => {
  const { localizedLanguageName } = await import("../src/shared/lib/language-catalog.ts");

  for (const locale of LOCALES) {
    const i18n = await createI18nForLocale(locale);
    const t = i18n.t.bind(i18n);

    const unsupportedAsrErr = new ApiError({
      code: "settings.recognition_language_unsupported",
      params: {
        channel: "speaker",
        service_id: "mimo_transcription",
        language: "ru",
        supported: ["zh", "en"],
      },
      detail: "Unsupported recognition language for mimo_transcription: ru. Use zh, en.",
      status: 422,
    });
    const renderedUnsupported = localizedError(unsupportedAsrErr, t, "errors.settings.apply");
    const expectedLanguage = localizedLanguageName("ru", locale);
    const expectedSupported = ["zh", "en"].map((code) => localizedLanguageName(code, locale)).join(" / ");
    assert.equal(
      renderedUnsupported,
      t("errors.settings.recognition_language_unsupported", {
        language: expectedLanguage,
        supported: expectedSupported,
      }),
    );
    assert.ok(renderedUnsupported.includes(expectedLanguage), `${locale} should include localized rejected language`);
    assert.ok(renderedUnsupported.includes(expectedSupported), `${locale} should include localized supported languages`);
    assert.ok(!renderedUnsupported.includes("\n"), `${locale} should not append raw backend detail for structured recognition_language_unsupported`);

    // Uncoded settings.invalid appends diagnostic detail when non-empty and distinct
    const invalidSettingsErr = new ApiError({
      code: "settings.invalid",
      detail: "Unsupported managed Qwen ASR device: tpu",
      status: 422,
    });
    assert.equal(
      localizedError(invalidSettingsErr, t, "errors.settings.apply"),
      `${t("errors.settings.invalid")}\n${t("errors.audio.diagnostic_detail", { detail: "Unsupported managed Qwen ASR device: tpu" })}`,
    );

    // settings.invalid omits diagnostic detail when empty or identical to localized prefix
    const emptyDetailErr = new ApiError({
      code: "settings.invalid",
      detail: "   ",
      status: 422,
    });
    assert.equal(
      localizedError(emptyDetailErr, t, "errors.settings.apply"),
      t("errors.settings.invalid"),
    );

    const identicalDetailErr = new ApiError({
      code: "settings.invalid",
      detail: t("errors.settings.invalid"),
      status: 422,
    });
    assert.equal(
      localizedError(identicalDetailErr, t, "errors.settings.apply"),
      t("errors.settings.invalid"),
    );
  }
});

function installDomStubs(t: test.TestContext) {
  const prevWindow = (globalThis as Record<string, unknown>).window;
  const prevDocument = (globalThis as Record<string, unknown>).document;
  (globalThis as Record<string, unknown>).window = {
    setTimeout: () => 0,
    clearTimeout: () => undefined,
    setInterval: () => 0,
    clearInterval: () => undefined,
  };
  (globalThis as Record<string, unknown>).document = {
    hidden: false,
    addEventListener: () => undefined,
    removeEventListener: () => undefined,
  };
  t.after(() => {
    if (prevWindow === undefined) Reflect.deleteProperty(globalThis, "window");
    else (globalThis as Record<string, unknown>).window = prevWindow;
    if (prevDocument === undefined) Reflect.deleteProperty(globalThis, "document");
    else (globalThis as Record<string, unknown>).document = prevDocument;
  });
}

test("all six runtime and model Settings panels localize raw .error strings with collapsed details in ja-JP, zh-CN, and zh-Hant", async (t) => {
  installDomStubs(t);
  const baseRuntime: QwenRuntimeStatus = {
    available: false,
    running: false,
    status: "error",
    device: "cpu",
    device_name: null,
    fallback: null,
    gpu_devices: [],
    error: null,
    installation: {
      status: "error",
      version: "b5000",
      installed_version: null,
      update_available: false,
      progress: 0,
      downloaded_bytes: 0,
      total_bytes: 1024,
      error: null,
    },
  };

  for (const locale of NON_ENGLISH_LOCALES) {
    const i18n = await createI18nForLocale(locale);
    const translate = i18n.t.bind(i18n);
    const summaryLabel = translate("visionWindow.errorDetail");

    // 1. LlamaRuntimePanel
    {
      const runner = createHookRunner();
      t.after(() => runner.unmount());
      const { LlamaRuntimePanel } = await bundleComponent<
        typeof import("../src/settings/local-llama/LlamaRuntimePanel.tsx")
      >(t, new URL("../src/settings/local-llama/LlamaRuntimePanel.tsx", import.meta.url), {
        hooks: runner.hooks,
        t: translate,
        i18n,
      });
      const raw = "TLS handshake failed while downloading llama.cpp zip";
      const tree = expandTree(runner.render(() => LlamaRuntimePanel({
        runtime: { ...baseRuntime, installation: { ...baseRuntime.installation, error: raw } },
        loading: false,
        locale,
        disabled: false,
        onDownload: async () => undefined,
        onCancelDownload: async () => undefined,
      })));
      assertLocalizedWithCollapsedDetails(
        tree,
        raw,
        translate("errors.localLlama.runtimeDownloadFailed"),
        summaryLabel,
        `${locale} LlamaRuntimePanel`,
      );
    }

    // 2. CustomLocalModelsPanel (both runtime row and hideRuntimeRow footer alert)
    for (const hideRuntimeRow of [false, true]) {
      const runner = createHookRunner();
      t.after(() => runner.unmount());
      const raw = "Local llama-server exited: exit status: 137";
      const state: LocalLlamaModelsState = {
        runtime: {
          runtime_available: true,
          status: "error",
          active_model_id: null,
          device: "cpu",
          device_name: null,
          fallback: null,
          gpu_devices: [],
          error: raw,
          installation: { ...baseRuntime.installation, status: "installed", error: null },
        },
        models: [],
      };
      const { CustomLocalModelsPanel } = await bundleComponent<
        typeof import("../src/settings/local-llama/CustomLocalModelsPanel.tsx")
      >(t, new URL("../src/settings/local-llama/CustomLocalModelsPanel.tsx", import.meta.url), {
        hooks: runner.hooks,
        t: translate,
        i18n,
        localLlamaApi: { status: async () => state },
      });
      runner.render(() => CustomLocalModelsPanel({ locale, disabled: false, hideRuntimeRow }));
      await flushMicrotasks();
      const tree = expandTree(
        runner.render(() => CustomLocalModelsPanel({ locale, disabled: false, hideRuntimeRow })),
      );
      assertLocalizedWithCollapsedDetails(
        tree,
        raw,
        translate("errors.localLlama.serverExited"),
        summaryLabel,
        `${locale} CustomLocalModelsPanel(hideRuntimeRow=${hideRuntimeRow})`,
      );
    }

    // 3. ManagedQwenSettings (QwenRuntimePanel installation.error + ManagedQwenSettings runtime.error)
    {
      const runner = createHookRunner();
      t.after(() => runner.unmount());
      const { ManagedQwenSettings } = await bundleComponent<
        typeof import("../src/settings/recognition/ManagedQwenSettings.tsx")
      >(t, new URL("../src/settings/recognition/ManagedQwenSettings.tsx", import.meta.url), {
        hooks: runner.hooks,
        t: translate,
        i18n,
      });
      const installRaw = "HTTP 503 Service Unavailable fetching runtime archive";
      const runtimeRaw = "Qwen ASR runtime exited: exit status: 1";
      const draft = {
        asr: { managed_qwen: { package_id: "qwen3-asr-0.6b-q8_0", device: "auto", gpu_device: null, keep_loaded: false } },
        local_inference: { gpu_preference: "auto" },
      } as unknown as Settings;
      const tree = expandTree(runner.render(() => ManagedQwenSettings({
        draft,
        models: [],
        ready: true,
        runtime: {
          ...baseRuntime,
          error: runtimeRaw,
          installation: { ...baseRuntime.installation, error: installRaw },
        },
        disabled: false,
        onUpdateQwen: () => undefined,
        onDownloadRuntime: async () => undefined,
        onCancelRuntimeDownload: async () => undefined,
      })));
      assertLocalizedWithCollapsedDetails(
        tree,
        installRaw,
        translate("errors.asr.runtimeDownloadFailed"),
        summaryLabel,
        `${locale} ManagedQwenSettings/QwenRuntimePanel`,
      );
      assertLocalizedWithCollapsedDetails(
        tree,
        runtimeRaw,
        translate("errors.asr.runtimeExited"),
        summaryLabel,
        `${locale} ManagedQwenSettings/runtime`,
      );
    }

    // 4. ModelManagerPanel
    {
      const runner = createHookRunner();
      t.after(() => runner.unmount());
      const { ModelManagerPanel } = await bundleComponent<
        typeof import("../src/settings/recognition/ModelManagerPanel.tsx")
      >(t, new URL("../src/settings/recognition/ModelManagerPanel.tsx", import.meta.url), {
        hooks: runner.hooks,
        t: translate,
        i18n,
      });
      const raw = "Checksum mismatch for qwen3-asr-0.6b-q8_0.gguf";
      const models: QwenModelRecord[] = [{
        id: "qwen3-asr-0.6b-q8_0",
        engine: "qwen_asr",
        repository: "Qwen/Qwen3-ASR-0.6B-GGUF",
        revision: "main",
        status: "error",
        progress: 0.4,
        downloaded_bytes: 400,
        total_bytes: 1000,
        error: raw,
      }];
      const tree = expandTree(runner.render(() => ModelManagerPanel({
        locale,
        disabled: false,
        qwen: {
          models,
          ready: true,
          loading: false,
          message: "",
          selectedId: null,
          onDownload: async () => undefined,
          onCancel: async () => undefined,
          onRemove: async () => undefined,
        },
        directoryText: "/models",
        saveState: "idle",
        onSetDirectoryText: () => undefined,
        onUpdateDirectory: () => undefined,
        onChooseDirectory: async () => undefined,
      })));
      assertLocalizedWithCollapsedDetails(
        tree,
        raw,
        translate("errors.asr.modelDownloadFailed"),
        summaryLabel,
        `${locale} ModelManagerPanel`,
      );
    }

    // 5. OcrModelManagerPanel
    {
      const runner = createHookRunner();
      t.after(() => runner.unmount());
      const raw = "OCR download task terminated unexpectedly";
      const ocrModels: VrOcrModelStatus = {
        state: "error",
        downloaded_bytes: 0,
        total_bytes: 2048,
        error: raw,
      };
      const { OcrModelManagerPanel } = await bundleComponent<
        typeof import("../src/settings/ocr/OcrModelManagerPanel.tsx")
      >(t, new URL("../src/settings/ocr/OcrModelManagerPanel.tsx", import.meta.url), {
        hooks: runner.hooks,
        t: translate,
        i18n,
        ocrModelsState: {
          models: ocrModels,
          loading: false,
          busy: false,
          removing: false,
          error: "",
          retry: async () => ocrModels,
          download: async () => true,
          remove: async () => true,
        },
      });
      const tree = expandTree(runner.render(() => OcrModelManagerPanel({ locale, disabled: false })));
      assertLocalizedWithCollapsedDetails(
        tree,
        raw,
        translate("errors.ocr.downloadInterrupted"),
        summaryLabel,
        `${locale} OcrModelManagerPanel`,
      );
    }

    // 6. OcrSettingsCard
    {
      const runner = createHookRunner();
      try {
        const raw = "Failed to extract PP-OCRv6 archive: permission denied";
        const ocrModels: VrOcrModelStatus = {
          state: "error",
          downloaded_bytes: 0,
          total_bytes: 2048,
          error: raw,
        };
        const { OcrSettingsCard } = await bundleComponent<
          typeof import("../src/settings/sections/OcrSettingsCard.tsx")
        >(t, new URL("../src/settings/sections/OcrSettingsCard.tsx", import.meta.url), {
          hooks: runner.hooks,
          t: translate,
          i18n,
          ocrModelsState: {
            models: ocrModels,
            loading: false,
            busy: false,
            removing: false,
            error: "",
            retry: async () => ocrModels,
            download: async () => true,
            remove: async () => true,
          },
        });
        const config: VrOcrSettings = {
          master_enabled: true,
          enabled: false,
          desktop_enabled: false,
          use_vision_model: false,
          display_mode: "wrist",
          device: "cpu",
          gpu_device: null,
          keep_loaded: false,
          timeout_seconds: 30,
          minimum_confidence: 0.5,
          display_seconds: 15,
          background_opacity: 0.8,
          hand_gesture_enabled: false,
          shortcut: "",
          region_fraction: 0.5,
          wrist: DEFAULT_OCR_WRIST_SETTINGS,
          targets: [],
        };
        const tree = expandTree(runner.render(() => OcrSettingsCard({
          vrAvailable: false,
          config,
          profiles: [],
          disabled: false,
          desktopStatus: null,
          onChange: () => undefined,
        })));
        assertLocalizedWithCollapsedDetails(
          tree,
          raw,
          translate("errors.ocr.assetDownloadFailed"),
          summaryLabel,
          `${locale} OcrSettingsCard`,
        );
      } finally {
        runner.unmount();
      }
    }
  }
});

test("all four system and integration Settings cards localize runtimeStatus.error with collapsed details in ja-JP, zh-CN, and zh-Hant", async (t) => {
  installDomStubs(t);
  const tokenStatus = { configured: true, stored_configured: true, environment_override: false };

  for (const locale of NON_ENGLISH_LOCALES) {
    const i18n = await createI18nForLocale(locale);
    const translate = i18n.t.bind(i18n);
    const summaryLabel = translate("visionWindow.errorDetail");

    // 7. ExternalApiSettingsCard
    {
      const runner = createHookRunner();
      try {
        const raw = "Failed to listen for External API on 127.0.0.1:8765: Address already in use (os error 98)";
        const { ExternalApiSettingsCard } = await bundleComponent<
          typeof import("../src/settings/system/ExternalApiSettingsCard.tsx")
        >(t, new URL("../src/settings/system/ExternalApiSettingsCard.tsx", import.meta.url), {
          hooks: runner.hooks,
          t: translate,
          i18n,
          integrationsApi: {
            externalApiTokenStatus: async () => tokenStatus,
            externalApiRuntimeStatus: async () => ({
              state: "failed",
              address: "127.0.0.1:8765",
              error: raw,
            }),
          },
        });
        const config = { enabled: true, host: "127.0.0.1", port: 8765, require_token: true };
        runner.render(() => ExternalApiSettingsCard({ config, saveState: "idle", onChange: () => undefined }));
        await flushMicrotasks();
        const tree = expandTree(
          runner.render(() => ExternalApiSettingsCard({ config, saveState: "idle", onChange: () => undefined })),
        );
        assertLocalizedWithCollapsedDetails(
          tree,
          raw,
          translate("errors.backend.portInUse"),
          summaryLabel,
          `${locale} ExternalApiSettingsCard`,
        );
        const primary = primaryTextExcludingDetails(tree);
        assert.ok(primary.includes(translate("settings.system.externalApi.runtime.failed")));
      } finally {
        runner.unmount();
      }
    }

    // 8. LanServerSettingsCard
    {
      const runner = createHookRunner();
      try {
        const raw = "LAN server token is required before starting the listener";
        const { LanServerSettingsCard } = await bundleComponent<
          typeof import("../src/settings/system/LanServerSettingsCard.tsx")
        >(t, new URL("../src/settings/system/LanServerSettingsCard.tsx", import.meta.url), {
          hooks: runner.hooks,
          t: translate,
          i18n,
          integrationsApi: {
            lanServerTokenStatus: async () => tokenStatus,
            lanServerRuntimeStatus: async () => ({
              state: "failed",
              address: "0.0.0.0:8769",
              active_requests: 0,
              error: raw,
            }),
            lanServerPairPinStatus: async () => ({ active: false, pin: null, expires_in_seconds: 0 }),
          },
        });
        const config = {
          enabled: true,
          host: "0.0.0.0",
          port: 8769,
          node_name: "",
          mdns_enabled: true,
          allow_private_networks_only: true,
          exports: { asr_qwen: true, translation_plamo: true, llm_llama: true },
        };
        const props = {
          config,
          serverPort: 8765,
          externalApiEnabled: false,
          externalApiPort: 8766,
          mcpEnabled: false,
          mcpPort: 8768,
          saveState: "idle" as const,
          onChange: () => undefined,
        };
        runner.render(() => LanServerSettingsCard(props));
        await flushMicrotasks();
        const tree = expandTree(runner.render(() => LanServerSettingsCard(props)));
        assertLocalizedWithCollapsedDetails(
          tree,
          raw,
          translate("errors.lanServer.tokenRequired"),
          summaryLabel,
          `${locale} LanServerSettingsCard`,
        );
      } finally {
        runner.unmount();
      }
    }

    // 9. McpSettingsCard
    {
      const runner = createHookRunner();
      try {
        const raw = "Failed to listen for MCP on 127.0.0.1:8768: Address already in use (os error 98)";
        const { McpSettingsCard } = await bundleComponent<
          typeof import("../src/settings/system/McpSettingsCard.tsx")
        >(t, new URL("../src/settings/system/McpSettingsCard.tsx", import.meta.url), {
          hooks: runner.hooks,
          t: translate,
          i18n,
          integrationsApi: {
            mcpTokenStatus: async () => tokenStatus,
            mcpRuntimeStatus: async () => ({
              state: "failed",
              address: "127.0.0.1:8768",
              active_sessions: 0,
              active_tools: 0,
              error: raw,
            }),
          },
        });
        const props = {
          config: {
            enabled: true,
            host: "127.0.0.1",
            port: 8768,
            require_token: true,
            permissions: {
              allow_read: true,
              allow_learning_write: true,
              allow_chatbox_send: false,
              allow_runtime_control: false,
              allow_settings_write: false,
            },
          },
          serverPort: 8765,
          externalApiEnabled: false,
          externalApiPort: 8766,
          saveState: "idle" as const,
          onChange: () => undefined,
        };
        runner.render(() => McpSettingsCard(props));
        await flushMicrotasks();
        const tree = expandTree(runner.render(() => McpSettingsCard(props)));
        assertLocalizedWithCollapsedDetails(
          tree,
          raw,
          translate("errors.backend.portInUse"),
          summaryLabel,
          `${locale} McpSettingsCard`,
        );
      } finally {
        runner.unmount();
      }
    }

    // 10. VrcxIntegrationSettingsCard
    {
      const runner = createHookRunner();
      try {
        const raw = "VRCX-0 WebSocket error: Connection refused (os error 111)";
        const { VrcxIntegrationSettingsCard } = await bundleComponent<
          typeof import("../src/settings/system/VrcxIntegrationSettingsCard.tsx")
        >(t, new URL("../src/settings/system/VrcxIntegrationSettingsCard.tsx", import.meta.url), {
          hooks: runner.hooks,
          t: translate,
          i18n,
          integrationsApi: {
            vrcxTokenStatus: async () => tokenStatus,
            vrcxRuntimeStatus: async () => ({
              state: "error",
              error: raw,
              world_name: null,
              member_count: 0,
            }),
          },
        });
        const props = {
          config: {
            enabled: true,
            port: 22500,
            include_in_llm_context: true,
            include_in_asr_context: false,
          },
          saveState: "idle" as const,
          onChange: () => undefined,
        };
        runner.render(() => VrcxIntegrationSettingsCard(props));
        await flushMicrotasks();
        const tree = expandTree(runner.render(() => VrcxIntegrationSettingsCard(props)));
        assertLocalizedWithCollapsedDetails(
          tree,
          raw,
          translate("errors.vrcx.connectionFailed"),
          summaryLabel,
          `${locale} VrcxIntegrationSettingsCard`,
        );
      } finally {
        runner.unmount();
      }
    }
  }
});
