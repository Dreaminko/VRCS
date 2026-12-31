import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { existsSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { readFile } from "node:fs/promises";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import test from "node:test";

const testDirectory = dirname(fileURLToPath(import.meta.url));
const webDir = join(testDirectory, "../dist/lan-display");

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
      exceptions.push(
        msg.params.exceptionDetails?.exception?.description ||
          msg.params.exceptionDetails?.text ||
          "unknown",
      );
    }
    if (msg.id && pending.has(msg.id)) {
      const { resolve, reject } = pending.get(msg.id);
      pending.delete(msg.id);
      if (msg.error) reject(new Error(msg.error.message));
      else resolve(msg.result);
    }
  });
  const send = (method, params = {}) =>
    new Promise((resolve, reject) => {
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

async function launchChrome(userDataDir) {
  const proc = spawn(
    browser,
    [
      "--headless=new",
      "--no-sandbox",
      "--disable-gpu",
      "--disable-dev-shm-usage",
      "--remote-debugging-port=0",
      `--user-data-dir=${userDataDir}`,
      "about:blank",
    ],
    { stdio: ["ignore", "pipe", "pipe"] },
  );
  const wsUrl = await new Promise((resolve, reject) => {
    let stderr = "";
    const timer = setTimeout(() => reject(new Error(`Chrome startup timeout: ${stderr}`)), 15000);
    proc.stderr.on("data", (chunk) => {
      stderr += chunk.toString();
      const match = stderr.match(/DevTools listening on (ws:\/\/[^\s]+)/);
      if (match) {
        clearTimeout(timer);
        resolve(match[1]);
      }
    });
    proc.once("exit", (code) => {
      clearTimeout(timer);
      reject(new Error(`Chrome exited early (${code}): ${stderr}`));
    });
  });
  return { proc, wsUrl };
}

async function openPageWs(browserWsUrl) {
  const port = new URL(browserWsUrl).port;
  const res = await fetch(`http://127.0.0.1:${port}/json/list`);
  const targets = await res.json();
  const page = targets.find((t) => t.type === "page" && t.webSocketDebuggerUrl);
  assert.ok(page, "Expected an open Chrome page target");
  return page.webSocketDebuggerUrl;
}

async function evalJs(send, expression) {
  const res = await send("Runtime.evaluate", {
    expression,
    awaitPromise: true,
    returnByValue: true,
  });
  if (res.exceptionDetails) {
    throw new Error(
      `Eval exception: ${res.exceptionDetails.exception?.description || res.exceptionDetails.text}`,
    );
  }
  return res.result?.value;
}

async function waitFor(fn, label, timeoutMs = 6000) {
  const deadline = Date.now() + timeoutMs;
  let lastError;
  while (Date.now() < deadline) {
    try {
      const value = await fn();
      if (value) return value;
    } catch (err) {
      lastError = err;
    }
    await new Promise((r) => setTimeout(r, 40));
  }
  throw new Error(`Timed out waiting for ${label}${lastError ? `: ${lastError.message}` : ""}`);
}

function makeBootstrapPayload(hostConfigOverrides = {}) {
  return {
    conversation_id: "conv-1",
    has_more: true,
    next_before_id: 10,
    host_config: {
      show_partials: true,
      show_translation_partials: true,
      include_speaker: true,
      include_microphone: true,
      include_chatbox: true,
      effective_permissions: {
        allow_chatbox_send: true,
        allow_translation_control: true,
      },
      ...hostConfigOverrides,
    },
    capture_state: {
      capture_requested: true,
      capture_running: true,
      microphone_capture_state: "running",
    },
    ruby: {
      enabled: false,
      surface_enabled: true,
      dictionary_ready: false,
      font_scale: 0.55,
      script: "hiragana",
    },
    chatbox_state: {
      osc_enabled: true,
      unitext_feature_enabled: true,
      unitext_enabled: true,
      player_name: "Alice",
    },
    translation_state: {
      revision: "rev-1",
      translation_mode: "automatic",
      speaker_targets: [
        {
          target_language: "ja",
          use_default_model: false,
          backend: "api",
          profile_id: "prof-1",
          model: "gpt-4o-mini",
        },
        {
          target_language: "en",
          use_default_model: true,
          backend: "api",
          profile_id: null,
          model: "",
        },
      ],
      microphone_targets: [
        {
          target_language: "en",
          use_default_model: true,
          backend: "api",
          profile_id: null,
          model: "",
        },
      ],
      supported_translation_languages: ["ja", "en", "zh-Hans", "ko"],
      plamo_supported_languages: ["ja", "en"],
      plamo_ready: false,
      translation_profiles: [
        {
          id: "prof-1",
          name: "OpenAI",
          default_model: "gpt-4o-mini",
          requires_model: true,
          supported_languages: ["ja", "en", "zh-Hans", "ko"],
        },
      ],
      language_presets: [
        {
          id: "preset-jp",
          name: "JP Room",
          speaker_targets: [{ target_language: "ja", use_default_model: true, backend: "api" }],
          microphone_targets: [{ target_language: "ja", use_default_model: true, backend: "api" }],
        },
      ],
      language_session: { kind: "global", preset_id: null, preset_name: null },
      osc: { enabled: true, preserve_original_text: false },
      unitext: { feature_enabled: true, enabled: true },
    },
    subtitles: [
      {
        id: 11,
        source: "speaker",
        text: "Hello from LAN companion",
        language: "en",
        created_at: "2026-12-30T10:00:00Z",
        speaker: { id: "spk-1", index: 0, display_name: "Bob" },
        translations: [{ target_language: "ja", text: "こんにちは" }],
      },
    ],
  };
}

test(
  "LAN Display localizes HTTP errors, guards busy/dirty translation panel, and hides empty Source filter card",
  { timeout: 60000, skip: !browser && "Chrome or Edge is required" },
  async () => {
    const userDataDir = mkdtempSync(join(tmpdir(), "vrcs-lan-resilience-chrome-"));
    let server;
    let chrome;
    let hostConfigOverrides = {};
    let clearUnitextCount = 0;
    let releaseClearUnitext = null;
    let patchSettingsCount = 0;
    let releasePatchSettings = null;
    let patchResponseMode = "stale";
    let switchSessionCount = 0;

    const [indexHtml, appCss, appJs, iconSvg] = await Promise.all([
      readFile(join(webDir, "index.html")),
      readFile(join(webDir, "assets/app.css")),
      readFile(join(webDir, "assets/app.js")),
      readFile(join(webDir, "assets/icon.svg")),
    ]);

    try {
      server = createServer(async (req, res) => {
        const url = new URL(req.url || "/", "http://127.0.0.1");
        if (url.pathname === "/") {
          res.writeHead(200, { "content-type": "text/html; charset=utf-8" });
          res.end(indexHtml);
          return;
        }
        if (url.pathname === "/assets/app.css") {
          res.writeHead(200, { "content-type": "text/css; charset=utf-8" });
          res.end(appCss);
          return;
        }
        if (url.pathname === "/assets/app.js") {
          res.writeHead(200, { "content-type": "application/javascript; charset=utf-8" });
          res.end(appJs);
          return;
        }
        if (url.pathname === "/assets/icon.svg") {
          res.writeHead(200, { "content-type": "image/svg+xml" });
          res.end(iconSvg);
          return;
        }
        if (url.pathname === "/api/v1/auth/status") {
          res.writeHead(200, { "content-type": "application/json" });
          res.end(JSON.stringify({ require_auth: false, authenticated: true }));
          return;
        }
        if (url.pathname === "/api/v1/bootstrap") {
          res.writeHead(200, { "content-type": "application/json" });
          res.end(JSON.stringify(makeBootstrapPayload(hostConfigOverrides)));
          return;
        }
        if (url.pathname === "/api/v1/chatbox/preview") {
          res.writeHead(200, { "content-type": "application/json" });
          res.end(JSON.stringify({ text: "test", char_count: 4, limit: 144, sendable: true }));
          return;
        }
        if (url.pathname === "/api/v1/chatbox/send") {
          res.writeHead(500, { "content-type": "text/plain; charset=utf-8" });
          res.end("Internal Server Error");
          return;
        }
        if (url.pathname === "/api/v1/subtitles") {
          res.writeHead(502, { "content-type": "text/plain; charset=utf-8" });
          res.end("Bad Gateway");
          return;
        }
        if (url.pathname === "/api/v1/chatbox/clear-unitext") {
          clearUnitextCount += 1;
          await new Promise((resolve) => {
            releaseClearUnitext = resolve;
          });
          res.writeHead(500, { "content-type": "text/plain; charset=utf-8" });
          res.end("UniText backend error");
          return;
        }
        if (url.pathname === "/api/v1/translation-settings") {
          patchSettingsCount += 1;
          await new Promise((resolve) => {
            releasePatchSettings = resolve;
          });
          if (patchResponseMode === "stale") {
            res.writeHead(409, { "content-type": "application/json" });
            res.end(
              JSON.stringify({
                code: "settings.stale",
                detail: "Settings updated on desktop",
              }),
            );
          } else {
            res.writeHead(200, { "content-type": "application/json" });
            res.end(JSON.stringify(makeBootstrapPayload(hostConfigOverrides)));
          }
          return;
        }
        if (url.pathname === "/api/v1/language-session") {
          switchSessionCount += 1;
          const payload = makeBootstrapPayload(hostConfigOverrides);
          payload.translation_state.language_session = {
            kind: "preset",
            preset_id: "preset-jp",
            preset_name: "JP Room",
          };
          res.writeHead(200, { "content-type": "application/json" });
          res.end(JSON.stringify(payload));
          return;
        }
        res.writeHead(404, { "content-type": "text/plain" });
        res.end("Not found");
      });

      await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
      const { port } = server.address();
      const baseUrl = `http://127.0.0.1:${port}`;

      chrome = await launchChrome(userDataDir);
      const pageWs = await openPageWs(chrome.wsUrl);

      await runCdp(pageWs, async (send, exceptions) => {
        await send("Page.enable");
        await send("Runtime.enable");
        await send("Emulation.setDeviceMetricsOverride", {
          width: 430,
          height: 860,
          deviceScaleFactor: 2,
          mobile: true,
        });

        // Pre-seed Japanese locale and force wake-lock + fallback video failure
        await send("Page.addScriptToEvaluateOnNewDocument", {
          source: `
            localStorage.setItem("vrcs.lanDisplay.prefs.v1", JSON.stringify({ locale: "ja-JP", theme: "dark" }));
            Object.defineProperty(navigator, "wakeLock", {
              configurable: true,
              value: { request: () => Promise.reject(new Error("blocked")) }
            });
            HTMLMediaElement.prototype.play = () => Promise.reject(new Error("autoplay blocked"));
          `,
        });

        await send("Page.bringToFront");
        await send("Page.navigate", { url: baseUrl });

        await waitFor(
          () => evalJs(send, `Boolean(document.querySelector("#composer-input"))`),
          "LAN Display initial render",
        );

        // 1. Plain-text HTTP 500 on chatbox submit shows localized Japanese sendFailed (NOT disconnect)
        await evalJs(
          send,
          `(() => {
            const ta = document.querySelector("#composer-input");
            const setter = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, "value").set;
            setter.call(ta, "Hello VRChat");
            ta.dispatchEvent(new Event("input", { bubbles: true }));
          })()`,
        );
        await waitFor(
          () => evalJs(send, `!document.querySelector("#composer-send-btn")?.disabled`),
          "send button enabled",
        );
        await evalJs(send, `document.querySelector("#composer-send-btn").click()`);
        const sendError = await waitFor(
          () => evalJs(send, `document.querySelector("#composer-inline-status")?.textContent?.trim()`),
          "localized chat send error",
        );
        assert.equal(sendError, "メッセージの送信に失敗しました");

        // 2. Load older failure (HTTP 502 plain text) shows localized error toast
        await evalJs(send, `document.querySelector(".older-btn")?.click()`);
        const olderToast = await waitFor(
          () => evalJs(send, `document.querySelector("#toast-host .toast.error")?.textContent?.trim()`),
          "load older error toast",
        );
        assert.equal(olderToast, "過去のメッセージの読み込みに失敗しました");

        // 3. Clear UniText disables while in flight and shows localized error toast on failure
        await evalJs(send, `document.querySelector("#composer-expand-btn")?.click()`);
        await waitFor(
          () => evalJs(send, `Boolean(document.querySelector('[data-action="clear-unitext"]'))`),
          "clear-unitext button visible",
        );
        await evalJs(send, `document.querySelector('[data-action="clear-unitext"]').click()`);
        await waitFor(
          () =>
            evalJs(
              send,
              `Boolean(document.querySelector('[data-action="clear-unitext"]')?.disabled)`,
            ),
          "clear-unitext disabled while in flight",
        );
        // Attempt duplicate click while disabled
        await evalJs(send, `document.querySelector('[data-action="clear-unitext"]').click()`);
        assert.equal(clearUnitextCount, 1);
        releaseClearUnitext();
        const clearToast = await waitFor(
          () =>
            evalJs(
              send,
              `document.querySelector("#toast-host .toast.error")?.textContent?.trim() === "UniText の消去に失敗しました"`,
            ),
          "clear-unitext error toast",
        );
        assert.equal(clearToast, true);
        await waitFor(
          () =>
            evalJs(
              send,
              `document.querySelector('[data-action="clear-unitext"]')?.disabled === false`,
            ),
          "clear-unitext re-enabled after request",
        );

        // 4. Wake lock failure shows localized error toast and keeps toggle off
        await evalJs(send, `document.querySelector('[data-panel="view"]')?.click()`);
        await waitFor(
          () => evalJs(send, `Boolean(document.querySelector('[data-action="toggle-awake"]'))`),
          "view settings panel open",
        );
        await evalJs(send, `document.querySelector('[data-action="toggle-awake"]').click()`);
        const awakeToast = await waitFor(
          () =>
            evalJs(
              send,
              `document.querySelector("#toast-host .toast.error")?.textContent?.trim() === "このブラウザでは画面常時オンを有効にできませんでした"`,
            ),
          "wake-lock error toast",
        );
        assert.equal(awakeToast, true);
        const awakeChecked = await evalJs(
          send,
          `document.querySelector('[data-action="toggle-awake"]')?.getAttribute("aria-checked")`,
        );
        assert.equal(awakeChecked, "false");
        await evalJs(send, `document.querySelector('[data-action="close-panel"]')?.click()`);

        // 5. TranslationPanel dirty indicator, inline discard confirmation, and busy locks
        await evalJs(send, `document.querySelector('[data-panel="translation"]')?.click()`);
        await waitFor(
          () => evalJs(send, `Boolean(document.querySelector("#trans-panel-body"))`),
          "translation panel open",
        );
        assert.equal(
          await evalJs(send, `Boolean(document.querySelector('[data-testid="trans-unsaved-badge"]'))`),
          false,
        );

        // Modify translation mode -> unsaved badge appears
        await evalJs(
          send,
          `document.querySelector('[data-action="set-trans-mode"][data-val="manual"]').click()`,
        );
        const badgeText = await waitFor(
          () =>
            evalJs(
              send,
              `document.querySelector('[data-testid="trans-unsaved-badge"]')?.textContent?.trim()`,
            ),
          "unsaved badge visible",
        );
        assert.equal(badgeText, "未保存");

        // Scrim click triggers inline confirmation banner instead of closing
        await evalJs(
          send,
          `document.querySelector('[data-action="scrim-close"]').dispatchEvent(new MouseEvent("click", { bubbles: true }))`,
        );
        await waitFor(
          () => evalJs(send, `Boolean(document.querySelector('[data-testid="trans-unsaved-confirm"]'))`),
          "unsaved close confirmation after scrim click",
        );
        await evalJs(send, `document.querySelector('[data-action="cancel-discard"]').click()`);
        await waitFor(
          () => evalJs(send, `!document.querySelector('[data-testid="trans-unsaved-confirm"]')`),
          "confirmation banner dismissed",
        );

        // Escape triggers inline confirmation banner, second Escape cancels confirmation without closing
        await send("Input.dispatchKeyEvent", { type: "keyDown", key: "Escape", code: "Escape" });
        await waitFor(
          () => evalJs(send, `Boolean(document.querySelector('[data-testid="trans-unsaved-confirm"]'))`),
          "unsaved close confirmation after Escape",
        );
        await send("Input.dispatchKeyEvent", { type: "keyDown", key: "Escape", code: "Escape" });
        await waitFor(
          () => evalJs(send, `!document.querySelector('[data-testid="trans-unsaved-confirm"]')`),
          "confirmation dismissed on second Escape",
        );
        assert.equal(await evalJs(send, `Boolean(document.querySelector("#trans-panel-body"))`), true);

        // Clicking preset while dirty shows inline switch confirmation banner
        await evalJs(
          send,
          `document.querySelector('[data-action="switch-session"][data-id="preset-jp"]').click()`,
        );
        const switchConfirmText = await waitFor(
          () =>
            evalJs(
              send,
              `document.querySelector('[data-testid="trans-unsaved-confirm"] span')?.textContent?.trim()`,
            ),
          "unsaved switch confirmation banner",
        );
        assert.equal(
          switchConfirmText,
          "未保存の翻訳設定変更があります。破棄してプリセットを切り替えますか？",
        );
        assert.equal(switchSessionCount, 0);

        // Capture screenshot of TranslationPanel unsaved confirmation banner
        if (process.env.SAVE_LAN_SCREENSHOTS === "1") {
          const shot = await send("Page.captureScreenshot", { format: "png" });
          writeFileSync("/tmp/lan-translation-unsaved-confirm.png", Buffer.from(shot.data, "base64"));
        }

        // Cancel switch confirmation, then test busy lock + 409 settings.stale reload
        await evalJs(send, `document.querySelector('[data-action="cancel-discard"]').click()`);
        await evalJs(send, `document.querySelector("#commit-trans-btn").click()`);
        await waitFor(
          () => evalJs(send, `Boolean(document.querySelector("#commit-trans-btn")?.disabled)`),
          "commit button disabled while busy",
        );

        // Verify every interactive control inside #trans-panel-body is disabled while busy
        const enabledControlsWhileBusy = await evalJs(
          send,
          `Array.from(document.querySelectorAll("#trans-panel-body button, #trans-panel-body input"))
            .filter((el) => !el.disabled)
            .map((el) => el.outerHTML.slice(0, 80))`,
        );
        assert.deepEqual(
          enabledControlsWhileBusy,
          [],
          `Expected all TranslationPanel body controls to be disabled while busy, found: ${JSON.stringify(enabledControlsWhileBusy)}`,
        );

        // Duplicate commit click while busy is ignored
        await evalJs(send, `document.querySelector("#commit-trans-btn").click()`);
        assert.equal(patchSettingsCount, 1);

        // Release 409 settings.stale response -> reloads latest settings & shows localized Japanese message
        releasePatchSettings();
        const staleMsg = await waitFor(
          () => evalJs(send, `document.querySelector("#trans-panel-body .alert-banner.error")?.textContent?.trim()`),
          "localized settings.stale banner",
        );
        assert.equal(
          staleMsg,
          "デスクトップ側で設定が更新されたため、最新の設定を再読み込みしました",
        );
        // After reload, draft is clean again
        assert.equal(
          await evalJs(send, `Boolean(document.querySelector('[data-testid="trans-unsaved-badge"]'))`),
          false,
        );

        // Confirm discard flow actually executes preset switch when confirmed
        await evalJs(
          send,
          `document.querySelector('[data-action="set-trans-mode"][data-val="off"]')?.click() || document.querySelector('[data-action="set-trans-mode"][data-val="disabled"]').click()`,
        );
        await waitFor(
          () => evalJs(send, `Boolean(document.querySelector('[data-testid="trans-unsaved-badge"]'))`),
          "unsaved badge after second edit",
        );
        await evalJs(
          send,
          `document.querySelector('[data-action="switch-session"][data-id="preset-jp"]').click()`,
        );
        await waitFor(
          () => evalJs(send, `Boolean(document.querySelector('[data-action="confirm-discard"]'))`),
          "confirm discard button visible",
        );
        await evalJs(send, `document.querySelector('[data-action="confirm-discard"]').click()`);
        await waitFor(() => switchSessionCount === 1, "preset switch request sent after confirm");
        await waitFor(
          () => evalJs(send, `!document.querySelector('[data-testid="trans-unsaved-badge"]')`),
          "unsaved badge cleared after preset switch",
        );

        // 6. Reload with all host sources disabled -> ViewSettingsPanel hides Source filter card
        hostConfigOverrides = {
          include_speaker: false,
          include_microphone: false,
          include_chatbox: false,
        };
        await send("Page.navigate", { url: `${baseUrl}/?nosources=1` });
        await waitFor(
          () => evalJs(send, `Boolean(document.querySelector('[data-panel="view"]'))`),
          "reload with all sources disabled",
        );
        await evalJs(send, `document.querySelector('[data-panel="view"]').click()`);
        await waitFor(
          () => evalJs(send, `Boolean(document.querySelector('.sheet-panel'))`),
          "view settings panel open with no sources",
        );
        const cardTitles = await evalJs(
          send,
          `Array.from(document.querySelectorAll('.sheet-panel .setting-card-title')).map((el) => el.textContent?.trim())`,
        );
        assert.equal(
          cardTitles.includes("表示ソース"),
          false,
          `Source filter card should be omitted when all sources are disabled; titles: ${JSON.stringify(cardTitles)}`,
        );

        if (process.env.SAVE_LAN_SCREENSHOTS === "1") {
          const shot = await send("Page.captureScreenshot", { format: "png" });
          writeFileSync("/tmp/lan-view-settings-no-sources.png", Buffer.from(shot.data, "base64"));
        }

        assert.deepEqual(exceptions, [], `Unexpected page exceptions: ${exceptions.join("; ")}`);
        await send("Browser.close").catch(() => {});
      });
    } finally {
      if (chrome?.proc) {
        chrome.proc.kill("SIGKILL");
      }
      if (server) {
        await new Promise((resolve) => server.close(resolve));
      }
      for (let i = 0; i < 5; i += 1) {
        try {
          rmSync(userDataDir, { recursive: true, force: true });
          break;
        } catch {
          await new Promise((r) => setTimeout(r, 100));
        }
      }
    }
  },
);
