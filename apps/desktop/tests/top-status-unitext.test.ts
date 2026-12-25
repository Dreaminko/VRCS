import assert from "node:assert/strict";
import { fileURLToPath } from "node:url";
import test from "node:test";
import { build } from "esbuild";

import type { Health } from "../src/core-client/types.ts";
import type { Settings } from "../src/settings/types.ts";

type VrchatSendStatusFn = (
  health: Health | null,
  settings: Settings | null,
  t: (key: string) => string,
) => { label: string; tone: "" | "muted" | "error" };

async function loadVrchatSendStatus(): Promise<VrchatSendStatusFn> {
  const bundle = await build({
    entryPoints: [fileURLToPath(new URL("../src/subtitles/components/TopStatus.tsx", import.meta.url))],
    bundle: true,
    write: false,
    format: "esm",
    platform: "node",
    jsx: "automatic",
    plugins: [{
      name: "top-status-unit-stubs",
      setup(pluginBuild) {
        pluginBuild.onResolve({ filter: /^(react|react\/jsx-runtime|lucide-react|react-i18next)$/ }, (args) => ({
          path: args.path,
          namespace: "stub",
        }));
        pluginBuild.onLoad({ filter: /.*/, namespace: "stub" }, (args) => {
          if (args.path === "react") {
            return { contents: "export const useState = (v) => [typeof v === 'function' ? v() : v, () => {}]; export const useRef = (v) => ({ current: v }); export const useEffect = () => {}; export const useLayoutEffect = () => {};" };
          }
          if (args.path === "react/jsx-runtime") {
            return { contents: "export const Fragment = Symbol('Fragment'); export const jsx = () => null; export const jsxs = () => null;" };
          }
          if (args.path === "lucide-react") {
            return { contents: "export const Activity = () => null;" };
          }
          return { contents: "export const useTranslation = () => ({ t: (key) => key });" };
        });
      },
    }],
  });

  const code = bundle.outputFiles[0]?.text ?? "";
  const mod = await import(`data:text/javascript;base64,${Buffer.from(code, "utf8").toString("base64")}`) as {
    vrchatSendStatus: VrchatSendStatusFn;
  };
  return mod.vrchatSendStatus;
}

const t = (key: string) => key;

test("vrchatSendStatus returns disabled when OSC is off and features.unitext is false despite stale health.unitext", async () => {
  const vrchatSendStatus = await loadVrchatSendStatus();
  const settings = {
    features: { unitext: false },
    osc: { enabled: false },
    unitext: { enabled: true },
  } as unknown as Settings;

  assert.deepEqual(vrchatSendStatus(null, settings, t), {
    label: "status.vrchatSendDisabled",
    tone: "muted",
  });

  for (const unitext of [
    null,
    { status: "ready" },
    { status: "error" },
    { status: "discovering" },
    { status: "not_detected" },
    { status: "disabled" },
  ]) {
    const health = { osc: null, unitext } as unknown as Health;
    assert.deepEqual(vrchatSendStatus(health, settings, t), {
      label: "status.vrchatSendDisabled",
      tone: "muted",
    });
  }
});

test("vrchatSendStatus reflects only OSC when OSC is on and features.unitext is false despite stale health.unitext", async () => {
  const vrchatSendStatus = await loadVrchatSendStatus();
  const settings = {
    features: { unitext: false },
    osc: { enabled: true },
    unitext: { enabled: true },
  } as unknown as Settings;

  assert.deepEqual(
    vrchatSendStatus({
      osc: { status: "ready", send_gate: "open" },
      unitext: { status: "error" },
    } as unknown as Health, settings, t),
    { label: "status.sendReady", tone: "" },
  );

  assert.deepEqual(
    vrchatSendStatus({
      osc: null,
      unitext: { status: "ready" },
    } as unknown as Health, settings, t),
    { label: "status.vrchatSendChecking", tone: "muted" },
  );

  assert.deepEqual(
    vrchatSendStatus({
      osc: { status: "ready", send_gate: "blocked_vrchat_muted" },
      unitext: { status: "ready" },
    } as unknown as Health, settings, t),
    { label: "status.pausedVrchatMuted", tone: "muted" },
  );
});

test("vrchatSendStatus still reports UniText health when features.unitext and unitext.enabled are true", async () => {
  const vrchatSendStatus = await loadVrchatSendStatus();
  const settings = {
    features: { unitext: true },
    osc: { enabled: false },
    unitext: { enabled: true },
  } as unknown as Settings;

  assert.deepEqual(
    vrchatSendStatus({ osc: null, unitext: { status: "ready" } } as unknown as Health, settings, t),
    { label: "status.sendReady", tone: "" },
  );

  assert.deepEqual(
    vrchatSendStatus({ osc: null, unitext: { status: "error" } } as unknown as Health, settings, t),
    { label: "status.vrchatSendError", tone: "error" },
  );
});
