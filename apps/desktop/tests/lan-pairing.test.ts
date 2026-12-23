import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import test from "node:test";
import { build } from "esbuild";
import { createInstance } from "i18next";

import type { DiscoveredLanServer, LanPairClaimResult, LanPairRequestResult } from "../src/integrations/types.ts";
import type { ApiCapability } from "../src/providers/types.ts";
import {
  capabilitiesFromLanCaps,
  mapLanPinClaimError,
  mapLanPinRequestError,
  normalizeLanFingerprint,
  sanitizeLanPinDigits,
} from "../src/settings/api/lan-pairing-helpers.ts";
import type { LanPairingApi, useLanServerPairing as UseLanServerPairingFn } from "../src/settings/api/useLanServerPairing.ts";

const LOCALES = ["en-US", "ja-JP", "zh-CN", "zh-Hant"] as const;

function loadLocale(locale: string): Record<string, unknown> {
  return JSON.parse(
    readFileSync(new URL(`../src/i18n/locales/${locale}.json`, import.meta.url), "utf8"),
  ) as Record<string, unknown>;
}

function deferred<T>() {
  let resolve!: (value: T | PromiseLike<T>) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

const SAMPLE_SERVER: DiscoveredLanServer = {
  name: "Living Room GPU",
  host: "192.168.1.20",
  port: 8769,
  base_url: "https://192.168.1.20:8769",
  tls_cert_sha256: "a".repeat(64),
  caps: ["asr", "plamo"],
};

async function mountUseLanServerPairing(api: LanPairingApi, t: (key: string) => string) {
  const runtimeKey = `__lanHookRuntime_${Math.random().toString(36).slice(2)}`;
  const bundle = await build({
    entryPoints: [fileURLToPath(new URL("../src/settings/api/useLanServerPairing.ts", import.meta.url))],
    bundle: true,
    write: false,
    format: "esm",
    platform: "node",
    define: { "import.meta.env.VITE_VRCS_SESSION_TOKEN": '""' },
    plugins: [{
      name: "lan-pairing-hook-test-stubs",
      setup(builder) {
        builder.onResolve({ filter: /^(react|react-i18next)$/ }, (args) => ({
          path: args.path,
          namespace: "stub-pkg",
        }));
        builder.onLoad({ filter: /.*/, namespace: "stub-pkg" }, (args) => {
          if (args.path === "react") {
            return {
              contents: `
                let cursor = 0;
                const slots = [];
                const cleanups = new Map();
                globalThis[${JSON.stringify(runtimeKey)}] = {
                  resetRender() { cursor = 0; },
                  unmount() {
                    for (const fn of cleanups.values()) fn();
                    cleanups.clear();
                  },
                };
                export function useState(initial) {
                  const idx = cursor++;
                  if (!(idx in slots)) {
                    slots[idx] = typeof initial === "function" ? initial() : initial;
                  }
                  const setState = (next) => {
                    slots[idx] = typeof next === "function" ? next(slots[idx]) : next;
                  };
                  return [slots[idx], setState];
                }
                export function useRef(initial) {
                  const idx = cursor++;
                  if (!(idx in slots)) {
                    slots[idx] = { current: initial };
                  }
                  return slots[idx];
                }
                export function useCallback(fn) {
                  return fn;
                }
                export function useEffect(fn, deps) {
                  const idx = cursor++;
                  const prev = slots[idx];
                  const changed = !prev || !deps || deps.length !== prev.deps?.length || deps.some((d, i) => !Object.is(d, prev.deps[i]));
                  if (changed) {
                    const prevCleanup = cleanups.get(idx);
                    if (prevCleanup) {
                      prevCleanup();
                      cleanups.delete(idx);
                    }
                    const cleanup = fn();
                    slots[idx] = { deps };
                    if (typeof cleanup === "function") cleanups.set(idx, cleanup);
                  }
                }
              `,
            };
          }
          return {
            contents: `
              export const useTranslation = () => ({ t: (k) => globalThis[${JSON.stringify(runtimeKey + "_t")}](k) });
            `,
          };
        });
      },
    }],
  });

  (globalThis as Record<string, unknown>)[runtimeKey + "_t"] = t;
  const mod = await import(
    `data:text/javascript;base64,${Buffer.from(bundle.outputFiles[0]!.text).toString("base64")}`
  ) as { useLanServerPairing: typeof UseLanServerPairingFn };

  const runtime = (globalThis as Record<string, unknown>)[runtimeKey] as {
    resetRender: () => void;
    unmount: () => void;
  };

  const render = () => {
    runtime.resetRender();
    return mod.useLanServerPairing({ api });
  };
  const unmount = () => {
    runtime.unmount();
    delete (globalThis as Record<string, unknown>)[runtimeKey];
    delete (globalThis as Record<string, unknown>)[runtimeKey + "_t"];
  };
  return { render, unmount };
}

test("normalizeLanFingerprint strips separators, lowercases, and handles nullish inputs", () => {
  assert.equal(normalizeLanFingerprint("AA:BB-CC dd\tEE"), "aabbccddee");
  assert.equal(normalizeLanFingerprint(""), "");
  assert.equal(normalizeLanFingerprint(null), "");
  assert.equal(normalizeLanFingerprint(undefined), "");
});

test("capabilitiesFromLanCaps maps server caps against fallback and preserves fallback when none match", () => {
  const allFallback: ApiCapability[] = [
    "speech_to_text",
    "text_translation",
    "text_generation",
    "image_understanding",
  ];

  assert.deepEqual(capabilitiesFromLanCaps(["asr"], allFallback), ["speech_to_text"]);
  assert.deepEqual(capabilitiesFromLanCaps(["  ASR ", "PLAMO"], allFallback), [
    "speech_to_text",
    "text_translation",
  ]);
  assert.deepEqual(capabilitiesFromLanCaps(["llama"], allFallback), [
    "text_translation",
    "text_generation",
    "image_understanding",
  ]);
  assert.deepEqual(
    capabilitiesFromLanCaps(["llama"], ["speech_to_text", "text_translation"]),
    ["text_translation"],
  );
  assert.deepEqual(capabilitiesFromLanCaps(["unknown"], allFallback), allFallback);
  assert.deepEqual(capabilitiesFromLanCaps([], allFallback), allFallback);
});

test("sanitizeLanPinDigits removes non-digits and truncates to 6 digits", () => {
  assert.equal(sanitizeLanPinDigits("12-34 56"), "123456");
  assert.equal(sanitizeLanPinDigits("a1b2c3d4e5f6g7"), "123456");
  assert.equal(sanitizeLanPinDigits("987"), "987");
  assert.equal(sanitizeLanPinDigits("abc"), "");
});

test("mapLanPinRequestError and mapLanPinClaimError cover all error branches and detail rules across all locales", async () => {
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

  const t = (key: string) => i18n.t(key);

  for (const locale of LOCALES) {
    await i18n.changeLanguage(locale);

    // PIN request: unsupported
    assert.deepEqual(
      mapLanPinRequestError({ code: "lan_pair.request_unsupported", detail: "ignored" }, t),
      { unsupported: true, message: "" },
    );

    // PIN request: all 3 error codes
    const rateLimited = mapLanPinRequestError({ code: "lan_pair.rate_limited", detail: "retry later" }, t);
    assert.equal(rateLimited.unsupported, false);
    assert.equal(rateLimited.message, t("settings.apiManagement.lanPinErrors.rate_limited"));
    assert.ok(!rateLimited.message.includes("retry later"), `${locale}: rate_limited must not append detail`);

    const reqUnreachable = mapLanPinRequestError({ code: "lan_pair.unreachable", detail: "  connection refused  " }, t);
    assert.equal(reqUnreachable.unsupported, false);
    assert.equal(reqUnreachable.message, `${t("settings.apiManagement.lanPinErrors.unreachable")} (connection refused)`);

    const reqUnreachableNoDetail = mapLanPinRequestError({ code: "lan_pair.unreachable", detail: "   " }, t);
    assert.equal(reqUnreachableNoDetail.message, t("settings.apiManagement.lanPinErrors.unreachable"));

    const reqFailed = mapLanPinRequestError({ code: "lan_pair.other", detail: "  boom " }, t);
    assert.equal(reqFailed.unsupported, false);
    assert.equal(reqFailed.message, `${t("settings.apiManagement.lanPinErrors.failed")} (boom)`);

    const reqNullErr = mapLanPinRequestError(null, t);
    assert.equal(reqNullErr.message, t("settings.apiManagement.lanPinErrors.failed"));

    // PIN claim: all 6 error codes
    const noDetailCodes = [
      ["lan_pair.wrong_pin", "wrong_pin"],
      ["lan_pair.not_active", "not_active"],
      ["lan_pair.too_many_attempts", "too_many_attempts"],
      ["lan_pair.invalid_pin", "invalid_pin"],
    ] as const;

    for (const [code, key] of noDetailCodes) {
      const msg = mapLanPinClaimError({ code, detail: "should-not-appear" }, t);
      const expected = t(`settings.apiManagement.lanPinErrors.${key}`);
      assert.ok(expected.trim() && expected !== `settings.apiManagement.lanPinErrors.${key}`, `${locale}: ${key}`);
      assert.equal(msg, expected, `${locale}: ${code}`);
      assert.ok(!msg.includes("should-not-appear"), `${locale}: ${code} must not append detail`);
    }

    const claimUnreachable = mapLanPinClaimError({ code: "lan_pair.unreachable", detail: "  timeout  " }, t);
    assert.equal(claimUnreachable, `${t("settings.apiManagement.lanPinErrors.unreachable")} (timeout)`);

    const claimUnreachableBlank = mapLanPinClaimError({ code: "lan_pair.unreachable", detail: "   " }, t);
    assert.equal(claimUnreachableBlank, t("settings.apiManagement.lanPinErrors.unreachable"));

    const claimFailed = mapLanPinClaimError({ code: "unexpected_code", detail: "  server 500 " }, t);
    assert.equal(claimFailed, `${t("settings.apiManagement.lanPinErrors.failed")} (server 500)`);

    const claimFallback = mapLanPinClaimError(new Error("network"), t);
    assert.equal(claimFallback, t("settings.apiManagement.lanPinErrors.failed"));
  }
});

test("useLanServerPairing clears stale discovered servers on scan failure and ignores superseded scans", async () => {
  const scan1 = deferred<DiscoveredLanServer[]>();
  const scan2 = deferred<DiscoveredLanServer[]>();
  let callIndex = 0;

  const api: LanPairingApi = {
    discoverLanServers: () => (++callIndex === 1 ? scan1.promise : scan2.promise),
    requestLanServerPairPin: async () => ({ expires_in_seconds: 120, node_name: "n", api_version: 1 }),
    pairLanServerWithPin: async () => ({ token: "tok", node_name: "n", api_version: 1 }),
  };

  const harness = await mountUseLanServerPairing(api, (k) => k);
  try {
    let hook = harness.render();
    const p1 = hook.scanLanServers();
    hook = harness.render();
    assert.equal(hook.scanningLan, true);

    // Start a second scan before the first finishes -> scan1 becomes stale
    const p2 = hook.scanLanServers();
    scan2.resolve([SAMPLE_SERVER]);
    await p2;
    hook = harness.render();
    assert.deepEqual(hook.discoveredLan, [SAMPLE_SERVER]);
    assert.equal(hook.scanLanDone, true);
    assert.equal(hook.scanningLan, false);

    // Late rejection from stale scan1 must be ignored
    scan1.reject(new Error("stale failure"));
    await p1;
    hook = harness.render();
    assert.deepEqual(hook.discoveredLan, [SAMPLE_SERVER]);
    assert.equal(hook.scanLanDone, true);
    assert.equal(hook.scanLanError, "");

    // Next scan fails -> must clear stale discoveredLan and reset scanLanDone
    const scan3 = deferred<DiscoveredLanServer[]>();
    api.discoverLanServers = () => scan3.promise;
    const p3 = hook.scanLanServers();
    scan3.reject(new Error("mdns down"));
    await p3;
    hook = harness.render();
    assert.deepEqual(hook.discoveredLan, []);
    assert.equal(hook.scanLanDone, false);
    assert.equal(hook.scanLanError, "settings.apiManagement.lanScanFailed");
    assert.equal(hook.scanningLan, false);
  } finally {
    harness.unmount();
  }
});

test("useLanServerPairing guards requestServerPin and pairWithPin against cancelPinPairing, resetPairingState, and unmount", async () => {
  const pinReq1 = deferred<LanPairRequestResult>();
  const pair1 = deferred<LanPairClaimResult>();
  const pair2 = deferred<LanPairClaimResult>();
  let pairCalls = 0;

  const api: LanPairingApi = {
    discoverLanServers: async () => [SAMPLE_SERVER],
    requestLanServerPairPin: () => pinReq1.promise,
    pairLanServerWithPin: () => (++pairCalls === 1 ? pair1.promise : pair2.promise),
  };

  const harness = await mountUseLanServerPairing(api, (k) => k);
  try {
    let hook = harness.render();

    // 1. Cancel during in-flight PIN request -> stale resolve ignored
    const reqPromise = hook.requestServerPin(SAMPLE_SERVER);
    hook = harness.render();
    assert.equal(hook.pinRequestState, "requesting");
    hook.cancelPinPairing();
    pinReq1.resolve({ expires_in_seconds: 120, node_name: "Living Room GPU", api_version: 1 });
    await reqPromise;
    hook = harness.render();
    assert.equal(hook.pinRequestState, "idle");

    // 2. Cancel during in-flight pairWithPin -> stale resolve does NOT call onPaired or mutate state
    hook.updatePinInput("654321");
    hook = harness.render();
    let onPairedCalls = 0;
    const pairPromise1 = hook.pairWithPin(SAMPLE_SERVER, async () => {
      onPairedCalls += 1;
      return { notice: "should-not-set" };
    });
    hook = harness.render();
    assert.equal(hook.pinBusy, true);

    hook.cancelPinPairing();
    hook = harness.render();
    assert.equal(hook.pinBusy, false);
    assert.equal(hook.pinInput, "");

    pair1.resolve({ token: "stale-token", node_name: "Living Room GPU", api_version: 1 });
    const res1 = await pairPromise1;
    assert.equal(res1, null);
    assert.equal(onPairedCalls, 0);
    hook = harness.render();
    assert.equal(hook.pinPairedNotice, "");
    assert.equal(hook.pinError, "");

    // 3. Unmount during in-flight pairWithPin -> stale rejection is ignored
    hook.updatePinInput("111222");
    hook = harness.render();
    const pairPromise2 = hook.pairWithPin(SAMPLE_SERVER, () => {
      onPairedCalls += 1;
    });
    harness.unmount();
    pair2.reject({ code: "lan_pair.wrong_pin" });
    const res2 = await pairPromise2;
    assert.equal(res2, null);
    assert.equal(onPairedCalls, 0);
  } finally {
    harness.unmount();
  }
});

test("LAN pairing consumers delegate all API calls to useLanServerPairing and avoid hardcoded 'LAN Server'", () => {
  for (const relPath of [
    "../src/settings/sections/ApiManagementSettingsSection.tsx",
    "../src/settings/api/ApiProfileEditor.tsx",
  ]) {
    const source = readFileSync(new URL(relPath, import.meta.url), "utf8");
    assert.doesNotMatch(source, /\bdiscoverLanServers\b/, `${relPath} must not call discoverLanServers directly`);
    assert.doesNotMatch(source, /\brequestLanServerPairPin\b/, `${relPath} must not call requestLanServerPairPin directly`);
    assert.doesNotMatch(source, /\bpairLanServerWithPin\b/, `${relPath} must not call pairLanServerWithPin directly`);
    assert.doesNotMatch(source, /lan_pair\./, `${relPath} must not duplicate lan_pair.* error mapping`);
  }

  for (const relPath of [
    "../src/settings/api/lan-pairing-helpers.ts",
    "../src/settings/api/useLanServerPairing.ts",
    "../src/settings/api/LanPinPairingPanel.tsx",
  ]) {
    const source = readFileSync(new URL(relPath, import.meta.url), "utf8");
    assert.doesNotMatch(source, /"LAN Server"/, `${relPath} must not hardcode "LAN Server"`);
  }
});
