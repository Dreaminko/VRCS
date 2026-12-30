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

const screenshotDir = process.env.SERVER_PORT_SCREENSHOT_DIR || "";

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

test("all four Connections server cards share port input filtering, Enter commit, normalization, edit-clear, external sync, and full-width error alert styling", {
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

  const outDir = mkdtempSync(join(tmpdir(), "vrcs-server-port-bundle-"));
  const userDataDir = mkdtempSync(join(tmpdir(), "vrcs-server-port-chrome-"));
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
          import { ExternalApiSettingsCard } from './src/settings/system/ExternalApiSettingsCard';
          import { McpSettingsCard, DEFAULT_MCP_SETTINGS } from './src/settings/system/McpSettingsCard';
          import { LanServerSettingsCard, DEFAULT_LAN_SERVER_SETTINGS } from './src/settings/system/LanServerSettingsCard';
          import { LanDisplaySettingsCard, DEFAULT_LAN_DISPLAY_SETTINGS } from './src/settings/system/LanDisplaySettingsCard';
          import { WindowsCapabilities } from './tests/fixtures/platform-capabilities';

          await i18next.use(initReactI18next).init({
            lng: 'en-US',
            resources: { 'en-US': { translation: en.translation } },
            interpolation: { escapeValue: false },
          });

          window.fetch = async (input) => {
            const url = typeof input === 'string' ? input : input.url;
            if (url.includes('/token')) {
              return new Response(JSON.stringify({
                configured: true,
                stored_configured: true,
                environment_override: false,
                storage_available: true,
                reason_code: null,
                source: 'credential_manager',
              }), { status: 200 });
            }
            if (url.includes('/api/external-api/status')) {
              return new Response(JSON.stringify({ state: 'running', address: '127.0.0.1:8767', error: null }), { status: 200 });
            }
            if (url.includes('/api/mcp/status')) {
              return new Response(JSON.stringify({ state: 'running', address: '127.0.0.1:8768', active_sessions: 0, active_tools: 3, error: null }), { status: 200 });
            }
            if (url.includes('/api/lan-server/status')) {
              return new Response(JSON.stringify({ state: 'running', address: '0.0.0.0:8769', lan_addresses: ['192.168.1.50'], cert_fingerprint: '', active_requests: 0, error: null }), { status: 200 });
            }
            if (url.includes('/api/lan-server/pair-pin')) {
              return new Response(JSON.stringify({ active: false, pin: null, expires_in_seconds: 0 }), { status: 200 });
            }
            if (url.includes('/api/lan-display/status')) {
              return new Response(JSON.stringify({ state: 'running', address: '0.0.0.0:8770', lan_addresses: ['192.168.1.50'], connected_clients: 0, access_pin: '', qr_token: '', environment_override: false, error: null }), { status: 200 });
            }
            return new Response(JSON.stringify({}), { status: 200 });
          };

          const commitLog = { ext: [], mcp: [], lanServer: [], lanDisplay: [] };
          window.__portTest = { commitLog };

          function Harness() {
            const [ext, setExt] = useState({ enabled: true, host: '127.0.0.1', port: 8767, require_token: true });
            const [mcp, setMcp] = useState({ ...DEFAULT_MCP_SETTINGS, enabled: true, port: 8768 });
            const [lanServer, setLanServer] = useState({ ...DEFAULT_LAN_SERVER_SETTINGS, enabled: true, port: 8769 });
            const [lanDisplay, setLanDisplay] = useState({ ...DEFAULT_LAN_DISPLAY_SETTINGS, enabled: true, port: 8770 });

            window.__portTest.setExternalPorts = (ports) => {
              if (ports.ext !== undefined) setExt((c) => ({ ...c, port: ports.ext }));
              if (ports.mcp !== undefined) setMcp((c) => ({ ...c, port: ports.mcp }));
              if (ports.lanServer !== undefined) setLanServer((c) => ({ ...c, port: ports.lanServer }));
              if (ports.lanDisplay !== undefined) setLanDisplay((c) => ({ ...c, port: ports.lanDisplay }));
            };

            return (
              <WindowsCapabilities>
                <div style={{ display: 'grid', gap: 20, padding: 24, maxWidth: 820, margin: '0 auto' }}>
                  <div id="card-ext">
                    <ExternalApiSettingsCard
                      config={ext}
                      saveState="saved"
                      onChange={(patch) => {
                        if (patch.port !== undefined) commitLog.ext.push(patch.port);
                        setExt((c) => ({ ...c, ...patch }));
                      }}
                    />
                  </div>
                  <div id="card-mcp">
                    <McpSettingsCard
                      config={mcp}
                      serverPort={8766}
                      externalApiEnabled={ext.enabled}
                      externalApiPort={ext.port}
                      saveState="saved"
                      onChange={(patch) => {
                        if (patch.port !== undefined) commitLog.mcp.push(patch.port);
                        setMcp((c) => ({ ...c, ...patch }));
                      }}
                    />
                  </div>
                  <div id="card-lan-server">
                    <LanServerSettingsCard
                      config={lanServer}
                      serverPort={8766}
                      externalApiEnabled={ext.enabled}
                      externalApiPort={ext.port}
                      mcpEnabled={mcp.enabled}
                      mcpPort={mcp.port}
                      lanDisplayEnabled={lanDisplay.enabled}
                      lanDisplayPort={lanDisplay.port}
                      saveState="saved"
                      onChange={(patch) => {
                        if (patch.port !== undefined) commitLog.lanServer.push(patch.port);
                        setLanServer((c) => ({ ...c, ...patch }));
                      }}
                    />
                  </div>
                  <div id="card-lan-display">
                    <LanDisplaySettingsCard
                      config={lanDisplay}
                      serverPort={8766}
                      externalApiEnabled={ext.enabled}
                      externalApiPort={ext.port}
                      mcpEnabled={mcp.enabled}
                      mcpPort={mcp.port}
                      lanServerEnabled={lanServer.enabled}
                      lanServerPort={lanServer.port}
                      saveState="saved"
                      onChange={(patch) => {
                        if (patch.port !== undefined) commitLog.lanDisplay.push(patch.port);
                        setLanDisplay((c) => ({ ...c, ...patch }));
                      }}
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
      "--window-size=960,1800",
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
      await send("Page.bringToFront");
      await send("Page.navigate", { url: `http://127.0.0.1:${port}/` });

      for (let i = 0; i < 60; i++) {
        const res = await send("Runtime.evaluate", {
          expression: "Boolean(window.__portTest && document.querySelector('#card-lan-display .external-api-address-grid input'))",
          returnByValue: true,
        }).catch(() => null);
        if (res?.result?.value) break;
        await new Promise((r) => setTimeout(r, 40));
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

      const result = await evalAsync(`
        const sleep = (ms = 35) => new Promise((r) => setTimeout(r, ms));
        const setVal = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
        const typeInto = async (input, value) => {
          input.focus();
          setVal.call(input, value);
          input.dispatchEvent(new Event('input', { bubbles: true }));
          await sleep();
        };
        const pressEnter = async (input) => {
          input.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true }));
          await sleep();
        };

        // Resolve --error, --error-soft, and --error-border via probe element
        const probe = document.createElement('div');
        probe.style.color = 'var(--error)';
        probe.style.backgroundColor = 'var(--error-soft)';
        probe.style.border = '1px solid var(--error-border)';
        document.body.appendChild(probe);
        const probeStyle = getComputedStyle(probe);
        const expectedErrorColor = probeStyle.color;
        const expectedErrorSoft = probeStyle.backgroundColor;
        const expectedErrorBorder = probeStyle.borderTopColor;
        probe.remove();

        const cards = [
          { id: 'card-ext', key: 'ext', initial: 8767, updated: 9101, conflictPort: null },
          { id: 'card-mcp', key: 'mcp', initial: 8768, updated: 9102, conflictPort: 8766 },
          { id: 'card-lan-server', key: 'lanServer', initial: 8769, updated: 9103, conflictPort: 8766 },
          { id: 'card-lan-display', key: 'lanDisplay', initial: 8770, updated: 9104, conflictPort: 8766 },
        ];

        const checks = {};
        const alertSelector = ':scope > .inline-alert.is-error.is-compact[role="alert"]';

        for (const card of cards) {
          const root = document.getElementById(card.id);
          const inputs = root.querySelectorAll('.external-api-address-grid input');
          const portInput = inputs[1];

          // 1. Digit-only filtering + 5-char clamp
          await typeInto(portInput, '8a7.6+8x');
          const filteredLetters = portInput.value;
          await typeInto(portInput, '1234567');
          const filteredLength = portInput.value;

          // 2. Leading-zero normalization when matching saved port (should not emit onChange)
          const beforeLeadZeroCommits = window.__portTest.commitLog[card.key].length;
          await typeInto(portInput, '0' + String(card.initial));
          await pressEnter(portInput);
          const normalizedSameValue = portInput.value;
          const afterLeadZeroCommits = window.__portTest.commitLog[card.key].length;

          // 3. Invalid port -> full-width compact InlineAlert below address grid + aria-invalid="true"
          await typeInto(portInput, '70000');
          await pressEnter(portInput);
          const ariaInvalidOnError = portInput.getAttribute('aria-invalid');
          const row = root.querySelector('.external-api-address-row');
          const grid = root.querySelector('.external-api-address-grid');
          const alert = row.querySelector(alertSelector);
          const alertStyle = alert ? getComputedStyle(alert) : null;
          const alertColor = alertStyle?.color || '';
          const alertBg = alertStyle?.backgroundColor || '';
          const alertBorder = alertStyle?.borderTopColor || '';
          const alertHasIcon = Boolean(alert?.querySelector('.inline-alert-icon svg'));
          const alertRect = alert ? alert.getBoundingClientRect() : null;
          const gridRect = grid.getBoundingClientRect();

          // 4. Editing immediately clears alert and sets aria-invalid="false"
          await typeInto(portInput, '9');
          const ariaInvalidAfterEdit = portInput.getAttribute('aria-invalid');
          const alertAfterEdit = Boolean(row.querySelector(alertSelector));

          // 5. Enter commits valid changed port
          await typeInto(portInput, String(card.updated));
          await pressEnter(portInput);
          const committedAfterEnter = [...window.__portTest.commitLog[card.key]];

          // 6. Conflict check (for MCP, LAN Server, LAN Display)
          let conflictAlertText = '';
          if (card.conflictPort !== null) {
            await typeInto(portInput, String(card.conflictPort));
            await pressEnter(portInput);
            conflictAlertText = row.querySelector(alertSelector)?.textContent?.trim() || '';
          }

          // 7. External port prop update clears active error and syncs text
          await typeInto(portInput, '0');
          await pressEnter(portInput);
          const hadErrorBeforeExternalSync = Boolean(row.querySelector(alertSelector));
          const syncedTarget = card.updated + 10;
          window.__portTest.setExternalPorts({ [card.key]: syncedTarget });
          await sleep(50);
          const valueAfterExternalSync = portInput.value;
          const alertAfterExternalSync = Boolean(row.querySelector(alertSelector));

          checks[card.key] = {
            type: portInput.getAttribute('type'),
            inputMode: portInput.getAttribute('inputmode'),
            filteredLetters,
            filteredLength,
            normalizedSameValue,
            leadZeroCommitted: afterLeadZeroCommits > beforeLeadZeroCommits,
            ariaInvalidOnError,
            alertText: alert?.textContent?.trim() || '',
            alertColor,
            alertBg,
            alertBorder,
            alertHasIcon,
            alertWidth: alertRect?.width || 0,
            alertBelowGrid: Boolean(alertRect && alertRect.top >= gridRect.bottom - 1),
            ariaInvalidAfterEdit,
            alertAfterEdit,
            committedAfterEnter,
            conflictAlertText,
            hadErrorBeforeExternalSync,
            valueAfterExternalSync,
            alertAfterExternalSync,
          };
        }

        // Leave visible validation errors on all 4 cards for screenshot inspection
        for (const card of cards) {
          const root = document.getElementById(card.id);
          const portInput = root.querySelectorAll('.external-api-address-grid input')[1];
          await typeInto(portInput, card.conflictPort !== null ? String(card.conflictPort) : '70000');
          await pressEnter(portInput);
        }

        return { expectedErrorColor, expectedErrorSoft, expectedErrorBorder, checks };
      `);

      for (const [key, expectedUpdated] of [
        ["ext", 9101],
        ["mcp", 9102],
        ["lanServer", 9103],
        ["lanDisplay", 9104],
      ]) {
        const c = result.checks[key];
        assert.equal(c.type, "text", `${key}: type="text"`);
        assert.equal(c.inputMode, "numeric", `${key}: inputMode="numeric"`);
        assert.equal(c.filteredLetters, "8768", `${key}: strips non-digits`);
        assert.equal(c.filteredLength, "12345", `${key}: clamps to 5 digits`);
        assert.equal(c.leadZeroCommitted, false, `${key}: unchanged leading-zero port does not call onChange`);
        assert.equal(c.ariaInvalidOnError, "true", `${key}: sets aria-invalid="true" on error`);
        assert.ok(c.alertText.includes("1") && c.alertText.includes("65535"), `${key}: shows invalid port alert (${c.alertText})`);
        assert.equal(c.alertColor, result.expectedErrorColor, `${key}: alert color matches --error`);
        assert.equal(c.alertBg, result.expectedErrorSoft, `${key}: alert background matches --error-soft`);
        assert.equal(c.alertBorder, result.expectedErrorBorder, `${key}: alert border matches --error-border`);
        assert.equal(c.alertHasIcon, true, `${key}: InlineAlert renders leading icon`);
        assert.ok(c.alertWidth > 200, `${key}: alert spans full width beyond 132px column (got ${c.alertWidth}px)`);
        assert.equal(c.alertBelowGrid, true, `${key}: alert renders below .external-api-address-grid`);
        assert.equal(c.ariaInvalidAfterEdit, "false", `${key}: edit immediately clears aria-invalid`);
        assert.equal(c.alertAfterEdit, false, `${key}: edit immediately clears alert`);
        assert.deepEqual(c.committedAfterEnter, [expectedUpdated], `${key}: Enter commits changed port`);
        assert.equal(c.hadErrorBeforeExternalSync, true, `${key}: error present before external sync`);
        assert.equal(c.valueAfterExternalSync, String(expectedUpdated + 10), `${key}: external port prop updates displayed text`);
        assert.equal(c.alertAfterExternalSync, false, `${key}: external port prop clears active error`);
      }

      assert.equal(result.checks.ext.normalizedSameValue, "8767");
      assert.equal(result.checks.mcp.normalizedSameValue, "8768");
      assert.equal(result.checks.lanServer.normalizedSameValue, "8769");
      assert.equal(result.checks.lanDisplay.normalizedSameValue, "8770");

      assert.ok(result.checks.mcp.conflictAlertText.length > 0, "MCP blocks conflicting port");
      assert.ok(result.checks.lanServer.conflictAlertText.length > 0, "LAN Server blocks conflicting port");
      assert.ok(result.checks.lanDisplay.conflictAlertText.length > 0, "LAN Display blocks conflicting port");

      if (screenshotDir) {
        const { data } = await send("Page.captureScreenshot", { format: "png", captureBeyondViewport: true });
        writeFileSync(join(screenshotDir, "server-port-alerts-all-cards.png"), Buffer.from(data, "base64"));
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
