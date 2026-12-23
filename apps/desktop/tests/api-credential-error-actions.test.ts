import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import test from "node:test";
import { build } from "esbuild";
import * as React from "react";
import * as ReactDom from "react-dom";
import { renderToStaticMarkup } from "react-dom/server";
import * as ReactJsxRuntime from "react/jsx-runtime";

import type { ApiCapability, ApiProfileView, ProviderDefinition } from "../src/providers/types.ts";
import type { Settings } from "../src/settings/types.ts";

type JsonObject = Record<string, unknown>;

const enTranslation = (JSON.parse(
  readFileSync(new URL("../src/i18n/locales/en-US.json", import.meta.url), "utf8"),
) as { translation: JsonObject }).translation;

function translate(key: string): string {
  let current: unknown = enTranslation;
  for (const segment of key.split(".")) {
    if (!current || typeof current !== "object" || !(segment in current)) return key;
    current = (current as JsonObject)[segment];
  }
  return typeof current === "string" ? current : key;
}

const ALL_CAPABILITIES: ApiCapability[] = [
  "speech_to_text",
  "text_generation",
  "text_translation",
  "image_understanding",
];

function createProfile(overrides: Partial<ApiProfileView> = {}): ApiProfileView {
  return {
    id: "openai-profile",
    name: "OpenAI Profile",
    provider: "openai",
    provider_display_name: "OpenAI",
    enabled_capabilities: ALL_CAPABILITIES,
    active: false,
    translation_active: false,
    status: "ready",
    credential: {
      configured: true,
      stored_configured: true,
      environment_override: false,
      storage_available: true,
      reason_code: null,
      source: "credential_manager",
    },
    capabilities: {
      supports_streaming: true,
      supports_model_listing: true,
      requires_api_key: true,
      is_local: false,
      supports_context: true,
      supports_translation: true,
      supports_asr: true,
      supports_text_generation: true,
      supports_image_understanding: true,
      supports_custom_translation_language: true,
      supported_languages: [],
    },
    support_levels: { asr: "native", translation: "native" },
    ...overrides,
  };
}

function createDefinition(): ProviderDefinition {
  return {
    id: "openai",
    display_name: "OpenAI",
    category: "cloud_provider",
    connection: {
      base_url: { mode: "fixed", default: "https://api.openai.com/v1" },
      auth_modes: ["bearer"],
      default_auth_mode: "bearer",
      fields: [],
    },
    services: [],
    support_levels: { asr: "native", translation: "native" },
    capabilities: createProfile().capabilities,
  };
}

function createSettings(): Settings {
  return {
    asr: {
      backend: "",
      speaker_languages: [],
      microphone_languages: [],
      managed_qwen: { package_id: "", device: "auto" },
      active_profile_id: null,
      service_settings: {},
    },
    translation: {
      mode: "llm",
      microphone_targets: [],
      speaker_targets: [],
    },
  } as unknown as Settings;
}

interface MockProfilesOptions {
  profiles: ApiProfileView[];
  retryingCatalog?: boolean;
  loading?: boolean;
  retryCatalog?: () => Promise<void>;
}

async function loadApiManagementSection(t: test.TestContext, options: MockProfilesOptions) {
  const key = `apiCredentialErrorTest${Math.random().toString(36).slice(2)}`;
  const definition = createDefinition();

  Object.assign(globalThis, {
    [key]: {
      react: React,
      reactDom: ReactDom,
      jsxRuntime: ReactJsxRuntime,
      t: translate,
      i18n: { language: "en-US", resolvedLanguage: "en-US" },
      useApiProfiles: () => ({
        profiles: options.profiles,
        providerDefinitions: [definition],
        loading: options.loading ?? false,
        catalogError: "",
        retryingCatalog: options.retryingCatalog ?? false,
        retryCatalog: options.retryCatalog ?? (async () => {}),
        busy: null,
        isBusy: () => false,
        isTesting: () => false,
        cancelTest: () => {},
        message: "",
        messageIsError: false,
        editorError: "",
        editorErrorField: undefined,
        clearEditorError: () => {},
        rowFeedback: {},
        modelCatalogs: {},
        refreshModels: async () => false,
        previewUpdate: async () => null,
        previewDeletion: async () => null,
        create: async () => false,
        update: async () => false,
        activate: async () => false,
        test: async () => null,
        removeCredential: async () => false,
        remove: async () => false,
      }),
    },
  });
  t.after(() => {
    Reflect.deleteProperty(globalThis, key);
  });

  const bundle = await build({
    entryPoints: [fileURLToPath(new URL("../src/settings/sections/ApiManagementSettingsSection.tsx", import.meta.url))],
    bundle: true,
    write: false,
    format: "esm",
    platform: "node",
    jsx: "automatic",
    define: { "import.meta.env.VITE_VRCS_SESSION_TOKEN": '""' },
    plugins: [{
      name: "api-credential-error-test-boundaries",
      setup(builder) {
        builder.onResolve({ filter: /^(react|react\/jsx-runtime|react-dom|react-i18next)$/ }, (args) => ({
          path: args.path,
          namespace: "test-boundary",
        }));
        builder.onResolve({ filter: /\/useApiProfiles(\.ts)?$/ }, () => ({
          path: "useApiProfiles",
          namespace: "test-boundary",
        }));
        builder.onLoad({ filter: /.*/, namespace: "test-boundary" }, (args) => {
          if (args.path === "react") {
            return {
              contents: `
                const r = globalThis.${key}.react;
                export const {
                  Fragment, StrictMode, createContext, createElement, forwardRef, memo,
                  useCallback, useContext, useEffect, useId, useImperativeHandle,
                  useLayoutEffect, useMemo, useReducer, useRef, useState, useSyncExternalStore,
                } = r;
                export default r;
              `,
            };
          }
          if (args.path === "react/jsx-runtime") {
            return { contents: `export const { Fragment, jsx, jsxs } = globalThis.${key}.jsxRuntime;` };
          }
          if (args.path === "react-dom") {
            return { contents: `export const { createPortal, flushSync } = globalThis.${key}.reactDom;` };
          }
          if (args.path === "react-i18next") {
            return {
              contents: `export const useTranslation = () => ({ t: globalThis.${key}.t, i18n: globalThis.${key}.i18n });`,
            };
          }
          return {
            contents: `export const useApiProfiles = () => globalThis.${key}.useApiProfiles();`,
          };
        });
      },
    }],
  });

  const mod = await import(
    `data:text/javascript;base64,${Buffer.from(bundle.outputFiles[0].text).toString("base64")}`
  ) as typeof import("../src/settings/sections/ApiManagementSettingsSection.tsx");

  return mod.ApiManagementSettingsSection;
}

function extractRowActions(html: string, profileName: string): { row: string; actions: string } {
  const escaped = profileName.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  const rowMatch = html.match(new RegExp(`<section class="api-profile-row[^"]*" aria-label="${escaped}">([\\s\\S]*?)<\\/section>`));
  assert.ok(rowMatch, `Expected row for profile "${profileName}"`);
  const actionsMatch = rowMatch[1].match(/<div class="api-profile-actions">([\s\S]*?)<\/div>/);
  assert.ok(actionsMatch, `Expected .api-profile-actions inside row "${profileName}"`);
  return { row: rowMatch[1], actions: actionsMatch[1] };
}

test("ApiManagementSettingsSection renders distinct row actions for credential_error, managed credential_error, unsupported, and ready profiles", async (t) => {
  const profiles: ApiProfileView[] = [
    createProfile({
      id: "cred-err",
      name: "Credential Error Profile",
      status: "credential_error",
      active: true,
      translation_active: true,
      credential: {
        configured: false,
        stored_configured: false,
        environment_override: false,
        storage_available: false,
        reason_code: "credentials.read_failed",
        source: null,
      },
    }),
    createProfile({
      id: "managed-cred-err",
      name: "Managed Credential Error",
      status: "credential_error",
      managed: true,
      credential: {
        configured: false,
        stored_configured: false,
        environment_override: false,
        storage_available: false,
        reason_code: "credentials.read_failed",
        source: null,
      },
    }),
    createProfile({
      id: "unsupported-prof",
      name: "Unsupported Profile",
      status: "unsupported",
      active: true,
      translation_active: true,
    }),
    createProfile({
      id: "ready-prof",
      name: "Ready Profile",
      status: "ready",
      active: true,
      translation_active: true,
    }),
  ];

  const ApiManagementSettingsSection = await loadApiManagementSection(t, { profiles });
  const html = renderToStaticMarkup(
    React.createElement(ApiManagementSettingsSection, {
      settings: createSettings(),
      onRefreshSettings: async () => {},
      onOpenRecognition: () => {},
      embedded: true,
    }),
  );

  // 1. credential_error (unmanaged): status alert + Retry + Edit + Delete; no Refresh Models or active badges
  const credErr = extractRowActions(html, "Credential Error Profile");
  assert.ok(credErr.row.includes(translate("settings.apiManagement.profileStatus.credential_error")));
  assert.ok(credErr.actions.includes(`>${translate("common.retry")}</button>`), "credential_error row should show Retry button");
  assert.ok(credErr.actions.includes(`aria-label="${translate("common.edit")}"`), "credential_error row should show Edit button");
  assert.ok(credErr.actions.includes(`aria-label="${translate("common.delete")}"`), "credential_error row should show Delete button");
  assert.ok(!credErr.actions.includes(`aria-label="${translate("settings.apiManagement.refreshModels")}"`), "credential_error row must hide Refresh Models");
  assert.ok(!credErr.actions.includes("api-active-badge"), "credential_error row must hide active badges");

  // 2. credential_error (managed): status alert + Retry only; Edit and Delete hidden
  const managedCredErr = extractRowActions(html, "Managed Credential Error");
  assert.ok(managedCredErr.row.includes(translate("settings.apiManagement.profileStatus.credential_error")));
  assert.ok(managedCredErr.actions.includes(`>${translate("common.retry")}</button>`), "managed credential_error row should still show Retry button");
  assert.ok(!managedCredErr.actions.includes(`aria-label="${translate("common.edit")}"`), "managed credential_error row must hide Edit button");
  assert.ok(!managedCredErr.actions.includes(`aria-label="${translate("common.delete")}"`), "managed credential_error row must hide Delete button");
  assert.ok(!managedCredErr.actions.includes(`aria-label="${translate("settings.apiManagement.refreshModels")}"`), "managed credential_error row must hide Refresh Models");

  // 3. unsupported: status alert + Delete only
  const unsupported = extractRowActions(html, "Unsupported Profile");
  assert.ok(unsupported.row.includes(translate("settings.apiManagement.profileStatus.unsupported")));
  assert.ok(unsupported.actions.includes(`aria-label="${translate("common.delete")}"`), "unsupported row should keep Delete button");
  assert.ok(!unsupported.actions.includes(`>${translate("common.retry")}</button>`), "unsupported row must not show Retry button");
  assert.ok(!unsupported.actions.includes(`aria-label="${translate("common.edit")}"`), "unsupported row must not show Edit button");
  assert.ok(!unsupported.actions.includes(`aria-label="${translate("settings.apiManagement.refreshModels")}"`), "unsupported row must not show Refresh Models");
  assert.ok(!unsupported.actions.includes("api-active-badge"), "unsupported row must not show active badges");

  // 4. ready: active badges + Refresh Models + Edit + Delete; no Retry or status alert
  const ready = extractRowActions(html, "Ready Profile");
  assert.ok(!ready.row.includes(translate("settings.apiManagement.profileStatus.credential_error")));
  assert.ok(!ready.row.includes(translate("settings.apiManagement.profileStatus.unsupported")));
  assert.ok(ready.actions.includes("api-active-badge"), "ready row should show active badges");
  assert.ok(ready.actions.includes(`aria-label="${translate("settings.apiManagement.refreshModels")}"`), "ready row should show Refresh Models");
  assert.ok(ready.actions.includes(`aria-label="${translate("common.edit")}"`), "ready row should show Edit button");
  assert.ok(ready.actions.includes(`aria-label="${translate("common.delete")}"`), "ready row should show Delete button");
  assert.ok(!ready.actions.includes(`>${translate("common.retry")}</button>`), "ready row must not show Retry button");
});

test("ApiManagementSettingsSection disables row Retry button and spins RefreshCw while retryingCatalog is true", async (t) => {
  const profile = createProfile({
    id: "cred-err",
    name: "Credential Error Profile",
    status: "credential_error",
  });

  const SectionRetrying = await loadApiManagementSection(t, {
    profiles: [profile],
    retryingCatalog: true,
  });
  const htmlRetrying = renderToStaticMarkup(
    React.createElement(SectionRetrying, {
      settings: createSettings(),
      onRefreshSettings: async () => {},
      onOpenRecognition: () => {},
      embedded: true,
    }),
  );
  const retryingRow = extractRowActions(htmlRetrying, "Credential Error Profile");
  const retryButtonMatch = retryingRow.actions.match(/<button class="secondary-button"[^>]*>([\s\S]*?)<\/button>/);
  assert.ok(retryButtonMatch, "Expected Retry button markup");
  assert.ok(retryButtonMatch[0].includes("disabled=\"\""), "Retry button must be disabled while retryingCatalog is true");
  assert.ok(retryButtonMatch[1].includes("spin"), "RefreshCw icon must carry spin class while retryingCatalog is true");

  const SectionIdle = await loadApiManagementSection(t, {
    profiles: [profile],
    retryingCatalog: false,
  });
  const htmlIdle = renderToStaticMarkup(
    React.createElement(SectionIdle, {
      settings: createSettings(),
      onRefreshSettings: async () => {},
      onOpenRecognition: () => {},
      embedded: true,
    }),
  );
  const idleRow = extractRowActions(htmlIdle, "Credential Error Profile");
  const idleButtonMatch = idleRow.actions.match(/<button class="secondary-button"[^>]*>([\s\S]*?)<\/button>/);
  assert.ok(idleButtonMatch, "Expected idle Retry button markup");
  assert.ok(!idleButtonMatch[0].includes("disabled"), "Retry button must be enabled when idle");
  assert.ok(!idleButtonMatch[1].includes("spin"), "RefreshCw icon must not spin when idle");
});

test("useApiProfiles tracks retryingCatalog and prevents duplicate forced refreshes", async (t) => {
  const key = `useApiProfilesRetryTest${Math.random().toString(36).slice(2)}`;
  const states: unknown[] = [];
  const refs: Array<{ current: unknown }> = [];
  let stateIndex = 0;
  let refIndex = 0;
  let cleanups: Array<() => void> = [];

  const hooks = {
    useState<T>(initial: T | (() => T)): [T, (next: T | ((prev: T) => T)) => void] {
      const idx = stateIndex++;
      if (!(idx in states)) {
        states[idx] = typeof initial === "function" ? (initial as () => T)() : initial;
      }
      const setState = (next: T | ((prev: T) => T)) => {
        states[idx] = typeof next === "function" ? (next as (prev: T) => T)(states[idx] as T) : next;
      };
      return [states[idx] as T, setState];
    },
    useRef<T>(initial: T): { current: T } {
      const idx = refIndex++;
      if (!(idx in refs)) refs[idx] = { current: initial };
      return refs[idx] as { current: T };
    },
    useCallback<T extends (...args: never[]) => unknown>(fn: T): T {
      return fn;
    },
    useEffect(fn: () => void | (() => void)) {
      const cleanup = fn();
      if (typeof cleanup === "function") cleanups.push(cleanup);
    },
  };

  let resolveRefresh: (() => void) | undefined;
  const refreshCalls: boolean[] = [];

  Object.assign(globalThis, {
    [key]: {
      hooks,
      t: translate,
      i18n: { language: "en-US", resolvedLanguage: "en-US" },
      catalog: {
        profiles: [createProfile({ status: "credential_error" })],
        providerDefinitions: [createDefinition()],
        loading: false,
        error: null,
      },
      refreshApiProfileCatalog: (force = false) => {
        refreshCalls.push(force);
        return new Promise<void>((resolve) => {
          resolveRefresh = resolve;
        });
      },
    },
  });
  t.after(() => {
    cleanups.forEach((cleanup) => cleanup());
    Reflect.deleteProperty(globalThis, key);
  });

  const bundle = await build({
    entryPoints: [fileURLToPath(new URL("../src/settings/useApiProfiles.ts", import.meta.url))],
    bundle: true,
    write: false,
    format: "esm",
    platform: "node",
    define: { "import.meta.env.VITE_VRCS_SESSION_TOKEN": '""' },
    plugins: [{
      name: "use-api-profiles-retry-test-boundaries",
      setup(builder) {
        builder.onResolve({ filter: /^(react|react-i18next)$|\/providers\/useApiProfileCatalog$/ }, (args) => ({
          path: args.path,
          namespace: "test-boundary",
        }));
        builder.onLoad({ filter: /.*/, namespace: "test-boundary" }, (args) => {
          if (args.path === "react") {
            return {
              contents: `export const { useCallback, useEffect, useRef, useState } = globalThis.${key}.hooks; export const useSyncExternalStore = () => undefined;`,
            };
          }
          if (args.path === "react-i18next") {
            return {
              contents: `export const useTranslation = () => ({ t: globalThis.${key}.t, i18n: globalThis.${key}.i18n });`,
            };
          }
          return {
            contents: `
              export const useApiProfileCatalog = () => globalThis.${key}.catalog;
              export const refreshApiProfileCatalog = (...args) => globalThis.${key}.refreshApiProfileCatalog(...args);
            `,
          };
        });
      },
    }],
  });

  const mod = await import(
    `data:text/javascript;base64,${Buffer.from(bundle.outputFiles[0].text).toString("base64")}`
  ) as typeof import("../src/settings/useApiProfiles.ts");

  const renderHook = () => {
    stateIndex = 0;
    refIndex = 0;
    return mod.useApiProfiles(async () => {});
  };

  let api = renderHook();
  assert.equal(api.retryingCatalog, false);

  const firstRetry = api.retryCatalog();
  const duplicateRetry = api.retryCatalog();
  assert.deepEqual(refreshCalls, [true], "Duplicate retry clicks must share or ignore while in flight");

  api = renderHook();
  assert.equal(api.retryingCatalog, true, "retryingCatalog must be true while refreshApiProfileCatalog(true) is pending");

  resolveRefresh?.();
  await Promise.all([firstRetry, duplicateRetry]);

  api = renderHook();
  assert.equal(api.retryingCatalog, false, "retryingCatalog must reset to false after refresh completes");
});

test("refreshApiProfileCatalog(false) refetches cached credential_error profiles and deduplicates concurrent requests", async (t) => {
  const key = `apiProfileCatalogRefetchTest${Math.random().toString(36).slice(2)}`;
  const definition = createDefinition();
  let nextProfiles: ApiProfileView[] = [
    createProfile({ id: "p1", status: "credential_error" }),
  ];
  let apiProfilesCalls = 0;
  let providersCalls = 0;
  let deferredResolve: ((value: { profiles: ApiProfileView[] }) => void) | undefined;
  let deferNext = false;

  Object.assign(globalThis, {
    [key]: {
      react: React,
      providersApi: {
        providers: async () => {
          providersCalls += 1;
          return { providers: [definition] };
        },
        apiProfiles: () => {
          apiProfilesCalls += 1;
          if (deferNext) {
            deferNext = false;
            return new Promise<{ profiles: ApiProfileView[] }>((resolve) => {
              deferredResolve = resolve;
            });
          }
          return Promise.resolve({ profiles: nextProfiles });
        },
      },
    },
  });
  t.after(() => {
    Reflect.deleteProperty(globalThis, key);
  });

  const bundle = await build({
    entryPoints: [fileURLToPath(new URL("../src/providers/useApiProfileCatalog.ts", import.meta.url))],
    bundle: true,
    write: false,
    format: "esm",
    platform: "node",
    define: { "import.meta.env.VITE_VRCS_SESSION_TOKEN": '""' },
    plugins: [{
      name: "catalog-refetch-test-boundaries",
      setup(builder) {
        builder.onResolve({ filter: /^react$|^\.\/api$/ }, (args) => ({
          path: args.path,
          namespace: "test-boundary",
        }));
        builder.onLoad({ filter: /.*/, namespace: "test-boundary" }, (args) => {
          if (args.path === "react") {
            return {
              contents: `export const { useEffect, useSyncExternalStore } = globalThis.${key}.react;`,
            };
          }
          return {
            contents: `export const providersApi = globalThis.${key}.providersApi;`,
          };
        });
      },
    }],
  });

  const mod = await import(
    `data:text/javascript;base64,${Buffer.from(bundle.outputFiles[0].text).toString("base64")}`
  ) as typeof import("../src/providers/useApiProfileCatalog.ts");

  // 1. Initial load caches a credential_error profile
  await mod.refreshApiProfileCatalog(false);
  assert.equal(apiProfilesCalls, 1);
  assert.equal(providersCalls, 1);

  // 2. Reopening Settings (force=false) refetches because a cached profile has credential_error,
  //    and concurrent calls share one in-flight request.
  deferNext = true;
  const reqA = mod.refreshApiProfileCatalog(false);
  const reqB = mod.refreshApiProfileCatalog(false);
  assert.equal(reqA, reqB, "Concurrent non-forced refreshes must share one in-flight promise");
  assert.equal(apiProfilesCalls, 2, "Should trigger exactly one refetch for concurrent mounts");

  // Credential manager unlocked: profile is now ready
  nextProfiles = [createProfile({ id: "p1", status: "ready" })];
  deferredResolve?.({ profiles: nextProfiles });
  await reqA;

  // 3. Now that all profiles are ready and catalog.error is null, force=false skips refetching
  await mod.refreshApiProfileCatalog(false);
  assert.equal(apiProfilesCalls, 2, "Should skip refetch when all cached profiles are ready");

  // 4. Forced refresh still refetches even when ready
  nextProfiles = [createProfile({ id: "p1", status: "unsupported" })];
  await mod.refreshApiProfileCatalog(true);
  assert.equal(apiProfilesCalls, 3);

  // 5. Unsupported profiles alone do not trigger automatic refetch on force=false
  await mod.refreshApiProfileCatalog(false);
  assert.equal(apiProfilesCalls, 3, "Should not auto-refetch when only unsupported profiles exist");
});
