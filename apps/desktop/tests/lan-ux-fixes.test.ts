import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { createInstance } from "i18next";

import { apiProfileDraftErrors, createApiProfileDraft } from "../src/providers/api-profile-draft.ts";
import type { ProviderDefinition } from "../src/providers/types.ts";

const LOCALES = ["en-US", "ja-JP", "zh-CN", "zh-Hant"] as const;

function loadLocale(locale: string): Record<string, unknown> {
  return JSON.parse(
    readFileSync(new URL(`../src/i18n/locales/${locale}.json`, import.meta.url), "utf8"),
  ) as Record<string, unknown>;
}

const VRCS_LAN_DEFINITION: ProviderDefinition = {
  id: "vrcs_lan",
  display_name: "VRCS LAN Server",
  category: "local_service",
  support_levels: { asr: "native", translation: "native" },
  capabilities: {
    supports_streaming: false,
    supports_model_listing: true,
    requires_api_key: true,
    is_local: true,
    supports_context: true,
    supports_translation: true,
    supports_asr: true,
    supports_text_generation: true,
    supports_image_understanding: false,
    supports_custom_translation_language: true,
    supported_languages: [],
  },
  default_enabled_capabilities: ["speech_to_text", "text_translation", "text_generation"],
  services: [
    {
      id: "lan_asr",
      display_name: "LAN ASR",
      capabilities: ["speech_to_text"],
      adapter: "vrcs_lan",
      recognition_transport: "segmented_upload",
      partial_results: false,
      models: [],
      model_listing: true,
      supports_context: true,
    },
    {
      id: "lan_llm",
      display_name: "LAN LLM",
      capabilities: ["text_translation", "text_generation"],
      adapter: "vrcs_lan",
      recognition_transport: null,
      partial_results: false,
      models: [],
      model_listing: true,
      supports_context: true,
    },
  ],
  connection: {
    base_url: { mode: "editable", default: "https://192.168.1.10:8769" },
    auth_modes: ["bearer"],
    default_auth_mode: "bearer",
    default_timeout_ms: 15000,
    fields: [
      {
        id: "tls_cert_sha256",
        type: "text",
        label_key: "settings.apiManagement.tlsCertFingerprint",
        required: true,
      },
    ],
  },
};

test("LAN fingerprint validation resolves localized labels and messages across all four locales", async () => {
  const i18n = createInstance();
  await i18n.init({
    resources: Object.fromEntries(LOCALES.map((locale) => [
      locale,
      { translation: loadLocale(locale).translation as Record<string, unknown> },
    ])),
    lng: "en-US",
    fallbackLng: "en-US",
    interpolation: { escapeValue: false },
  });

  const emptyDraft = createApiProfileDraft([VRCS_LAN_DEFINITION], "vrcs_lan");
  const emptyErrors = apiProfileDraftErrors(emptyDraft, VRCS_LAN_DEFINITION, false, false);
  assert.equal(emptyErrors.tls_cert_sha256, "required");

  const invalidDraft = {
    ...emptyDraft,
    fields: { ...emptyDraft.fields, tls_cert_sha256: "not-a-valid-sha256" },
  };
  const invalidErrors = apiProfileDraftErrors(invalidDraft, VRCS_LAN_DEFINITION, false, false);
  assert.equal(invalidErrors.tls_cert_sha256, "invalidFingerprint");

  for (const locale of LOCALES) {
    await i18n.changeLanguage(locale);
    const field = VRCS_LAN_DEFINITION.connection.fields[0];
    const resolvedFieldLabel = i18n.t(
      field.label_key ?? `settings.apiManagement.connectionFields.${field.id}`,
      { defaultValue: field.label ?? field.id },
    );
    const fallbackFieldLabel = i18n.t("settings.apiManagement.connectionFields.tls_cert_sha256", {
      defaultValue: "tls_cert_sha256",
    });

    assert.ok(resolvedFieldLabel.trim() && !resolvedFieldLabel.includes("tls_cert_sha256"), `${locale}: resolved label`);
    assert.equal(fallbackFieldLabel, resolvedFieldLabel, `${locale}: connectionFields.tls_cert_sha256 matches label_key`);

    const requiredMessage = i18n.t("settings.apiManagement.validation.required", {
      field: resolvedFieldLabel,
    });
    assert.ok(requiredMessage.includes(resolvedFieldLabel), `${locale}: required message includes localized field`);
    assert.doesNotMatch(requiredMessage, /tls_cert_sha256/);

    const invalidMessage = i18n.t("settings.apiManagement.validation.invalidFingerprint", {
      field: resolvedFieldLabel,
    });
    assert.ok(invalidMessage.trim(), `${locale}: invalidFingerprint message non-empty`);
    assert.notEqual(invalidMessage, "settings.apiManagement.validation.invalidFingerprint");
    assert.doesNotMatch(invalidMessage, /tls_cert_sha256/);

    for (const key of [
      "settings.apiManagement.lanScanFailed",
      "settings.system.lanServer.defaultNodeName",
      "settings.system.lanServer.tokenConfiguredEnabled",
      "settings.system.lanServer.pairingCodeCopiedWithoutToken",
      "settings.system.lanServer.pinCancelFailed",
      "settings.system.lanServer.copyFailed",
    ]) {
      const text = i18n.t(key);
      assert.ok(text.trim() && text !== key, `${locale}: ${key} must be translated`);
    }
  }
});

test("affected LAN components do not contain hardcoded English 'LAN Server' labels", () => {
  for (const relPath of [
    "../src/settings/system/LanServerSettingsCard.tsx",
    "../src/settings/api/ApiProfileEditor.tsx",
    "../src/settings/sections/ApiManagementSettingsSection.tsx",
  ]) {
    const source = readFileSync(new URL(relPath, import.meta.url), "utf8");
    assert.doesNotMatch(source, /"LAN Server"/, `${relPath} should not hardcode "LAN Server"`);
  }
});
