import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { existsSync, mkdtempSync, rmSync } from "node:fs";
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

function makeSubtitle(id, overrides = {}) {
  return {
    id,
    source: "speaker",
    text: `Original subtitle line ${id}: testing continuous live conversation auto-scroll behavior.`,
    language: "en",
    created_at: "2026-12-29T03:00:00Z",
    speaker: { id: "spk-1", index: 0, display_name: "Alice" },
    translations: [
      {
        target_language: "zh-Hans",
        text: `第 ${id} 条对话译文内容：用于验证局域网副屏在实时滚动与异步高度变化时的置底跟随表现。`,
        source_language: "en",
      },
    ],
    ...overrides,
  };
}

test("LAN display stage and compact scroll mode stay pinned at bottom across bursts, ruby reflows, returns, and user input", {
  timeout: 45000,
  skip: !browser && "Chrome or Edge is required",
}, async () => {
  const userDataDir = mkdtempSync(join(tmpdir(), "vrcs-lan-scroll-chrome-"));
  let server;
  let browserProcess;
  let activeConversationId = "conv-1";
  let bootstrapSubtitles = Array.from({ length: 20 }, (_, i) => makeSubtitle(i + 1));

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
        res.end(JSON.stringify({
          conversation_id: activeConversationId,
          subtitles: bootstrapSubtitles,
          has_more: false,
          next_before_id: null,
          capture_state: {
            capture_requested: true,
            capture_running: true,
            microphone_capture_state: "running",
          },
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
          },
          ruby: {
            enabled: true,
            surface_enabled: true,
            dictionary_ready: true,
            font_scale: 0.55,
            script: "hiragana",
          },
          chatbox_state: {
            osc_enabled: true,
            unitext_feature_enabled: false,
            unitext_enabled: false,
            player_name: "Me",
            preferences: {
              follow_translation_settings: true,
              target_language: "en",
              send_mode: "bilingual",
              output_target: "osc",
              overflow_policy: "split",
            },
          },
          translation_state: {
            revision: "rev-1",
            translation_mode: "automatic",
            speaker_targets: [{ target_language: "zh-Hans", use_default_model: true }],
            microphone_targets: [{ target_language: "en", use_default_model: true }],
            supported_translation_languages: ["zh-Hans", "en", "ja"],
            language_presets: [],
            language_session: { kind: "global" },
          },
        }));
        return;
      }
      if (url.pathname === "/api/v1/ruby") {
        let body = "";
        for await (const chunk of req) body += chunk;
        const parsed = JSON.parse(body || "{}");
        const items = Array.isArray(parsed.items) ? parsed.items : [];
        await new Promise((r) => setTimeout(r, 80));
        res.writeHead(200, { "content-type": "application/json" });
        res.end(JSON.stringify({
          revision: 1,
          dictionary_ready: true,
          results: items.map((item) => ({
            has_ruby: true,
            runs: [{ k: "ruby", b: item.text, r: "ふりがな".repeat(6) }],
          })),
        }));
        return;
      }
      if (url.pathname === "/api/test/switch-conversation") {
        activeConversationId = "conv-2";
        bootstrapSubtitles = Array.from({ length: 20 }, (_, i) => makeSubtitle(200 + i + 1));
        res.writeHead(200, { "content-type": "application/json" });
        res.end(JSON.stringify({ ok: true }));
        return;
      }
      res.writeHead(404);
      res.end("not found");
    });

    await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
    const port = server.address().port;

    browserProcess = spawn(browser, [
      "--headless=new",
      "--no-sandbox",
      "--disable-gpu",
      "--remote-debugging-port=0",
      "--window-size=430,720",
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
      await send("Page.addScriptToEvaluateOnNewDocument", {
        source: `
          (() => {
            const sockets = [];
            class MockWebSocket {
              static CONNECTING = 0;
              static OPEN = 1;
              static CLOSING = 2;
              static CLOSED = 3;
              constructor(url) {
                this.url = url;
                this.readyState = MockWebSocket.CONNECTING;
                sockets.push(this);
                setTimeout(() => {
                  if (this.readyState !== MockWebSocket.CONNECTING) return;
                  this.readyState = MockWebSocket.OPEN;
                  this.onopen && this.onopen({});
                }, 10);
              }
              send() {}
              close() {
                this.readyState = MockWebSocket.CLOSED;
              }
            }
            window.WebSocket = MockWebSocket;
            window.__pushWs = (payload) => {
              const s = sockets[sockets.length - 1];
              if (!s || !s.onmessage) throw new Error("No active MockWebSocket");
              s.onmessage({ data: JSON.stringify(payload) });
            };
          })();
        `,
      });

      await send("Page.navigate", { url: `http://127.0.0.1:${port}/` });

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

      // Wait for bootstrap render & WebSocket open
      await evalAsync(`
        for (let i = 0; i < 60; i++) {
          if (document.querySelectorAll('#stage-list .message-group').length === 20) return;
          await new Promise((r) => setTimeout(r, 30));
        }
        throw new Error('Timed out waiting for initial LAN subtitles');
      `);

      const metricsExpr = `(() => {
        const s = document.getElementById('stage');
        const c = document.getElementById('compact-stack');
        const btn = document.querySelector('.scroll-latest-btn');
        return {
          stageTop: s.scrollTop,
          stageMax: Math.max(0, s.scrollHeight - s.clientHeight),
          stageGap: Math.max(0, s.scrollHeight - s.clientHeight - s.scrollTop),
          compactTop: c.scrollTop,
          compactMax: Math.max(0, c.scrollHeight - c.clientHeight),
          compactGap: Math.max(0, c.scrollHeight - c.clientHeight - c.scrollTop),
          btnText: btn ? btn.textContent.trim() : null,
        };
      })()`;

      // 1. Initial load is pinned at bottom
      const initial = await evalAsync(`
        await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
        return ${metricsExpr};
      `);
      assert.ok(initial.stageMax > 500, `Expected scrollable stage, got max=${initial.stageMax}`);
      assert.ok(initial.stageGap <= 2, `Expected initial bottom pin, got gap=${initial.stageGap}`);
      assert.equal(initial.btnText, null);

      // 2. Burst of tall (>64px) bubbles + streaming partials + translations stays pinned without flashing Jump-to-Latest
      const burst = await evalAsync(`
        let sawJumpBtn = false;
        const watch = new MutationObserver(() => {
          if (document.querySelector('.scroll-latest-btn')) sawJumpBtn = true;
        });
        watch.observe(document.getElementById('scroll-btn-host'), { childList: true, subtree: true });

        window.__pushWs({
          type: 'subtitle',
          subtitle: {
            id: 21,
            source: 'speaker',
            text: 'Tall message 21 '.repeat(12),
            language: 'en',
            created_at: '2026-12-29T03:01:00Z',
            translations: [{ target_language: 'zh-Hans', text: '这是一段非常长的双语翻译内容用于触发超过六十四像素的高度增量。'.repeat(4) }],
          },
        });
        await new Promise((r) => setTimeout(r, 25));
        window.__pushWs({
          type: 'partial',
          utterance_id: 'u-22',
          source: 'speaker',
          text: 'Streaming live recognition line '.repeat(10),
          language: 'en',
        });
        await new Promise((r) => setTimeout(r, 25));
        window.__pushWs({
          type: 'subtitle',
          utterance_id: 'u-22',
          subtitle: {
            id: 22,
            source: 'speaker',
            text: 'Finalized shorter message 22.',
            language: 'en',
            created_at: '2026-12-29T03:01:02Z',
            translations: [],
          },
        });
        await new Promise((r) => setTimeout(r, 20));
        window.__pushWs({ type: 'translation_started', subtitle_id: 22, target_language: 'zh-Hans' });
        await new Promise((r) => setTimeout(r, 20));
        window.__pushWs({
          type: 'translation_partial',
          subtitle_id: 22,
          target_language: 'zh-Hans',
          text: '流式译文增量不断换行撑高气泡高度。'.repeat(6),
        });
        await new Promise((r) => setTimeout(r, 20));
        window.__pushWs({
          type: 'translation_completed',
          subtitle_id: 22,
          translation: {
            target_language: 'zh-Hans',
            text: '最终译文完成并且高度再次增长，验证持续贴底跟随。'.repeat(5),
          },
        });
        await new Promise((r) => setTimeout(r, 120));
        watch.disconnect();
        return { sawJumpBtn, metrics: ${metricsExpr} };
      `);
      assert.equal(burst.sawJumpBtn, false, "Jump-to-Latest button must not flash during live auto-follow");
      assert.ok(burst.metrics.stageGap <= 2, `Expected bottom pin after burst, got gap=${burst.metrics.stageGap}`);

      // 3. Async Japanese Ruby arrival & font scale upgrade keep stage pinned at bottom via ResizeObserver
      const rubyAndScale = await evalAsync(`
        window.__pushWs({
          type: 'subtitle',
          subtitle: {
            id: 23,
            source: 'speaker',
            text: '日本語の漢字がたくさん含まれる長い文章を送信してルビ注音による高さ増加を確認します。'.repeat(3),
            language: 'ja',
            created_at: '2026-12-29T03:01:10Z',
            translations: [],
          },
        });
        await new Promise((r) => setTimeout(r, 260));
        const afterRuby = ${metricsExpr};

        document.querySelector('[data-action="open-panel"][data-panel="view"]').click();
        await new Promise((r) => setTimeout(r, 30));
        document.querySelector('[data-action="set-pref"][data-key="scale"][data-val="xl"]').click();
        document.querySelector('[data-action="close-panel"]').click();
        await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
        const afterScale = ${metricsExpr};

        // Restore md scale
        document.querySelector('[data-action="open-panel"][data-panel="view"]').click();
        await new Promise((r) => setTimeout(r, 30));
        document.querySelector('[data-action="set-pref"][data-key="scale"][data-val="md"]').click();
        document.querySelector('[data-action="close-panel"]').click();
        await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
        return { afterRuby, afterScale };
      `);
      assert.ok(rubyAndScale.afterRuby.stageGap <= 2, `Expected bottom pin after async Ruby reflow, got gap=${rubyAndScale.afterRuby.stageGap}`);
      assert.ok(rubyAndScale.afterScale.stageGap <= 2, `Expected bottom pin after font scale increase, got gap=${rubyAndScale.afterScale.stageGap}`);

      // 4. Touch jitter (< 8px) does not unpin, while real wheel-up pauses following and accumulates unread count;
      //    clicking Jump-to-Latest while another tall message arrives lands at the new bottom and stays pinned.
      const userScrollAndReturn = await evalAsync(`
        const stage = document.getElementById('stage');
        const mkTouch = (x, y) => new Touch({ identifier: 1, target: stage, clientX: x, clientY: y });
        stage.dispatchEvent(new TouchEvent('touchstart', { touches: [mkTouch(200, 300)], bubbles: true }));
        stage.dispatchEvent(new TouchEvent('touchmove', { touches: [mkTouch(200, 303)], bubbles: true }));
        stage.dispatchEvent(new TouchEvent('touchend', { touches: [], bubbles: true }));
        const afterJitter = ${metricsExpr};

        // Real upward wheel scroll
        stage.dispatchEvent(new WheelEvent('wheel', { deltaY: -240, bubbles: true, cancelable: true }));
        stage.scrollTop = Math.max(0, stage.scrollTop - 500);
        stage.dispatchEvent(new Event('scroll'));
        await new Promise((r) => requestAnimationFrame(r));
        const afterWheelUp = ${metricsExpr};
        const frozenTop = stage.scrollTop;

        // Push 2 new subtitles while paused
        window.__pushWs({
          type: 'subtitle',
          subtitle: {
            id: 24,
            source: 'speaker',
            text: 'Unread message 24 '.repeat(8),
            language: 'en',
            created_at: '2026-12-29T03:02:00Z',
            translations: [{ target_language: 'zh-Hans', text: '未读消息 24。'.repeat(4) }],
          },
        });
        window.__pushWs({
          type: 'subtitle',
          subtitle: {
            id: 25,
            source: 'speaker',
            text: 'Unread message 25 '.repeat(8),
            language: 'en',
            created_at: '2026-12-29T03:02:01Z',
            translations: [{ target_language: 'zh-Hans', text: '未读消息 25。'.repeat(4) }],
          },
        });
        await new Promise((r) => requestAnimationFrame(r));
        const whilePaused = { topDelta: Math.abs(stage.scrollTop - frozenTop), metrics: ${metricsExpr} };

        // Click Jump-to-Latest, then push another tall message mid-animation!
        document.querySelector('.scroll-latest-btn').click();
        await new Promise((r) => setTimeout(r, 40));
        window.__pushWs({
          type: 'subtitle',
          subtitle: {
            id: 26,
            source: 'speaker',
            text: 'Mid-return-animation tall message 26 '.repeat(12),
            language: 'en',
            created_at: '2026-12-29T03:02:02Z',
            translations: [{ target_language: 'zh-Hans', text: '返回动画中途到达的超长消息 26。'.repeat(6) }],
          },
        });
        await new Promise((r) => setTimeout(r, 480));
        const afterReturn = ${metricsExpr};

        // One more message after return to prove follow state stayed pinned
        window.__pushWs({
          type: 'subtitle',
          subtitle: {
            id: 27,
            source: 'speaker',
            text: 'Post-return message 27 '.repeat(10),
            language: 'en',
            created_at: '2026-12-29T03:02:03Z',
            translations: [{ target_language: 'zh-Hans', text: '返回底部后的后续消息 27。'.repeat(5) }],
          },
        });
        await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
        const afterPostReturn = ${metricsExpr};

        return { afterJitter, afterWheelUp, whilePaused, afterReturn, afterPostReturn };
      `);
      assert.equal(userScrollAndReturn.afterJitter.btnText, null, "Tiny touch jitter must not unpin");
      assert.ok(userScrollAndReturn.afterWheelUp.btnText, "Wheel up must show Jump-to-Latest button");
      assert.ok(userScrollAndReturn.whilePaused.topDelta <= 1, "New subtitles while paused must not yank scrollTop");
      assert.ok(userScrollAndReturn.whilePaused.metrics.btnText?.includes("(2)"), `Expected unread count (2), got ${userScrollAndReturn.whilePaused.metrics.btnText}`);
      assert.ok(userScrollAndReturn.afterReturn.stageGap <= 2, `Expected Jump-to-Latest to reach new bottom including mid-animation message, got gap=${userScrollAndReturn.afterReturn.stageGap}`);
      assert.equal(userScrollAndReturn.afterReturn.btnText, null);
      assert.ok(userScrollAndReturn.afterPostReturn.stageGap <= 2, `Expected follow to remain active after return, got gap=${userScrollAndReturn.afterPostReturn.stageGap}`);

      // 5. Landscape compact scroll mode stays pinned when opening composer & streaming, pauses on wheel up, and resumes on button click
      const compactCheck = await evalAsync(`
        document.querySelector('[data-action="enter-landscape"]').click();
        await new Promise((r) => setTimeout(r, 40));
        document.querySelector('[data-action="toggle-compact-scroll"]').click();
        await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));

        // Open compact chatbox (shrinks viewport height) and push a tall subtitle
        document.querySelector('[data-action="toggle-compact-chatbox"]').click();
        await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
        window.__pushWs({
          type: 'subtitle',
          subtitle: {
            id: 28,
            source: 'speaker',
            text: 'Compact scroll message 28 '.repeat(8),
            language: 'en',
            created_at: '2026-12-29T03:03:00Z',
            translations: [{ target_language: 'zh-Hans', text: '横屏滚动模式测试消息 28。'.repeat(4) }],
          },
        });
        await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
        const afterCompactBurst = ${metricsExpr};

        // Wheel up in compact scroll mode
        const stack = document.getElementById('compact-stack');
        stack.dispatchEvent(new WheelEvent('wheel', { deltaY: -200, bubbles: true, cancelable: true }));
        stack.scrollTop = Math.max(0, stack.scrollTop - 300);
        stack.dispatchEvent(new Event('scroll'));
        await new Promise((r) => requestAnimationFrame(r));
        const afterCompactWheelUp = ${metricsExpr};

        // Click Jump-to-Latest in compact scroll mode
        document.querySelector('.scroll-latest-btn').click();
        await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
        const afterCompactReturn = ${metricsExpr};

        document.querySelector('[data-action="exit-landscape"]').click();
        await new Promise((r) => setTimeout(r, 40));
        return { afterCompactBurst, afterCompactWheelUp, afterCompactReturn };
      `);
      assert.ok(compactCheck.afterCompactBurst.compactMax > 100, "Expected scrollable compact stack");
      assert.ok(compactCheck.afterCompactBurst.compactGap <= 2, `Expected compact scroll bottom pin after composer resize + burst, got gap=${compactCheck.afterCompactBurst.compactGap}`);
      assert.equal(compactCheck.afterCompactBurst.btnText, null);
      assert.ok(compactCheck.afterCompactWheelUp.btnText, "Expected Jump-to-Latest button in compact scroll mode after wheel up");
      assert.ok(compactCheck.afterCompactReturn.compactGap <= 2, `Expected compact stack at bottom after Jump-to-Latest, got gap=${compactCheck.afterCompactReturn.compactGap}`);
      assert.equal(compactCheck.afterCompactReturn.btnText, null);

      // 6. Conversation switch resets pinnedBottom back to true even if user was scrolled up
      const convSwitch = await evalAsync(`
        const stage = document.getElementById('stage');
        stage.dispatchEvent(new WheelEvent('wheel', { deltaY: -200, bubbles: true, cancelable: true }));
        stage.scrollTop = 100;
        stage.dispatchEvent(new Event('scroll'));
        await new Promise((r) => requestAnimationFrame(r));
        const beforeSwitch = ${metricsExpr};

        await fetch('/api/test/switch-conversation');
        window.__pushWs({ type: 'conversation_switched', conversation_id: 'conv-2' });
        for (let i = 0; i < 60; i++) {
          if (document.querySelector('[data-sub-id="220"]')) break;
          await new Promise((r) => setTimeout(r, 25));
        }
        await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
        const afterSwitch = ${metricsExpr};
        return { beforeSwitch, afterSwitch };
      `);
      assert.ok(convSwitch.beforeSwitch.btnText, "Should be unpinned before conversation switch");
      assert.ok(convSwitch.afterSwitch.stageGap <= 2, `Expected conversation switch to re-pin at bottom, got gap=${convSwitch.afterSwitch.stageGap}`);
      assert.equal(convSwitch.afterSwitch.btnText, null);
      assert.deepEqual(exceptions, [], `Unexpected page exceptions: ${JSON.stringify(exceptions)}`);
    });
  } finally {
    if (browserProcess) {
      browserProcess.kill("SIGKILL");
      await new Promise((resolve) => browserProcess.once("exit", resolve));
    }
    if (server) {
      await new Promise((resolve) => server.close(resolve));
    }
    try { rmSync(userDataDir, { recursive: true, force: true }); } catch {}
  }
});
