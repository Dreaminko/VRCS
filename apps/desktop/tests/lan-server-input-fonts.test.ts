import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

const baseCss = readFileSync(new URL("../src/styles/base.css", import.meta.url), "utf8");
const systemApiCss = readFileSync(new URL("../src/styles/settings/system-api.css", import.meta.url), "utf8");
const apiCss = readFileSync(new URL("../src/styles/settings/api.css", import.meta.url), "utf8");
const apiCloudFieldsCss = readFileSync(new URL("../src/styles/settings/api-cloud-fields.css", import.meta.url), "utf8");
const lanServerCard = readFileSync(new URL("../src/settings/system/LanServerSettingsCard.tsx", import.meta.url), "utf8");
const serverTokenSection = readFileSync(new URL("../src/settings/system/ServerTokenSection.tsx", import.meta.url), "utf8");
const apiProfileEditor = readFileSync(new URL("../src/settings/api/ApiProfileEditor.tsx", import.meta.url), "utf8");

test("base.css defines named monospace faces without generic monospace and tracks active UI font per locale", () => {
  const monoFaces = baseCss.match(/--font-mono-faces:\s*([^;]+);/)?.[1];
  assert.ok(monoFaces, "--font-mono-faces should be defined");
  assert.doesNotMatch(monoFaces, /\bmonospace\b/);
  assert.match(baseCss, /--font-mono:\s*var\(--font-mono-faces\),\s*monospace;/);
  assert.match(baseCss, /--font-ui-active:\s*var\(--font-ui\);/);

  assert.match(baseCss, /:lang\(zh-CN\)[\s\S]*?--font-ui-active:\s*var\(--font-ui-zh-hans\);/);
  assert.match(baseCss, /:lang\(zh-Hant\)[\s\S]*?--font-ui-active:\s*var\(--font-ui-zh-hant\);/);
  assert.match(baseCss, /:lang\(ja\)[\s\S]*?--font-ui-active:\s*var\(--font-ui-ja\);/);
  assert.match(baseCss, /:lang\(ko\)[\s\S]*?--font-ui-active:\s*var\(--font-ui-ko\);/);
});

test("system-api.css separates UI placeholder typography from monospace input values", () => {
  assert.match(
    systemApiCss,
    /\.external-api-address-grid input,\s*\.external-api-token-input input\s*\{[\s\S]*?font:\s*inherit;[\s\S]*?font-size:\s*var\(--settings-text-label\);[\s\S]*?line-height:\s*var\(--settings-leading-label\);/,
  );
  assert.match(
    systemApiCss,
    /\.external-api-address-grid input:not\(:placeholder-shown\),\s*\.external-api-token-input input:not\(:placeholder-shown\)\s*\{[\s\S]*?font-family:\s*var\(--font-mono-faces\),\s*var\(--font-ui-active\);[\s\S]*?font-variant-numeric:\s*tabular-nums;/,
  );
  assert.match(
    systemApiCss,
    /\.external-api-address-grid input::placeholder,\s*\.external-api-token-input input::placeholder\s*\{[\s\S]*?color:\s*var\(--text-quiet\);[\s\S]*?font-family:\s*inherit;[\s\S]*?letter-spacing:\s*normal;/,
  );
});

test("api.css scopes mono and PIN input rules so system-api.css cannot override them and placeholders stay unspaced UI text", () => {
  assert.match(
    apiCss,
    /\.cloud-text-field input\.api-profile-mono-input:not\(:placeholder-shown\)\s*\{[\s\S]*?font-family:\s*var\(--font-mono-faces\),\s*var\(--font-ui-active\);[\s\S]*?font-variant-numeric:\s*tabular-nums;/,
  );
  assert.match(
    apiCss,
    /\.external-api-token-input input\.api-lan-pin-input:not\(:placeholder-shown\)\s*\{[\s\S]*?font-family:\s*var\(--font-mono-faces\),\s*var\(--font-ui-active\);[\s\S]*?font-size:\s*16px;[\s\S]*?font-weight:\s*600;[\s\S]*?letter-spacing:\s*0\.22em;/,
  );
  assert.doesNotMatch(apiCss, /(^|\n)\.api-lan-pin-input\s*\{/);
  assert.doesNotMatch(apiCss, /(^|\n)\.api-profile-mono-input\s*\{/);
});

test("api-cloud-fields.css unifies placeholder typography for cloud text inputs", () => {
  assert.match(
    apiCloudFieldsCss,
    /\.cloud-text-field input::placeholder,\s*\.cloud-text-field textarea::placeholder\s*\{[\s\S]*?color:\s*var\(--text-quiet\);[\s\S]*?font:\s*inherit;[\s\S]*?opacity:\s*1;/,
  );
});

test("LAN input components apply mono class and spellCheck/autoComplete attributes", () => {
  assert.match(apiProfileEditor, /className=\{draft\.provider === "vrcs_lan" \? "api-profile-mono-input" : undefined\}/);
  assert.match(lanServerCard, /defaultValue=\{effective\.host\}\s+spellCheck=\{false\}/);
  assert.match(lanServerCard, /inputAutoComplete="off"\s+inputSpellCheck=\{false\}/);
  assert.match(serverTokenSection, /value=\{tokenInput\}\s+autoComplete=\{inputAutoComplete\}\s+spellCheck=\{inputSpellCheck\}/);
});
