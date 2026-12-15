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

function createProfile(): ApiProfileView {
  return {
    id: "multi-cap",
    name: "Multi Capability Provider",
    provider: "openai",
    provider_display_name: "OpenAI",
    enabled_capabilities: ALL_CAPABILITIES,
    active: false,
    translation_active: false,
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

async function loadApiManagementSection(t: test.TestContext) {
  const key = `apiCapabilityPillsTest${Math.random().toString(36).slice(2)}`;
  const profile = createProfile();
  const definition = createDefinition();

  Object.assign(globalThis, {
    [key]: {
      react: React,
      reactDom: ReactDom,
      jsxRuntime: ReactJsxRuntime,
      t: translate,
      i18n: { language: "en-US", resolvedLanguage: "en-US" },
      useApiProfiles: () => ({
        profiles: [profile],
        providerDefinitions: [definition],
        loading: false,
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
      name: "api-capability-pills-test-boundaries",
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

test("API profile heading renders pure-icon circular capability capsules with tooltips and accessible labels", async (t) => {
  const ApiManagementSettingsSection = await loadApiManagementSection(t);
  const settings = {
    asr: {
      backend: "",
      speaker_languages: [],
      microphone_languages: [],
      managed_qwen: { package_id: "", device: "auto" },
      active_profile_id: null,
      service_settings: {},
    },
    translation: {
      mode: "disabled",
      microphone_targets: [],
      speaker_targets: [],
    },
  } as unknown as Settings;

  const html = renderToStaticMarkup(
    React.createElement(ApiManagementSettingsSection, {
      settings,
      onRefreshSettings: async () => {},
      onOpenRecognition: () => {},
      embedded: true,
    }),
  );

  const groupMatch = html.match(
    /<span class="api-profile-heading"><strong>Multi Capability Provider<\/strong><span class="api-profile-capability-pills" aria-label="Enabled capabilities">((?:<span class="api-capability-pill"[^>]*>[\s\S]*?<\/span>)+)<\/span><\/span>/,
  );
  assert.ok(groupMatch, "Expected .api-profile-capability-pills container inside .api-profile-heading");

  const pillMatches = [...groupMatch[1].matchAll(/<span class="api-capability-pill"([^>]*)>([\s\S]*?)<\/span>/g)];
  assert.equal(pillMatches.length, ALL_CAPABILITIES.length);

  const svgMarkups = new Set<string>();

  for (const [index, capability] of ALL_CAPABILITIES.entries()) {
    const [, attrs, inner] = pillMatches[index];
    const expectedLabel = translate(`settings.apiManagement.capabilities.${capability}`);

    assert.ok(attrs.includes(`data-capability="${capability}"`), `Pill should carry data-capability=${capability}`);
    assert.ok(attrs.includes('role="img"'), `Pill ${capability} should expose role="img"`);
    assert.ok(attrs.includes(`aria-label="${expectedLabel}"`), `Pill ${capability} should expose aria-label`);
    assert.ok(attrs.includes(`data-tooltip="${expectedLabel}"`), `Pill ${capability} should expose data-tooltip`);
    assert.ok(!/\stitle=/.test(attrs), `Pill ${capability} must use data-tooltip instead of native title`);

    assert.match(inner, /^<svg[^>]*aria-hidden="true"[^>]*>[\s\S]*<\/svg>$/, `Pill ${capability} must contain only an aria-hidden SVG icon`);
    svgMarkups.add(inner);
  }

  assert.equal(svgMarkups.size, ALL_CAPABILITIES.length, "Each capability must render a distinct semantic icon");
});

test("api.css styles .api-capability-pill as a circular icon capsule", () => {
  const css = readFileSync(new URL("../src/styles/settings/api.css", import.meta.url), "utf8");
  const ruleMatch = css.match(/\.api-capability-pill\s*\{([^}]*)\}/);
  assert.ok(ruleMatch, "Expected .api-capability-pill CSS rule");

  const body = ruleMatch[1];
  assert.match(body, /\bwidth:\s*22px;/);
  assert.match(body, /\bheight:\s*22px;/);
  assert.match(body, /\bborder-radius:\s*var\(--radius-pill\);/);
  assert.match(body, /\bpadding:\s*0;/);
});
