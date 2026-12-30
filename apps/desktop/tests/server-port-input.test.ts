import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

import {
  parseServerPort,
  sanitizeServerPortInput,
} from "../src/settings/system/useServerPortInput.ts";

const systemApiCss = readFileSync(new URL("../src/styles/settings/system-api.css", import.meta.url), "utf8");
const mcpCard = readFileSync(new URL("../src/settings/system/McpSettingsCard.tsx", import.meta.url), "utf8");
const externalApiCard = readFileSync(new URL("../src/settings/system/ExternalApiSettingsCard.tsx", import.meta.url), "utf8");
const lanServerCard = readFileSync(new URL("../src/settings/system/LanServerSettingsCard.tsx", import.meta.url), "utf8");
const lanDisplayCard = readFileSync(new URL("../src/settings/system/LanDisplaySettingsCard.tsx", import.meta.url), "utf8");

test("sanitizeServerPortInput strips non-digits and clamps to 5 characters", () => {
  assert.equal(sanitizeServerPortInput("8768"), "8768");
  assert.equal(sanitizeServerPortInput("8768abc"), "8768");
  assert.equal(sanitizeServerPortInput("8768.5"), "87685");
  assert.equal(sanitizeServerPortInput("+8767"), "8767");
  assert.equal(sanitizeServerPortInput("-8767"), "8767");
  assert.equal(sanitizeServerPortInput("0x223F"), "0223");
  assert.equal(sanitizeServerPortInput("1e3"), "13");
  assert.equal(sanitizeServerPortInput("123456789"), "12345");
  assert.equal(sanitizeServerPortInput("abc-+.x"), "");
});

test("parseServerPort enforces strict integer range 1..65535 and normalizes leading zeros", () => {
  assert.equal(parseServerPort("1"), 1);
  assert.equal(parseServerPort("65535"), 65535);
  assert.equal(parseServerPort("08768"), 8768);
  assert.equal(parseServerPort("00001"), 1);
  assert.equal(parseServerPort(" 8768 "), 8768);

  for (const invalid of [
    "",
    "   ",
    "0",
    "00000",
    "65536",
    "70000",
    "1e3",
    "0x223F",
    "+8767",
    "-8767",
    "8768abc",
    "8768.5",
  ]) {
    assert.equal(parseServerPort(invalid), null, `expected ${JSON.stringify(invalid)} to be rejected`);
  }
});

test("system-api.css does not duplicate custom <small> alert styling inside .external-api-address-row", () => {
  assert.doesNotMatch(
    systemApiCss,
    /\.external-api-address-row > small(\[role="alert"\]|\.error)/,
  );
});

test("all four Connections server cards adopt useServerPortInput and shared InlineAlert", () => {
  for (const [name, source] of [
    ["McpSettingsCard.tsx", mcpCard],
    ["ExternalApiSettingsCard.tsx", externalApiCard],
    ["LanServerSettingsCard.tsx", lanServerCard],
    ["LanDisplaySettingsCard.tsx", lanDisplayCard],
  ] as const) {
    assert.match(source, /import \{ useServerPortInput \} from "\.\/useServerPortInput";/, `${name} imports useServerPortInput`);
    assert.match(source, /import \{ InlineAlert \} from "\.\.\/\.\.\/shared\/ui\/InlineAlert";/, `${name} imports InlineAlert`);
    assert.match(source, /<input \{\.\.\.portInput\.inputProps\} \/>/, `${name} spreads portInput.inputProps`);
    assert.doesNotMatch(source, /replace\(\/\\D\/g,\s*""\)\.slice\(0,\s*5\)/, `${name} should not duplicate digit filtering`);
    assert.doesNotMatch(source, /Number\.parseInt\(/, `${name} should not use Number.parseInt for ports`);
    assert.doesNotMatch(source, /<small className="error" role="alert">/, `${name} should not render bare <small> validation alerts`);
    assert.match(
      source,
      /\{hostError && \(\s*<InlineAlert tone="error" compact>\s*\{hostError\}\s*<\/InlineAlert>\s*\)\}\s*\{portInput\.portError && \(\s*<InlineAlert tone="error" compact>\s*\{portInput\.portError\}\s*<\/InlineAlert>\s*\)\}/,
      `${name} renders host and port validation alerts via shared InlineAlert directly below .external-api-address-grid`,
    );
  }
});
