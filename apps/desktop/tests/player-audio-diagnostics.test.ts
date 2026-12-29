import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import test from "node:test";
import { build } from "esbuild";
import * as React from "react";
import * as ReactDom from "react-dom";
import { renderToStaticMarkup } from "react-dom/server";
import * as ReactJsxRuntime from "react/jsx-runtime";

import type { PlayerAudioSettings as PlayerAudioOptions } from "../src/capture/types.ts";
import type { PlayerAudioStatus } from "../src/core-client/types.ts";

type JsonObject = Record<string, unknown>;

type SwitchProps = {
  role?: string;
  "aria-label"?: string;
  "aria-checked"?: boolean;
  disabled?: boolean;
  onClick?: () => void;
};

const enTranslation = (JSON.parse(
  readFileSync(new URL("../src/i18n/locales/en-US.json", import.meta.url), "utf8"),
) as { translation: JsonObject }).translation;

function translate(key: string, params?: Record<string, unknown>): string {
  let current: unknown = enTranslation;
  for (const segment of key.split(".")) {
    if (!current || typeof current !== "object" || !(segment in current)) return key;
    current = (current as JsonObject)[segment];
  }
  if (typeof current !== "string") return key;
  if (!params) return current;
  return current.replace(/\{\{(\w+)\}\}/g, (_, name: string) => String(params[name] ?? ""));
}

async function bundleComponent(
  t: test.TestContext,
  entryUrl: URL,
  options: { forceDropdownMounted?: boolean } = {},
) {
  const key = `playerDiagTest${Math.random().toString(36).slice(2)}`;
  const capturedSwitches: SwitchProps[] = [];
  const reactBridge = {
    ...React,
    useLayoutEffect: React.useEffect,
    useSyncExternalStore: <T,>(
      subscribe: (onStoreChange: () => void) => () => void,
      getSnapshot: () => T,
      getServerSnapshot?: () => T,
    ) => React.useSyncExternalStore(subscribe, getSnapshot, getServerSnapshot ?? getSnapshot),
  };
  const jsxBridge = {
    Fragment: ReactJsxRuntime.Fragment,
    jsx(type: unknown, props: Record<string, unknown>, itemKey?: unknown) {
      if (type === "button" && props?.role === "switch") {
        capturedSwitches.push(props as SwitchProps);
      }
      return ReactJsxRuntime.jsx(type as never, props, itemKey as never);
    },
    jsxs(type: unknown, props: Record<string, unknown>, itemKey?: unknown) {
      if (type === "button" && props?.role === "switch") {
        capturedSwitches.push(props as SwitchProps);
      }
      return ReactJsxRuntime.jsxs(type as never, props, itemKey as never);
    },
  };

  Object.assign(globalThis, {
    [key]: {
      react: reactBridge,
      reactDom: ReactDom,
      jsxRuntime: jsxBridge,
      t: translate,
    },
  });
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
    define: { "import.meta.env.VITE_VRCS_SESSION_TOKEN": '""' },
    plugins: [{
      name: "player-diag-test-boundaries",
      setup(builder) {
        builder.onResolve(
          { filter: /^(react|react\/jsx-runtime|react-dom|react-i18next|lucide-react|@tauri-apps\/api\/core)$/ },
          (args) => ({ path: args.path, namespace: "test-boundary" }),
        );
        if (options.forceDropdownMounted) {
          builder.onResolve({ filter: /use-dropdown-menu-motion$/ }, (args) => ({
            path: args.path,
            namespace: "test-motion",
          }));
          builder.onLoad({ filter: /.*/, namespace: "test-motion" }, () => ({
            contents: `export function useDropdownMenuMotion() { return { menuRef: { current: null }, mounted: true }; }`,
            loader: "js",
          }));
        }
        builder.onLoad({ filter: /.*/, namespace: "test-boundary" }, (args) => {
          if (args.path === "react") {
            return {
              contents: `
                const r = globalThis.${key}.react;
                export const {
                  Fragment, StrictMode, createContext, createElement, forwardRef, memo,
                  useCallback, useContext, useEffect, useId, useLayoutEffect, useMemo, useReducer, useRef, useState, useSyncExternalStore,
                } = r;
                export default r;
              `,
              loader: "js",
            };
          }
          if (args.path === "react/jsx-runtime") {
            return {
              contents: `export const { Fragment, jsx, jsxs } = globalThis.${key}.jsxRuntime;`,
              loader: "js",
            };
          }
          if (args.path === "react-dom") {
            return {
              contents: `export const { createPortal, flushSync } = globalThis.${key}.reactDom;`,
              loader: "js",
            };
          }
          if (args.path === "react-i18next") {
            return {
              contents: `export function useTranslation() { return { t: globalThis.${key}.t, i18n: { resolvedLanguage: "en-US" } }; }`,
              loader: "js",
            };
          }
          if (args.path === "lucide-react") {
            return {
              contents: `
                const icon = () => null;
                export const AlertTriangle = icon;
                export const ArrowRight = icon;
                export const Check = icon;
                export const ChevronDown = icon;
                export const ChevronRight = icon;
                export const ChevronUp = icon;
                export const CircleHelp = icon;
                export const FlaskConical = icon;
                export const Info = icon;
                export const LoaderCircle = icon;
                export const MemoryStick = icon;
                export const MessageSquare = icon;
                export const MessageSquareOff = icon;
                export const Plus = icon;
                export const RefreshCw = icon;
                export const Search = icon;
                export const ShieldAlert = icon;
                export const SlidersHorizontal = icon;
                export const TriangleAlert = icon;
                export const UsersRound = icon;
                export const Volume2 = icon;
                export const VolumeX = icon;
                export const X = icon;
              `,
              loader: "js",
            };
          }
          if (args.path === "@tauri-apps/api/core") {
            return {
              contents: `export const isTauri = () => false; export const invoke = async () => undefined;`,
              loader: "js",
            };
          }
          return null;
        });
      },
    }],
  });

  const code = bundle.outputFiles[0].text;
  const mod = await import(`data:text/javascript;base64,${Buffer.from(code).toString("base64")}`);
  return { mod, capturedSwitches };
}

test("PlayerHistoryControls renders positionOutboundMissing outside collapsed Rules even when displayedRadius is 0", async (t) => {
  const { mod } = await bundleComponent(
    t,
    new URL("../src/subtitles/components/PlayerHistoryControls.tsx", import.meta.url),
    { forceDropdownMounted: true },
  );
  const { PlayerHistoryControls } = mod;

  const missingOutboundStatus: PlayerAudioStatus = {
    phase: "streaming",
    captured_packets: 120,
    captured_inbound_packets: 120,
    captured_outbound_packets: 0,
    decrypted_packets: 115,
    decrypted_inbound_packets: 115,
    decrypted_outbound_packets: 0,
    pcm_frames: 40,
    active_players: 1,
    dropped_frames: 0,
    decode_errors: 0,
    detail: null,
    proximity: {
      enabled: false,
      local_position: false,
      tracked_players: 1,
      excluded_packets: 0,
      unknown_packets: 0,
      view_enabled: false,
      local_view: false,
      in_view_players: 0,
    },
    players: [],
  };

  const htmlMissing = renderToStaticMarkup(React.createElement(PlayerHistoryControls, {
    subtitles: [],
    status: missingOutboundStatus,
    enabled: true,
    proximity: { enabled: false, radius_m: 0 },
    defaultLanguages: ["en"],
    preferences: { hiddenTracks: [], hiddenSourceLanguages: null },
    onPreferences: () => {},
  }));

  const noticeText = translate("live.players.positionOutboundMissing");
  assert.ok(htmlMissing.includes(noticeText), "missing-outbound notice renders when displayedRadius is 0");
  const detailsCloseIndex = htmlMissing.indexOf("</details>");
  const noticeIndex = htmlMissing.indexOf(noticeText);
  assert.ok(detailsCloseIndex !== -1 && noticeIndex > detailsCloseIndex, "notice is rendered outside the collapsed Rules <details> accordion");
  assert.ok(!htmlMissing.includes("<details open"), "Rules accordion stays collapsed by default");

  const healthyStatus: PlayerAudioStatus = {
    ...missingOutboundStatus,
    captured_outbound_packets: 42,
    decrypted_outbound_packets: 42,
  };
  const htmlHealthy = renderToStaticMarkup(React.createElement(PlayerHistoryControls, {
    subtitles: [],
    status: healthyStatus,
    enabled: true,
    proximity: { enabled: false, radius_m: 0 },
    defaultLanguages: ["en"],
    preferences: { hiddenTracks: [], hiddenSourceLanguages: null },
    onPreferences: () => {},
  }));
  assert.ok(!htmlHealthy.includes(noticeText), "missing-outbound notice hides once decrypted_outbound_packets > 0");
});

test("PlayerAudioSettings renders Enhanced Capture Mode toggle and directional packet counters", async (t) => {
  const { mod, capturedSwitches } = await bundleComponent(
    t,
    new URL("../src/settings/sections/PlayerAudioSettings.tsx", import.meta.url),
  );
  const { PlayerAudioSettings, DEFAULT_PLAYER_AUDIO } = mod;

  assert.equal(DEFAULT_PLAYER_AUDIO.enhanced_capture_mode, false);

  const patches: Array<Partial<PlayerAudioOptions>> = [];
  const streamingStatus: PlayerAudioStatus = {
    phase: "streaming",
    captured_packets: 210,
    captured_inbound_packets: 180,
    captured_outbound_packets: 30,
    decrypted_packets: 205,
    decrypted_inbound_packets: 175,
    decrypted_outbound_packets: 30,
    pcm_frames: 60,
    active_players: 2,
    dropped_frames: 0,
    decode_errors: 0,
    detail: null,
  };

  const html = renderToStaticMarkup(React.createElement(PlayerAudioSettings, {
    value: { ...DEFAULT_PLAYER_AUDIO, enabled: true },
    status: streamingStatus,
    disabled: false,
    onChange: (patch: Partial<PlayerAudioOptions>) => patches.push(patch),
  }));

  const toggleTitle = translate("settings.audio.players.enhancedCaptureMode");
  assert.ok(html.includes(toggleTitle), "renders Enhanced capture mode toggle label");
  assert.ok(
    html.includes(`<span class="settings-toggle-copy"><strong>${toggleTitle}</strong></span>`),
    "renders Enhanced capture mode toggle without explanatory description text",
  );
  assert.ok(html.includes("Captured: 180 in / 30 out"), "renders captured directional packet counters");
  assert.ok(html.includes("Decrypted: 175 in / 30 out"), "renders decrypted directional packet counters");
  const masterToggleLabel = translate("settings.capture.networkEnable");
  const masterToggleIndex = html.indexOf(`aria-label="${masterToggleLabel}"`);
  const statusIndex = html.indexOf("player-audio-status");
  const formGridIndex = html.indexOf('class="form-grid"');
  const enhancedToggleIndex = html.indexOf(`aria-label="${toggleTitle}"`);
  assert.ok(
    masterToggleIndex !== -1 && statusIndex > masterToggleIndex && formGridIndex > statusIndex && enhancedToggleIndex > formGridIndex,
    "renders network capture status indicator directly below the master toggle and above the settings grid",
  );

  const enhancedSwitch = capturedSwitches.find((sw) => sw["aria-label"] === toggleTitle);
  assert.ok(enhancedSwitch, "Enhanced capture mode switch is rendered");
  assert.equal(enhancedSwitch["aria-checked"], false);
  assert.equal(enhancedSwitch.disabled, false);
  enhancedSwitch.onClick?.();
  assert.deepEqual(patches, [{ enhanced_capture_mode: true }]);

  const npcapHtml = renderToStaticMarkup(React.createElement(PlayerAudioSettings, {
    value: { ...DEFAULT_PLAYER_AUDIO, enabled: true, enhanced_capture_mode: true },
    status: { ...streamingStatus, capture_backend: "npcap", capture_backend_note: null },
    disabled: false,
    onChange: () => {},
  }));
  assert.ok(
    npcapHtml.includes(translate("settings.audio.players.captureBackendNpcap")),
    "renders Npcap read-only active backend status",
  );

  const fallbackHtml = renderToStaticMarkup(React.createElement(PlayerAudioSettings, {
    value: { ...DEFAULT_PLAYER_AUDIO, enabled: true, enhanced_capture_mode: true },
    status: {
      ...streamingStatus,
      capture_backend: "sio_rcvall_fallback",
      capture_backend_note: "Npcap (wpcap.dll) is not installed",
    },
    disabled: false,
    onChange: () => {},
  }));
  assert.ok(
    fallbackHtml.includes(translate("settings.audio.players.captureBackendFallback")),
    "renders actionable SIO_RCVALL fallback guidance",
  );
  assert.ok(
    fallbackHtml.includes("Npcap (wpcap.dll) is not installed"),
    "renders concise fallback reason",
  );
});

test("all four locales provide Enhanced Capture Mode keys and updated outbound guidance", () => {
  for (const locale of ["en-US", "zh-CN", "zh-Hant", "ja-JP"]) {
    const json = JSON.parse(
      readFileSync(new URL(`../src/i18n/locales/${locale}.json`, import.meta.url), "utf8"),
    ) as { translation: { live: { players: Record<string, string> }; settings: { audio: { players: Record<string, string> } } } };
    const players = json.translation.settings.audio.players;
    const livePlayers = json.translation.live.players;

    assert.ok(players.enhancedCaptureMode, `${locale}: enhancedCaptureMode present`);
    assert.equal(players.enhancedCaptureModeDescription, undefined, `${locale}: enhancedCaptureModeDescription removed`);
    assert.ok(players.captureBackendNpcap, `${locale}: captureBackendNpcap present`);
    assert.ok(players.captureBackendFallback, `${locale}: captureBackendFallback present`);
    assert.ok(players.captureBackendFallbackReason?.includes("{{reason}}"), `${locale}: captureBackendFallbackReason has {{reason}}`);
    assert.ok(players.packetCountersCaptured?.includes("{{inbound}}") && players.packetCountersCaptured?.includes("{{outbound}}"), `${locale}: packetCountersCaptured has placeholders`);
    assert.ok(players.packetCountersDecrypted?.includes("{{inbound}}") && players.packetCountersDecrypted?.includes("{{outbound}}"), `${locale}: packetCountersDecrypted has placeholders`);
    assert.ok(!livePlayers.positionOutboundMissing.includes("TUN"), `${locale}: positionOutboundMissing does not assume TUN mode`);
    assert.ok(!players.outboundMissingHint.includes("TUN"), `${locale}: outboundMissingHint does not assume TUN mode`);
    assert.ok(!players.waitingTrafficHint.includes("TUN"), `${locale}: waitingTrafficHint does not assume TUN mode`);
  }
});
