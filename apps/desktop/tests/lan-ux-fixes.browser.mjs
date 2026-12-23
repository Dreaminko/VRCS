import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { existsSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { readFile } from "node:fs/promises";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import test from "node:test";
import { build } from "esbuild";

const testDirectory = dirname(fileURLToPath(import.meta.url));
const desktopDir = join(testDirectory, "..");

const browser = [
  "/usr/bin/google-chrome",
  "/usr/bin/chromium",
  "/usr/bin/chromium-browser",
  ...[process.env.PROGRAMFILES, process.env["PROGRAMFILES(X86)"], process.env.LOCALAPPDATA]
    .filter(Boolean)
    .flatMap((root) => [
      join(root, "Google/Chrome/Application/chrome.exe"),
      join(root, "Microsoft/Edge/Application/msedge.exe"),
    ]),
].find(existsSync);

const screenshotDir = process.env.LAN_UX_SCREENSHOT_DIR || "";

async function runCdp(wsUrl, actions) {
  const ws = new WebSocket(wsUrl);
  await new Promise((resolve, reject) => {
    ws.addEventListener("open", resolve, { once: true });
    ws.addEventListener("error", reject, { once: true });
  });
  let id = 0;
  const pending = new Map();
  const exceptions = [];
  ws.addEventListener("message", (event) => {
    const msg = JSON.parse(event.data);
    if (msg.method === "Runtime.exceptionThrown") {
      exceptions.push(msg.params.exceptionDetails?.exception?.description || msg.params.exceptionDetails?.text || "unknown");
    }
    if (msg.id && pending.has(msg.id)) {
      const { resolve, reject } = pending.get(msg.id);
      pending.delete(msg.id);
      if (msg.error) reject(new Error(msg.error.message));
      else resolve(msg.result);
    }
  });
  const send = (method, params = {}) => new Promise((resolve, reject) => {
    const reqId = ++id;
    pending.set(reqId, { resolve, reject });
    ws.send(JSON.stringify({ id: reqId, method, params }));
  });
  try {
    return await actions(send, exceptions);
  } finally {
    ws.close();
  }
}

test("LAN settings card, API profile editor, and API management section handle validation, errors, token deletion, and PIN pairing races", {
  timeout: 45000,
  skip: !browser && "Chrome or Edge is required",
}, async () => {
  const stubPlugin = {
    name: "stub-vite-imports",
    setup(b) {
      b.onResolve({ filter: /\?raw$/ }, (args) => ({
        path: join(args.resolveDir, args.path.replace(/\?raw$/, "")),
        namespace: "raw-file",
      }));
      b.onLoad({ filter: /.*/, namespace: "raw-file" }, async (args) => ({
        contents: await readFile(args.path, "utf8"),
        loader: "text",
      }));
      b.onLoad({ filter: /i18n\/catalog\.ts$/ }, async (args) => {
        let source = await readFile(args.path, "utf8");
        source = source.replace(/import\.meta\.glob\([^)]*\)/g, "({})");
        return { contents: source, loader: "ts" };
      });
    },
  };

  const outDir = mkdtempSync(join(tmpdir(), "vrcs-lan-ux-bundle-"));
  const userDataDir = mkdtempSync(join(tmpdir(), "vrcs-lan-ux-chrome-"));
  let server;
  let browserProcess;

  try {
    await build({
      stdin: {
        resolveDir: desktopDir,
        sourcefile: "app.tsx",
        loader: "tsx",
        contents: `
          import React, { useState } from 'react';
          import { createRoot } from 'react-dom/client';
          import i18next from 'i18next';
          import { initReactI18next } from 'react-i18next';
          import './src/styles.css';
          import './src/styles/settings.css';
          import en from './src/i18n/locales/en-US.json';
          import { LanServerSettingsCard, DEFAULT_LAN_SERVER_SETTINGS } from './src/settings/system/LanServerSettingsCard';
          import { ApiProfileEditor } from './src/settings/api/ApiProfileEditor';
          import { ApiManagementSettingsSection } from './src/settings/sections/ApiManagementSettingsSection';
          import { createApiProfileDraft } from './src/providers/api-profile-draft';
          import { WindowsCapabilities } from './tests/fixtures/platform-capabilities';

          await i18next.use(initReactI18next).init({
            lng: 'en-US',
            resources: { 'en-US': { translation: en.translation } },
            interpolation: { escapeValue: false },
          });

          const VALID_FP = 'a'.repeat(64);
          const VALID_FP_2 = 'b'.repeat(64);
          const VRCS_LAN_DEF = {
            id: 'vrcs_lan',
            display_name: 'VRCS LAN Server',
            category: 'local_service',
            support_levels: { asr: 'native', translation: 'native' },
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
            default_enabled_capabilities: ['speech_to_text', 'text_translation', 'text_generation'],
            services: [
              {
                id: 'lan_asr',
                display_name: 'LAN ASR',
                capabilities: ['speech_to_text'],
                adapter: 'vrcs_lan',
                recognition_transport: 'segmented_upload',
                partial_results: false,
                models: [],
                model_listing: true,
                supports_context: true,
              },
              {
                id: 'lan_llm',
                display_name: 'LAN LLM',
                capabilities: ['text_translation', 'text_generation'],
                adapter: 'vrcs_lan',
                recognition_transport: null,
                partial_results: false,
                models: [],
                model_listing: true,
                supports_context: true,
              },
            ],
            connection: {
              base_url: { mode: 'editable', default: 'https://192.168.1.10:8769' },
              auth_modes: ['bearer'],
              default_auth_mode: 'bearer',
              default_timeout_ms: 15000,
              fields: [
                {
                  id: 'tls_cert_sha256',
                  type: 'text',
                  label_key: 'settings.apiManagement.tlsCertFingerprint',
                  required: true,
                },
              ],
            },
          };

          const state = {
            tokenDeletedCalls: 0,
            profileCreateCalls: 0,
            discoverMode: 'error', // 'error' | 'empty' | 'servers'
            cancelPinShouldFail: true,
            clipboardShouldFail: false,
            copiedValues: [],
            pendingPairResolve: null,
          };
          window.__lanTestState = state;

          Object.defineProperty(navigator, 'clipboard', {
            configurable: true,
            value: {
              writeText: async (text) => {
                if (state.clipboardShouldFail) throw new Error('clipboard denied');
                state.copiedValues.push(text);
              },
            },
          });

          window.fetch = async (input, init) => {
            const url = typeof input === 'string' ? input : input.url;
            const method = (init?.method || 'GET').toUpperCase();

            if (url.includes('/api/lan-server/token') && method === 'GET') {
              return new Response(JSON.stringify({
                configured: state.tokenDeletedCalls === 0,
                stored_configured: state.tokenDeletedCalls === 0,
                environment_override: false,
                storage_available: true,
                reason_code: null,
                source: state.tokenDeletedCalls === 0 ? 'credential_manager' : null,
              }), { status: 200 });
            }
            if (url.includes('/api/lan-server/token') && method === 'DELETE') {
              state.tokenDeletedCalls += 1;
              return new Response(JSON.stringify({
                configured: false,
                stored_configured: false,
                environment_override: false,
                storage_available: true,
                reason_code: null,
                source: null,
              }), { status: 200 });
            }
            if (url.includes('/api/lan-server/status')) {
              return new Response(JSON.stringify({
                state: 'running',
                address: '0.0.0.0:8769',
                lan_addresses: ['192.168.1.50'],
                cert_fingerprint: VALID_FP,
                active_requests: 0,
                error: null,
              }), { status: 200 });
            }
            if (url.includes('/api/lan-server/pair-pin') && method === 'GET') {
              return new Response(JSON.stringify({ active: true, pin: '123456', expires_in_seconds: 120 }), { status: 200 });
            }
            if (url.includes('/api/lan-server/pair-pin') && method === 'DELETE') {
              if (state.cancelPinShouldFail) {
                return new Response(JSON.stringify({ error: { code: 'lan_server.failed', detail: 'boom' } }), { status: 500 });
              }
              return new Response(JSON.stringify({ active: false, pin: null, expires_in_seconds: 0 }), { status: 200 });
            }
            if (url.includes('/api/lan-client/discover')) {
              if (state.discoverMode === 'error') {
                return new Response(JSON.stringify({ error: { code: 'internal_error', detail: 'mdns unavailable' } }), { status: 500 });
              }
              if (state.discoverMode === 'empty') {
                return new Response(JSON.stringify([]), { status: 200 });
              }
              return new Response(JSON.stringify([
                { name: 'Living Room GPU', base_url: 'https://192.168.1.20:8769', tls_cert_sha256: VALID_FP, caps: ['asr', 'plamo'] },
                { name: 'Desk GPU', base_url: 'https://192.168.1.21:8769', tls_cert_sha256: VALID_FP_2, caps: ['llama'] },
              ]), { status: 200 });
            }
            if (url.includes('/api/lan-client/pair/request')) {
              return new Response(JSON.stringify({ ok: true }), { status: 200 });
            }
            if (url.includes('/api/lan-client/pair')) {
              return new Promise((resolve) => {
                state.pendingPairResolve = () => resolve(new Response(JSON.stringify({
                  token: 'stale-secret-token',
                  node_name: 'Living Room GPU',
                }), { status: 200 }));
              });
            }
            if (url.includes('/api/profile') && method === 'POST') {
              state.profileCreateCalls += 1;
              return new Response(JSON.stringify({ id: 'created-lan-profile' }), { status: 200 });
            }
            if (url.includes('/api/profile')) {
              return new Response(JSON.stringify({ profiles: [] }), { status: 200 });
            }
            if (url.includes('/api/providers')) {
              return new Response(JSON.stringify({ providers: [VRCS_LAN_DEF] }), { status: 200 });
            }
            return new Response(JSON.stringify({}), { status: 200 });
          };

          function Harness() {
            const [lanConfig, setLanConfig] = useState({ ...DEFAULT_LAN_SERVER_SETTINGS, enabled: true, host: '192.168.1.50' });
            const [draft, setDraft] = useState(() => createApiProfileDraft([VRCS_LAN_DEF], 'vrcs_lan'));
            window.__getDraft = () => draft;
            window.__setDraft = setDraft;
            window.__setLanEnabled = (enabled) => setLanConfig((c) => ({ ...c, enabled }));

            return (
              <WindowsCapabilities>
                <div style={{ display: 'grid', gap: 24, padding: 24, maxWidth: 920, margin: '0 auto' }}>
                  <div id="scenario-lan-card">
                    <LanServerSettingsCard
                      config={lanConfig}
                      serverPort={8765}
                      externalApiEnabled={false}
                      externalApiPort={9003}
                      mcpEnabled={false}
                      mcpPort={9004}
                      saveState="saved"
                      onChange={(patch) => setLanConfig((c) => ({ ...c, ...patch }))}
                    />
                  </div>
                  <div id="scenario-profile-editor">
                    <ApiProfileEditor
                      draft={draft}
                      saving={false}
                      providerDefinitions={[VRCS_LAN_DEF]}
                      onChange={setDraft}
                      onSave={() => {}}
                    />
                  </div>
                  <div id="scenario-api-section">
                    <ApiManagementSettingsSection
                      settings={{
                        asr: { provider: 'qwen_local', profile_id: null },
                        translation: { mode: 'disabled' },
                        lan_server: { enabled: false },
                      }}
                      onRefreshSettings={async () => {}}
                      onOpenRecognition={() => {}}
                      embedded
                    />
                  </div>
                </div>
              </WindowsCapabilities>
            );
          }

          createRoot(document.getElementById('root')).render(<Harness />);
        `,
      },
      bundle: true,
      format: "esm",
      outdir: outDir,
      entryNames: "app",
      plugins: [stubPlugin],
      define: { "process.env.NODE_ENV": '"production"', "import.meta.env": "{}" },
    });

    writeFileSync(
      join(outDir, "index.html"),
      `<!doctype html><html><head><meta charset="utf-8"><link rel="stylesheet" href="/app.css"></head><body><div id="root"></div><script type="module" src="/app.js"></script></body></html>`,
    );

    server = createServer(async (req, res) => {
      const filePath = join(outDir, req.url === "/" ? "index.html" : req.url.slice(1));
      try {
        const data = await readFile(filePath);
        const type = filePath.endsWith(".css") ? "text/css" : filePath.endsWith(".js") ? "application/javascript" : "text/html";
        res.writeHead(200, { "content-type": type });
        res.end(data);
      } catch {
        res.writeHead(404);
        res.end("not found");
      }
    });
    await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
    const port = server.address().port;

    browserProcess = spawn(browser, [
      "--headless=new",
      "--no-sandbox",
      "--disable-gpu",
      "--remote-debugging-port=0",
      "--window-size=1100,1400",
      `--user-data-dir=${userDataDir}`,
      "about:blank",
    ], { stdio: ["ignore", "pipe", "pipe"] });

    const wsUrl = await new Promise((resolve, reject) => {
      let stderr = "";
      const onData = (chunk) => {
        stderr += chunk.toString();
        const match = stderr.match(/DevTools listening on (ws:\/\/[^\s]+)/);
        if (match) resolve(match[1]);
      };
      browserProcess.stderr.on("data", onData);
      browserProcess.once("exit", (code) => reject(new Error(`Chrome exited early (${code}): ${stderr}`)));
    });

    const pages = await (await fetch(wsUrl.replace("ws://", "http://").replace(/\/devtools\/browser\/.*/, "/json/list"))).json();
    const pageWs = pages.find((p) => p.type === "page").webSocketDebuggerUrl;

    await runCdp(pageWs, async (send, exceptions) => {
      await send("Runtime.enable");
      await send("Page.enable");
      await send("Page.navigate", { url: `http://127.0.0.1:${port}/` });
      for (let i = 0; i < 50; i++) {
        const res = await send("Runtime.evaluate", {
          expression: "Boolean(window.__lanTestState)",
          returnByValue: true,
        }).catch(() => null);
        if (res?.result?.value) break;
        await new Promise((r) => setTimeout(r, 40));
      }
      const bootState = await send("Runtime.evaluate", {
        expression: "JSON.stringify({ booted: Boolean(window.__lanTestState), rootLen: document.getElementById('root')?.innerHTML.length ?? -1, text: document.body?.innerText?.slice(0, 300) ?? '' })",
        returnByValue: true,
      });
      if (!JSON.parse(bootState.result.value).booted) {
        throw new Error(`Harness failed to boot: ${bootState.result.value}; exceptions=${JSON.stringify(exceptions)}`);
      }

      const evalAsync = async (expression) => {
        const res = await send("Runtime.evaluate", {
          expression: `(async () => { ${expression} })()`,
          awaitPromise: true,
          returnByValue: true,
        });
        if (res.exceptionDetails) {
          throw new Error(`${res.exceptionDetails.exception?.description || res.exceptionDetails.text}; pageExceptions=${JSON.stringify(exceptions)}`);
        }
        return res.result.value;
      };

      // Wait for initial render and async fetches to settle
      await evalAsync(`
        const wait = async (fn, label) => {
          for (let i = 0; i < 60; i++) {
            if (fn()) return;
            await new Promise(r => setTimeout(r, 30));
          }
          throw new Error('Timed out waiting for ' + label + ': lanCard=' + (document.querySelector('#scenario-lan-card')?.innerText || '').slice(0, 300));
        };
        await wait(() => document.querySelector('#scenario-lan-card .lan-pair-pin-code'), 'lan-pair-pin-code');
        await wait(() => document.querySelector('#scenario-profile-editor [role=alert]'), 'editor-alert');
      `);

      // 1. Verify validation errors in ApiProfileEditor (empty fingerprint + invalid fingerprint)
      const validationCheck = await evalAsync(`
        const editor = document.querySelector('#scenario-profile-editor');
        const emptyAlerts = [...editor.querySelectorAll('[role=alert]')].map(el => el.textContent.trim());
        const fpInput = editor.querySelector('[data-profile-field="tls_cert_sha256"] input');
        const setVal = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
        setVal.call(fpInput, 'bad-fp');
        fpInput.dispatchEvent(new Event('input', { bubbles: true }));
        await new Promise(r => setTimeout(r, 50));
        const invalidAlerts = [...editor.querySelectorAll('[role=alert]')].map(el => el.textContent.trim());
        return { emptyAlerts, invalidAlerts };
      `);

      assert.ok(
        validationCheck.emptyAlerts.some((t) => t.includes("Enter TLS certificate SHA-256 fingerprint.")),
        `Expected localized required error, got: ${JSON.stringify(validationCheck.emptyAlerts)}`,
      );
      assert.ok(
        validationCheck.emptyAlerts.every((t) => !t.includes("tls_cert_sha256")),
        `Raw field id leaked: ${JSON.stringify(validationCheck.emptyAlerts)}`,
      );
      assert.ok(
        validationCheck.emptyAlerts.some((t) => t.includes("Could not scan the local network for LAN servers")),
        `Expected LAN scan error alert in ApiProfileEditor, got: ${JSON.stringify(validationCheck.emptyAlerts)}`,
      );
      assert.ok(
        validationCheck.invalidAlerts.some((t) => t.includes("64-character hexadecimal SHA-256")),
        `Expected localized invalidFingerprint error, got: ${JSON.stringify(validationCheck.invalidAlerts)}`,
      );
      assert.ok(
        validationCheck.invalidAlerts.every((t) => !t.includes("invalidFingerprint")),
        `Raw validation key leaked: ${JSON.stringify(validationCheck.invalidAlerts)}`,
      );

      // 2. Verify LanServerSettingsCard: enabled state disables Delete token + explains why,
      //    Copy pairing code without token shows distinct notice,
      //    Cancel PIN failure shows inline error,
      //    Empty host blur restores saved host,
      //    Clipboard write failure shows error alert.
      const lanEnabledCheck = await evalAsync(`
        const card = document.querySelector('#scenario-lan-card');
        const tokenStatusText = card.querySelector('.external-api-token-status').textContent.trim();
        const deleteBtn = card.querySelector('.external-api-delete-button');
        const deleteDisabledWhenEnabled = deleteBtn.disabled;

        // Clear and blur host input -> should restore '192.168.1.50'
        const hostInput = card.querySelector('.external-api-address-grid input');
        hostInput.focus();
        hostInput.value = '   ';
        hostInput.dispatchEvent(new FocusEvent('focusout', { bubbles: true }));
        const restoredHost = hostInput.value;

        // Click Copy pairing code without in-memory token
        const copyPairingBtn = [...card.querySelectorAll('button')].find(b => b.textContent.includes('Copy pairing code'));
        copyPairingBtn.click();
        await new Promise(r => setTimeout(r, 50));
        const copyNotice = card.querySelector('.external-api-panel > .external-api-feedback')?.textContent?.trim() || '';

        // Click Cancel PIN -> backend rejects -> inline error alert
        const cancelPinBtn = card.querySelector('button[aria-label="Cancel PIN"]');
        cancelPinBtn.click();
        await new Promise(r => setTimeout(r, 50));
        const pinCancelAlerts = [...card.querySelectorAll('[role=alert]')].map(el => el.textContent.trim());

        return { tokenStatusText, deleteDisabledWhenEnabled, restoredHost, copyNotice, pinCancelAlerts };
      `);

      assert.ok(lanEnabledCheck.tokenStatusText.includes("Disable the LAN server first"), lanEnabledCheck.tokenStatusText);
      assert.equal(lanEnabledCheck.deleteDisabledWhenEnabled, true);
      assert.equal(lanEnabledCheck.restoredHost, "192.168.1.50");
      assert.ok(lanEnabledCheck.copyNotice.includes("without the access token"), lanEnabledCheck.copyNotice);
      assert.ok(
        lanEnabledCheck.pinCancelAlerts.some((t) => t.includes("Failed to cancel pairing PIN.")),
        `Expected PIN cancel error alert, got: ${JSON.stringify(lanEnabledCheck.pinCancelAlerts)}`,
      );

      // Screenshot 1: Enabled LAN card with token-omitted notice & PIN cancel error + ApiProfileEditor validation/scan error
      if (screenshotDir) {
        const { data } = await send("Page.captureScreenshot", { format: "png", captureBeyondViewport: true });
        writeFileSync(join(screenshotDir, "lan-ux-enabled-and-editor.png"), Buffer.from(data, "base64"));
      }

      // Test clipboard write failure shows inline error alert
      const clipboardErrorCheck = await evalAsync(`
        window.__lanTestState.clipboardShouldFail = true;
        const card = document.querySelector('#scenario-lan-card');
        const copyFpBtn = [...card.querySelectorAll('button')].find(b => b.textContent.includes('Copy fingerprint'));
        copyFpBtn.click();
        await new Promise(r => setTimeout(r, 50));
        const alerts = [...card.querySelectorAll('[role=alert]')].map(el => el.textContent.trim());
        window.__lanTestState.clipboardShouldFail = false;
        return alerts;
      `);
      assert.ok(
        clipboardErrorCheck.some((t) => t.includes("Could not copy to clipboard.")),
        `Expected clipboard error alert, got: ${JSON.stringify(clipboardErrorCheck)}`,
      );

      // 3. Disable LAN server -> Delete token stays reachable -> Confirm -> DELETE succeeds
      await evalAsync(`
        window.__setLanEnabled(false);
        await new Promise(r => setTimeout(r, 40));
        for (const a of document.getAnimations()) {
          if (a.effect?.getTiming().iterations !== Infinity) a.finish();
        }
        await new Promise(r => setTimeout(r, 40));
        const card = document.querySelector('#scenario-lan-card');
        const visibleDeleteBtn = [...card.querySelectorAll('.external-api-delete-button')].find(b => !b.disabled);
        if (!visibleDeleteBtn) throw new Error('Expected enabled Delete token button when LAN server is disabled');
      `);
      if (screenshotDir) {
        const { data } = await send("Page.captureScreenshot", { format: "png", captureBeyondViewport: true });
        writeFileSync(join(screenshotDir, "lan-ux-disabled-token-control.png"), Buffer.from(data, "base64"));
      }
      const disabledDeleteCheck = await evalAsync(`
        const card = document.querySelector('#scenario-lan-card');
        const visibleDeleteBtn = [...card.querySelectorAll('.external-api-delete-button')].find(b => !b.disabled);
        visibleDeleteBtn.click();
        await new Promise(r => setTimeout(r, 50));
        const confirmBtn = [...document.querySelectorAll('dialog button, [role=dialog] button')].find(b => b.textContent.includes('Delete token'));
        if (!confirmBtn) throw new Error('Expected confirm dialog button');
        confirmBtn.click();
        await new Promise(r => setTimeout(r, 80));
        const feedback = [...card.querySelectorAll('[role=status]')].map(el => el.textContent.trim());
        return { calls: window.__lanTestState.tokenDeletedCalls, feedback };
      `);
      assert.equal(disabledDeleteCheck.calls, 1);
      assert.ok(
        disabledDeleteCheck.feedback.some((t) => t.includes("Token deleted.")),
        `Expected Token deleted feedback, got: ${JSON.stringify(disabledDeleteCheck.feedback)}`,
      );

      // 4. ApiManagementSettingsSection: Scan LAN failure clears stale discovered servers
      //    and shows inline error alert; empty scan shows empty status
      const apiSectionScanCheck = await evalAsync(`
        const section = document.querySelector('#scenario-api-section');
        const scanBtn = [...section.querySelectorAll('button')].find(b => b.textContent.includes('Scan LAN'));
        window.__lanTestState.discoverMode = 'servers';
        scanBtn.click();
        await new Promise(r => setTimeout(r, 80));
        const discoveredBeforeError = section.querySelectorAll('.api-lan-discovered-row').length;

        window.__lanTestState.discoverMode = 'error';
        scanBtn.click();
        await new Promise(r => setTimeout(r, 80));
        const discoveredAfterError = section.querySelectorAll('.api-lan-discovered-row').length;
        const errorAlerts = [...section.querySelectorAll('[role=alert]')].map(el => el.textContent.trim());

        window.__lanTestState.discoverMode = 'empty';
        scanBtn.click();
        await new Promise(r => setTimeout(r, 80));
        const emptyNotices = [...section.querySelectorAll('[role=status]')].map(el => el.textContent.trim());
        return { discoveredBeforeError, discoveredAfterError, errorAlerts, emptyNotices };
      `);
      assert.equal(apiSectionScanCheck.discoveredBeforeError, 2);
      assert.equal(apiSectionScanCheck.discoveredAfterError, 0);
      assert.ok(
        apiSectionScanCheck.errorAlerts.some((t) => t.includes("Could not scan the local network")),
        `Expected scan error alert in ApiManagementSettingsSection, got: ${JSON.stringify(apiSectionScanCheck.errorAlerts)}`,
      );
      assert.ok(
        apiSectionScanCheck.emptyNotices.some((t) => t.includes("No LAN servers found.")),
        `Expected empty scan notice in ApiManagementSettingsSection, got: ${JSON.stringify(apiSectionScanCheck.emptyNotices)}`,
      );

      // 5. ApiProfileEditor: PIN pairing disables discovered server buttons during pinBusy
      //    and stale pairLanServerWithPin() resolution cannot overwrite draft state
      const pinRaceCheck = await evalAsync(`
        window.__lanTestState.discoverMode = 'servers';
        const editor = document.querySelector('#scenario-profile-editor');
        const scanBtn = [...editor.querySelectorAll('button')].find(b => b.textContent.includes('Scan LAN'));
        scanBtn.click();
        await new Promise(r => setTimeout(r, 80));

        const serverButtons = [...editor.querySelectorAll('.api-lan-server-option')];
        if (serverButtons.length !== 2) throw new Error('Expected 2 discovered servers');
        serverButtons[0].click();
        await new Promise(r => setTimeout(r, 60));

        const pinInput = editor.querySelector('.api-lan-pin-input');
        const setVal = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
        setVal.call(pinInput, '654321');
        pinInput.dispatchEvent(new Event('input', { bubbles: true }));
        await new Promise(r => setTimeout(r, 40));

        const pairBtn = [...editor.querySelectorAll('button')].find(b => b.textContent.trim() === 'Pair');
        pairBtn.click();
        await new Promise(r => setTimeout(r, 40));

        const disabledDuringBusy = [...editor.querySelectorAll('.api-lan-server-option')].map(b => b.disabled);

        // Apply a manual pairing code while PIN pairing is still in flight -> invalidates in-flight request ID
        const manualInput = editor.querySelector('input[placeholder^="vrcs-lan://"]');
        setVal.call(manualInput, 'vrcs-lan://192.168.1.99:8769?fp=' + 'c'.repeat(64) + '&name=ManualHost#token=manual-token');
        manualInput.dispatchEvent(new Event('input', { bubbles: true }));
        await new Promise(r => setTimeout(r, 40));
        const applyBtn = [...editor.querySelectorAll('button')].find(b => b.textContent.trim() === 'Apply');
        applyBtn.click();
        await new Promise(r => setTimeout(r, 40));

        // Now resolve the stale PIN pairing response
        window.__lanTestState.pendingPairResolve();
        await new Promise(r => setTimeout(r, 80));

        return { disabledDuringBusy, finalDraft: window.__getDraft() };
      `);

      assert.deepEqual(pinRaceCheck.disabledDuringBusy, [true, true]);
      assert.equal(pinRaceCheck.finalDraft.base_url, "https://192.168.1.99:8769");
      assert.equal(pinRaceCheck.finalDraft.api_key, "manual-token");
      assert.equal(pinRaceCheck.finalDraft.fields.tls_cert_sha256, "c".repeat(64));

      // 6. ApiManagementSettingsSection: canceling inline PIN pairing or clicking Add Profile
      //    while pairLanServerWithPin() is pending prevents profiles.create when stale promise resolves
      const sectionPinRaceCheck = await evalAsync(`
        window.__lanTestState.discoverMode = 'servers';
        window.__lanTestState.profileCreateCalls = 0;
        const section = document.querySelector('#scenario-api-section');
        const scanBtn = [...section.querySelectorAll('button')].find(b => b.textContent.includes('Scan LAN'));
        scanBtn.click();
        await new Promise(r => setTimeout(r, 80));

        const setVal = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
        const startInlinePair = async () => {
          const row = section.querySelector('.api-lan-discovered-row');
          const rowPairBtn = [...row.querySelectorAll('.api-profile-actions button')].find(b => b.textContent.includes('Pair'));
          rowPairBtn.click();
          await new Promise(r => setTimeout(r, 60));
          const pinInput = row.querySelector('.api-lan-pin-input');
          setVal.call(pinInput, '654321');
          pinInput.dispatchEvent(new Event('input', { bubbles: true }));
          await new Promise(r => setTimeout(r, 40));
          const submitBtn = [...row.querySelectorAll('.api-lan-pin-panel button')].find(b => b.textContent.trim() === 'Pair');
          submitBtn.click();
          await new Promise(r => setTimeout(r, 40));
          return row;
        };

        // Case A: Cancel while pairLanServerWithPin is pending
        const rowA = await startInlinePair();
        const cancelBtn = [...rowA.querySelectorAll('.api-profile-actions button')].find(b => b.textContent.trim() === 'Cancel');
        if (!cancelBtn || cancelBtn.disabled) throw new Error('Expected enabled Cancel button while PIN pairing is pending');
        cancelBtn.click();
        await new Promise(r => setTimeout(r, 40));
        window.__lanTestState.pendingPairResolve();
        await new Promise(r => setTimeout(r, 80));
        const createCallsAfterCancel = window.__lanTestState.profileCreateCalls;
        const pairingOpenAfterCancel = Boolean(section.querySelector('.api-lan-discovered-row.is-pairing'));

        // Case B: Open Add Profile while pairLanServerWithPin is pending
        await startInlinePair();
        const addProfileBtn = section.querySelector('.api-add-button');
        addProfileBtn.click();
        await new Promise(r => setTimeout(r, 60));
        window.__lanTestState.pendingPairResolve();
        await new Promise(r => setTimeout(r, 80));
        const createCallsAfterAddProfile = window.__lanTestState.profileCreateCalls;
        const pairingOpenAfterAddProfile = Boolean(section.querySelector('.api-lan-discovered-row.is-pairing'));
        const dialogOpen = Boolean(document.querySelector('dialog[open], [role="dialog"]'));

        return {
          createCallsAfterCancel,
          pairingOpenAfterCancel,
          createCallsAfterAddProfile,
          pairingOpenAfterAddProfile,
          dialogOpen,
        };
      `);

      assert.equal(sectionPinRaceCheck.createCallsAfterCancel, 0);
      assert.equal(sectionPinRaceCheck.pairingOpenAfterCancel, false);
      assert.equal(sectionPinRaceCheck.createCallsAfterAddProfile, 0);
      assert.equal(sectionPinRaceCheck.pairingOpenAfterAddProfile, false);
      assert.equal(sectionPinRaceCheck.dialogOpen, true);

      // Screenshot 2: Disabled LAN card + ApiProfileEditor + ApiManagementSettingsSection with Add Profile dialog
      if (screenshotDir) {
        const { data } = await send("Page.captureScreenshot", { format: "png", captureBeyondViewport: true });
        writeFileSync(join(screenshotDir, "lan-ux-disabled-and-section.png"), Buffer.from(data, "base64"));
      }
    });
  } finally {
    if (browserProcess) {
      browserProcess.kill("SIGKILL");
      await new Promise((resolve) => browserProcess.once("exit", resolve));
    }
    if (server) {
      await new Promise((resolve) => server.close(resolve));
    }
    try { rmSync(outDir, { recursive: true, force: true }); } catch {}
    try { rmSync(userDataDir, { recursive: true, force: true }); } catch {}
  }
});
