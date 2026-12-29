import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { existsSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import test from "node:test";
import { build } from "esbuild";

const testDirectory = dirname(fileURLToPath(import.meta.url));
const browser = [
  process.env.VRCS_BROWSER_PATH,
  "/usr/bin/google-chrome-stable",
  "/usr/bin/google-chrome",
  "/usr/bin/chromium",
  "/usr/bin/chromium-browser",
  ...[process.env.PROGRAMFILES, process.env["PROGRAMFILES(X86)"], process.env.LOCALAPPDATA]
    .filter(Boolean).flatMap((root) => [
      join(root, "Google/Chrome/Application/chrome.exe"),
      join(root, "Microsoft/Edge/Application/msedge.exe"),
    ]),
].filter(Boolean).find(existsSync);

for (const [width, systemReduced] of [[1200, false], [380, false], [1200, true]]) {
  test(`connection settings dynamically sink disabled features with grace period and scroll follow at ${width}px (reduced: ${systemReduced})`, {
    timeout: 45000,
    skip: !browser && "No installed Chrome or Edge executable was found.",
  }, async () => {
    const bundle = await build({
      stdin: {
        resolveDir: join(testDirectory, ".."),
        loader: "tsx",
        contents: `
          import React, { useState } from 'react';
          import { createRoot } from 'react-dom/client';
          import { flushSync } from 'react-dom';
          import i18next from 'i18next';
          import { initReactI18next } from 'react-i18next';
          import en from './src/i18n/locales/en-US.json';
          import { ConnectionSettingsSection } from './src/settings/sections/ConnectionSettingsSection';
          import { DEFAULT_FEATURE_SETTINGS } from './src/settings/feature-availability';
          import { initializeMotionPreference } from './src/shared/app-motion';
          import './src/styles.css';
          import './src/styles/app-shell.css';

          await i18next.use(initReactI18next).init({
            lng: 'en-US',
            resources: { 'en-US': { translation: en.translation } },
          });

          window.fetch = async (url) => {
            const target = String(url);
            if (target.includes('token')) {
              return new Response(JSON.stringify({
                configured: true,
                stored_configured: false,
                environment_override: false,
                storage_available: true,
                reason_code: null,
                source: 'credential_manager',
              }), { status: 200 });
            }
            if (target.includes('pair-pin')) {
              return new Response(JSON.stringify({ active: false, pin: null, expires_in_seconds: 0 }), { status: 200 });
            }
            return new Response(JSON.stringify({ state: 'disabled' }), { status: 200 });
          };

          const stopMotion = initializeMotionPreference();

          const initialSettings = {
            schema_version: 54,
            features: { ...DEFAULT_FEATURE_SETTINGS },
            server: { host: '127.0.0.1', port: 8766 },
            audio: {
              sample_rate: 16000,
              output: { mode: 'system', device_id: null, device_key: null, trigger_threshold_dbfs: -45 },
              microphone: { mode: 'default', device_id: null, device_key: null, trigger_threshold_dbfs: -45 },
            },
            osc: {
              enabled: false,
              port: 9000,
              mute_sync_enabled: true,
              preserve_original_text: true,
              translation_strategy: 'preferred_only',
              inbound: { enabled: false, port: 9000, intercept_chatbox_input: true, forward_unmatched: true },
            },
            unitext: {
              enabled: false,
              port: 9000,
              tier: 'auto',
              include_microphone: true,
              include_speaker: false,
              mute_sync_enabled: true,
              preserve_original_text: true,
              interval_ms: 120,
              clear_after_seconds: 0,
            },
            anki: {
              enabled: false,
              port: 8765,
              deck: 'Default',
              model: 'Basic',
              front_field: 'Front',
              back_field: 'Back',
            },
            vrcx: {
              enabled: true,
              port: 22500,
              include_in_llm_context: true,
              include_in_asr_context: false,
            },
            external_api: {
              enabled: false,
              host: '127.0.0.1',
              port: 8767,
              require_token: true,
            },
            mcp: {
              enabled: false,
              host: '127.0.0.1',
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
            lan_server: {
              enabled: true,
              host: '0.0.0.0',
              port: 8769,
              node_name: '',
              mdns_enabled: true,
              allow_private_networks_only: true,
              exports: { asr_qwen: true, translation_plamo: true, llm_llama: true },
            },
          };

          const noopAsync = async () => {};
          const noop = () => {};

          function Harness() {
            const [draft, setDraft] = useState(initialSettings);
            return (
              <div className="app-scroll-region app-scroll-region-settings" style={{ height: '520px', overflowY: 'auto' }}>
                <div className="settings-surface">
                  <ConnectionSettingsSection
                    draft={draft}
                    features={draft.features}
                    health={null}
                    saveState="saved"
                    applySettings={(update) => setDraft((current) => update(current))}
                    onTest={noopAsync}
                    anki={{
                      status: null,
                      busy: false,
                      message: '',
                      portText: String(draft.anki.port),
                      portError: '',
                      deckNames: [],
                      modelOptions: [],
                      frontFieldOptions: [],
                      backFieldOptions: [],
                      onLoadStatus: noopAsync,
                      onSetPortText: noop,
                      onCommitPort: noop,
                      onUpdate: (key, value) => setDraft((current) => ({
                        ...current,
                        anki: { ...current.anki, [key]: value },
                      })),
                    }}
                  />
                </div>
              </div>
            );
          }

          const root = createRoot(document.getElementById('root'));
          flushSync(() => root.render(<Harness />));

          const check = (condition, message) => { if (!condition) throw new Error(message); };
          const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
          const wait = async (predicate, timeoutMs = 3000) => {
            const start = performance.now();
            while (performance.now() - start < timeoutMs) {
              if (predicate()) return;
              await sleep(25);
            }
            throw new Error('Timed out waiting for: ' + predicate.toString());
          };
          const order = () => [...document.querySelectorAll('.connections-feature-item')].map((el) => el.dataset.featureOrderId);
          const itemEl = (id) => document.querySelector('.connections-feature-item[data-feature-order-id="' + id + '"]');
          const switchFor = (id) => itemEl(id).querySelector('.connections-feature-heading [role="switch"]');
          const clickSwitch = (id) => {
            const btn = switchFor(id);
            btn.focus();
            btn.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true }));
            flushSync(() => btn.click());
          };

          try {
            await sleep(40);

            // 1. First render is already partitioned: enabled on top, disabled on bottom, canonical within each group, without divider or graying.
            check(
              JSON.stringify(order()) === JSON.stringify(['vrcx', 'lan_server', 'osc', 'osc_inbound', 'unitext', 'anki', 'external_api', 'mcp', 'lan_display']),
              'Initial render partitions enabled cards above disabled cards in canonical order: ' + JSON.stringify(order()),
            );
            check(!document.querySelector('.settings-disabled-divider'), 'No disabled divider is rendered');
            const enabledBg = getComputedStyle(itemEl('vrcx').querySelector('.connections-settings-group')).backgroundColor;
            const disabledBg = getComputedStyle(itemEl('osc').querySelector('.connections-settings-group')).backgroundColor;
            check(enabledBg === disabledBg, 'Disabled cards keep the same card surface without graying out');

            // 1b. Collapsing enabled cards folds their body without changing order or disabling them, and bulk collapse/expand works.
            const bulkBtn = () => document.querySelector('.connections-bulk-collapse-button');
            check(bulkBtn()?.textContent?.includes('Collapse all'), 'Bulk collapse button appears when 2+ cards are enabled');
            const vrcxCollapse = itemEl('vrcx').querySelector('.connections-collapse-button');
            check(vrcxCollapse?.getAttribute('aria-expanded') === 'true', 'Enabled VRCX starts expanded');
            check(!itemEl('osc').querySelector('.connections-collapse-button'), 'Disabled OSC has no collapse button');
            flushSync(() => vrcxCollapse.click());
            await wait(() => {
              for (const anim of document.getAnimations()) {
                if (anim.effect.getTiming().iterations !== Infinity) anim.finish();
              }
              return !itemEl('vrcx').querySelector('.settings-disclosure');
            });
            check(vrcxCollapse.getAttribute('aria-expanded') === 'false', 'VRCX folds smoothly on collapse click');
            check(switchFor('vrcx').getAttribute('aria-checked') === 'true', 'Collapsing VRCX keeps it enabled');
            check(order()[0] === 'vrcx', 'Collapsing an enabled card keeps it at the top');
            check(JSON.parse(localStorage.getItem('vrcs.connectionsCollapsedCards') || '[]').includes('vrcx'), 'Collapsed state persists in localStorage');

            // Clicking Collapse all folds remaining enabled cards too and switches label to Expand all.
            flushSync(() => bulkBtn().click());
            await wait(() => {
              for (const anim of document.getAnimations()) {
                if (anim.effect.getTiming().iterations !== Infinity) anim.finish();
              }
              return !itemEl('lan_server').querySelector('.settings-disclosure');
            });
            check(bulkBtn()?.textContent?.includes('Expand all'), 'Bulk button switches to Expand all when all enabled cards are collapsed');

            // Clicking Expand all restores both cards.
            flushSync(() => bulkBtn().click());
            await wait(() => {
              for (const anim of document.getAnimations()) {
                if (anim.effect.getTiming().iterations !== Infinity) anim.finish();
              }
              return Boolean(itemEl('vrcx').querySelector('.external-api-token-input input'));
            });
            check(bulkBtn()?.textContent?.includes('Collapse all'), 'Bulk button switches back to Collapse all');

            // 2. Grace period undo: disabling VRCX and re-enabling within grace keeps it at top without moving.
            const vrcxNode = itemEl('vrcx');
            clickSwitch('vrcx');
            check(order()[0] === 'vrcx', 'VRCX stays in place immediately after disabling (grace period)');
            await sleep(160);
            check(order()[0] === 'vrcx', 'VRCX stays in place during grace period');
            clickSwitch('vrcx');
            await sleep(650);
            check(order()[0] === 'vrcx', 'Re-enabling during grace period cancels sinking');
            check(itemEl('vrcx') === vrcxNode, 'VRCX DOM node is preserved');

            // 3. Preserve local React component state across sink -> promote round trip.
            await wait(() => itemEl('vrcx').querySelector('.external-api-token-input input'));
            const tokenInput = itemEl('vrcx').querySelector('.external-api-token-input input');
            const nativeSetter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
            nativeSetter.call(tokenInput, 'draft-secret-token');
            tokenInput.dispatchEvent(new Event('input', { bubbles: true }));
            check(tokenInput.value === 'draft-secret-token', 'Token input holds local unsaved draft');

            // 4. Disable VRCX and let grace period expire -> sinks smoothly to canonical disabled slot (after anki).
            clickSwitch('vrcx');
            check(order()[0] === 'vrcx', 'VRCX remains in place before grace period ends');
            await wait(() => order()[0] === 'lan_server');
            check(
              JSON.stringify(order()) === JSON.stringify(['lan_server', 'osc', 'osc_inbound', 'unitext', 'anki', 'vrcx', 'external_api', 'mcp', 'lan_display']),
              'VRCX sinks to its canonical slot in the disabled section: ' + JSON.stringify(order()),
            );
            check(itemEl('vrcx') === vrcxNode, 'VRCX component was not unmounted when sinking');
            if (${systemReduced}) {
              check(itemEl('vrcx').getAnimations().length === 0, 'Reduced motion skips FLIP animations');
            } else {
              check(itemEl('vrcx').getAnimations().length > 0, 'Sinking card runs a FLIP animation');
              for (const anim of document.getAnimations()) {
                if (anim.effect.getTiming().iterations !== Infinity) anim.finish();
              }
              await sleep(20);
            }

            // 5. Validation failure on enable (osc_inbound port 9000 conflicts with osc port 9000) keeps card in disabled zone.
            clickSwitch('osc_inbound');
            await sleep(40);
            check(
              JSON.stringify(order()) === JSON.stringify(['lan_server', 'osc', 'osc_inbound', 'unitext', 'anki', 'vrcx', 'external_api', 'mcp', 'lan_display']),
              'Validation failure does not falsely promote osc_inbound',
            );

            // 6. Scroll down to VRCX at bottom, then enable it (Plan A: immediate promote + focus retained + scroll follow + clean disclosure).
            const scroller = document.querySelector('.app-scroll-region-settings');
            scroller.scrollTop = scroller.scrollHeight;
            await sleep(30);
            const scrollBeforePromote = scroller.scrollTop;
            check(scrollBeforePromote > 80, 'Scroll container moved down before enabling bottom card: ' + scrollBeforePromote);

            clickSwitch('vrcx');
            check(
              JSON.stringify(order()) === JSON.stringify(['vrcx', 'lan_server', 'osc', 'osc_inbound', 'unitext', 'anki', 'external_api', 'mcp', 'lan_display']),
              'Enabling VRCX immediately promotes it to its canonical slot in enabled section: ' + JSON.stringify(order()),
            );
            check(document.activeElement === switchFor('vrcx'), 'Keyboard focus stays on the VRCX switch after promotion');
            check(itemEl('vrcx') === vrcxNode, 'VRCX DOM node stays mounted on promotion');

            // Finish all animations and wait for smooth scroll to settle.
            await wait(() => {
              for (const anim of document.getAnimations()) {
                if (anim.effect.getTiming().iterations !== Infinity) anim.finish();
              }
              const disclosure = itemEl('vrcx').querySelector(':scope > section > .settings-disclosure');
              return Boolean(disclosure && getComputedStyle(disclosure).overflow === 'visible');
            });
            const restoredInput = itemEl('vrcx').querySelector('.external-api-token-input input');
            check(restoredInput?.value === 'draft-secret-token', 'Local React state inside VRCX survived disable->enable round trip');

            const scrollerRect = scroller.getBoundingClientRect();
            await wait(() => {
              const vrcxRect = itemEl('vrcx').getBoundingClientRect();
              return scroller.scrollTop < scrollBeforePromote
                && vrcxRect.top >= scrollerRect.top - 2
                && vrcxRect.top <= scrollerRect.bottom - 60;
            });
            const vrcxRect = itemEl('vrcx').getBoundingClientRect();
            check(
              vrcxRect.top >= scrollerRect.top - 2 && vrcxRect.top <= scrollerRect.bottom - 60,
              'Scroll container followed newly enabled VRCX into view (top=' + vrcxRect.top + ', scrollerTop=' + scrollerRect.top + ')',
            );

            // 7. Disable all remaining enabled cards -> full canonical order is restored.
            clickSwitch('vrcx');
            clickSwitch('lan_server');
            await wait(() => JSON.stringify(order()) === JSON.stringify(['osc', 'osc_inbound', 'unitext', 'anki', 'vrcx', 'external_api', 'mcp', 'lan_server', 'lan_display']));
            check(
              JSON.stringify(order()) === JSON.stringify(['osc', 'osc_inbound', 'unitext', 'anki', 'vrcx', 'external_api', 'mcp', 'lan_server', 'lan_display']),
              'Disabling all cards restores full canonical order: ' + JSON.stringify(order()),
            );

            check(document.documentElement.scrollWidth <= innerWidth + 1, 'Connections page fits viewport without horizontal overflow');

            stopMotion();
            root.unmount();
            document.getElementById('result').textContent = 'PASS';
          } catch (error) {
            document.getElementById('result').textContent = 'FAIL: ' + (error?.stack || error?.message || String(error));
          }
          parent.postMessage(document.getElementById('result').textContent, '*');
        `,
      },
      plugins: [{
        name: "locale-fixture",
        setup(pluginBuild) {
          pluginBuild.onResolve({ filter: /i18n\/catalog$/ }, () => ({ path: "locale-catalog", namespace: "fixture" }));
          pluginBuild.onLoad({ filter: /.*/, namespace: "fixture" }, () => ({
            resolveDir: join(testDirectory, ".."),
            contents: 'import en from "./src/i18n/locales/en-US.json"; export const localeCatalog = [en]; export const supportedUiLocales = ["en-US"]; export const localeResources = { "en-US": { translation: en.translation } };',
          }));
        },
      }],
      bundle: true,
      write: false,
      outfile: "settings-feature-order-test.js",
      format: "esm",
      platform: "browser",
      jsx: "automatic",
      define: { "import.meta.env.VITE_VRCS_SESSION_TOKEN": '""' },
    });

    const directory = mkdtempSync(join(testDirectory, ".settings-feature-order-browser-"));
    try {
      const javascript = bundle.outputFiles.find((file) => file.path.endsWith(".js")).text;
      const stylesheet = bundle.outputFiles.find((file) => file.path.endsWith(".css")).text;
      const errorCapture = '<script>const reportError = message => parent.postMessage("FAIL: " + message, "*"); window.addEventListener("error", event => reportError(event.message)); window.addEventListener("unhandledrejection", event => reportError(String(event.reason)));</script>';
      writeFileSync(
        join(directory, "content.html"),
        "<style>" + stylesheet + '</style><div id="root"></div><pre id="result">PENDING</pre>'
          + errorCapture + '<script type="module">' + javascript.replace(/<\/script/gi, "<\\/script") + "</script>",
      );
      const html = join(directory, "test.html");
      writeFileSync(
        html,
        '<body style="margin:0"><iframe src="content.html" style="border:0;width:' + width
          + 'px;height:900px"></iframe><pre id="result">PENDING</pre><script>window.addEventListener("message", event => document.getElementById("result").textContent = event.data);</script></body>',
      );
      const browserProcess = spawn(browser, [
        "--headless=new",
        ...(process.platform === "win32" ? [] : ["--no-sandbox"]),
        "--remote-debugging-port=0",
        "--disable-gpu",
        "--no-first-run",
        "--disable-background-networking",
        "--disable-extensions",
        "--window-size=" + Math.max(500, width) + ",900",
        ...(systemReduced ? ["--force-prefers-reduced-motion=reduce"] : []),
        "--user-data-dir=" + join(directory, "profile"),
        pathToFileURL(html).href,
      ], { timeout: 30000 });
      let socket;
      try {
        const endpoint = await new Promise((resolve, reject) => {
          let stderr = "";
          browserProcess.once("error", reject);
          browserProcess.once("exit", (code) => reject(new Error("Browser exited: " + code + " " + stderr)));
          browserProcess.stderr.on("data", (chunk) => {
            stderr += chunk;
            const match = stderr.match(/DevTools listening on (ws:\/\/[^\s]+)/);
            if (match) resolve(match[1]);
          });
        });
        socket = new WebSocket(endpoint);
        await new Promise((resolve, reject) => {
          socket.addEventListener("open", resolve, { once: true });
          socket.addEventListener("error", reject, { once: true });
        });
        let id = 0;
        const pending = new Map();
        socket.addEventListener("close", () => {
          for (const request of pending.values()) request.reject(new Error("Browser connection closed"));
          pending.clear();
        });
        socket.addEventListener("message", (event) => {
          const response = JSON.parse(event.data);
          const request = pending.get(response.id);
          if (request) {
            pending.delete(response.id);
            response.error ? request.reject(response.error) : request.resolve(response.result);
          }
        });
        const send = (method, params = {}, sessionId) => new Promise((resolve, reject) => {
          const requestId = ++id;
          pending.set(requestId, { resolve, reject });
          socket.send(JSON.stringify({ id: requestId, method, params, sessionId }));
        });
        const { targetInfos } = await send("Target.getTargets");
        const page = targetInfos.find((target) => target.type === "page");
        const { sessionId } = await send("Target.attachToTarget", { targetId: page.targetId, flatten: true });
        let report;
        for (let i = 0; i < 150; i++) {
          const response = await send(
            "Runtime.evaluate",
            { expression: 'document.getElementById("result")?.textContent', returnByValue: true },
            sessionId,
          );
          report = response.result?.value;
          if (report && report !== "PENDING") break;
          await new Promise((resolve) => setTimeout(resolve, 100));
        }
        assert.equal(report, "PASS");
        await send("Browser.close").catch(() => {});
      } finally {
        socket?.close();
        if (browserProcess.exitCode === null) {
          browserProcess.kill();
          await new Promise((resolve) => (browserProcess.exitCode !== null ? resolve() : browserProcess.once("exit", resolve)));
        }
      }
    } finally {
      try {
        rmSync(directory, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
      } catch {
        // Ignore residual browser profile lock races on teardown.
      }
    }
  });
}
