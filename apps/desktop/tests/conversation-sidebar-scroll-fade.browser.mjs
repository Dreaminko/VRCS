import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import test from "node:test";
import { build } from "esbuild";

const testDirectory = dirname(fileURLToPath(import.meta.url));
const browser = [process.env.PROGRAMFILES, process.env["PROGRAMFILES(X86)"], process.env.LOCALAPPDATA]
  .filter(Boolean).flatMap((root) => [
    join(root, "Google/Chrome/Application/chrome.exe"),
    join(root, "Microsoft/Edge/Application/msedge.exe"),
  ]).find(existsSync);

test("conversation sidebar shows transitional progressive blur fades on scrollable expanded and collapsed lists", {
  timeout: 45000,
  skip: !browser && "Chrome or Edge is required",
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
        import { ConversationSidebar } from './src/conversations/ConversationSidebar';
        import { publishConversationCatalog } from './src/conversations/conversation-store';
        import './src/styles.css';
        import './src/styles/app-shell.css';

        await i18next.use(initReactI18next).init({
          lng: 'en-US',
          resources: { 'en-US': { translation: en.translation } },
        });

        const makeConversations = (count) => Array.from({ length: count }, (_, idx) => {
          const updatedAt = idx === 0
            ? '2026-10-31T00:35:30Z'
            : idx === 1
              ? '2026-10-31T01:00:00Z'
              : new Date(Date.UTC(2026, 9, 31, 0, 50 - idx, 0)).toISOString();
          return {
            id: 'conv-' + idx,
            icon: 'message',
            custom_title: null,
            summary_title: null,
            automatic_title: 'Session ' + (idx + 1),
            title_status: 'idle',
            title_error: null,
            started_at: '2026-10-31T00:00:00Z',
            ended_at: idx === 0 ? null : updatedAt,
            updated_at: updatedAt,
            subtitle_count: idx + 1,
            active: idx === 0,
          };
        });

        const assert = (cond, msg) => {
          if (!cond) throw new Error(msg);
        };
        const nextFrames = () => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));

        const selected = [];
        const publishItems = (count) => {
          publishConversationCatalog({
            active_conversation_id: 'conv-0',
            conversations: makeConversations(count),
          });
        };
        function Harness({ initialCount }) {
          const [open, setOpen] = useState(true);
          window.__setSidebarOpen = (next) => flushSync(() => setOpen(next));
          window.__setConversationCount = (next) => flushSync(() => publishItems(next));
          return (
            <div
              className={\`app-shell live-shell \${open ? 'sidebar-open' : 'sidebar-collapsed'}\`}
              style={{ height: '520px', gridTemplateRows: 'minmax(0, 1fr)' }}
            >
              <div className="app-body">
                <ConversationSidebar
                  open={open}
                  activeId="conv-0"
                  selectedId="conv-0"
                  width={268}
                  onWidthChange={() => {}}
                  onResizeStateChange={() => {}}
                  onToggle={() => setOpen((v) => !v)}
                  onNew={() => {}}
                  onSelect={(id) => selected.push(id)}
                  onRename={() => {}}
                  onIconChange={() => {}}
                  onResetCustomization={() => {}}
                  onDelete={async () => {}}
                  onGenerateTitle={async () => {}}
                  titleConfigured={false}
                  onOpenTitleSettings={() => {}}
                />
              </div>
            </div>
          );
        }

        publishItems(2);
        const root = createRoot(document.getElementById('root'));
        flushSync(() => root.render(<Harness initialCount={2} />));
        await nextFrames();

        const getFadeStates = (viewportSelector) => {
          const sidebar = document.querySelector('.conversation-sidebar');
          assert(sidebar, 'Missing .conversation-sidebar');
          assert(getComputedStyle(sidebar).isolation === 'isolate', 'Sidebar must isolate backdrop root');
          const vp = document.querySelector(viewportSelector);
          assert(vp, 'Missing viewport: ' + viewportSelector);
          const vpStyle = getComputedStyle(vp);
          assert(vpStyle.overflow === 'hidden', 'Viewport must clip overflow: ' + viewportSelector);
          assert(vpStyle.borderBottomLeftRadius === '19px', 'Expected viewport bottom-left radius 19px, got: ' + vpStyle.borderBottomLeftRadius);
          assert(vpStyle.borderBottomRightRadius === '19px', 'Expected viewport bottom-right radius 19px, got: ' + vpStyle.borderBottomRightRadius);
          const topFade = vp.querySelector('.sidebar-scroll-fade-top');
          const bottomFade = vp.querySelector('.sidebar-scroll-fade-bottom');
          assert(topFade && bottomFade, 'Missing fade layers in ' + viewportSelector);
          assert(vp.querySelectorAll('.sidebar-scroll-fade').length === 2, 'Expected exactly 2 fade layers in ' + viewportSelector);
          for (const el of [topFade, bottomFade]) {
            const style = getComputedStyle(el);
            assert(style.pointerEvents === 'none', 'Fade layer must have pointer-events: none');
            assert(
              style.backgroundImage.includes('linear-gradient'),
              'Expected linear-gradient background-image, got: ' + style.backgroundImage,
            );
            assert(
              style.transitionProperty.includes('opacity'),
              'Expected opacity transition, got: ' + style.transitionProperty,
            );
          }
          const bottomStyle = getComputedStyle(bottomFade);
          assert(bottomStyle.borderBottomLeftRadius === '19px', 'Expected bottom fade left radius 19px, got: ' + bottomStyle.borderBottomLeftRadius);
          assert(bottomStyle.borderBottomRightRadius === '19px', 'Expected bottom fade right radius 19px, got: ' + bottomStyle.borderBottomRightRadius);
          const bottomHeight = bottomFade.getBoundingClientRect().height;
          assert(bottomHeight >= 19, 'Bottom fade height must be >= 19px to preserve corner curve, got: ' + bottomHeight);
          return {
            top: topFade.dataset.visible,
            bottom: bottomFade.dataset.visible,
          };
        };

        try {
          // 1. Short list (non-scrollable) in expanded and collapsed states
          let states = getFadeStates('.conversation-sidebar-list-viewport');
          assert(states.top === 'false' && states.bottom === 'false', 'Short expanded list should hide fades');

          window.__setSidebarOpen(false);
          await nextFrames();
          states = getFadeStates('.sidebar-rail-viewport');
          assert(states.top === 'false' && states.bottom === 'false', 'Short collapsed rail should hide fades');

          // 2. Long list (scrollable) in expanded state
          window.__setSidebarOpen(true);
          window.__setConversationCount(24);
          await nextFrames();

          const list = document.querySelector('.conversation-sidebar-list');
          assert(list && list.scrollHeight > list.clientHeight + 20, 'Expanded list must overflow');
          const resizeHandle = document.querySelector('.conversation-sidebar-resize-handle');
          assert(resizeHandle, 'Missing resize handle');
          const listRect = list.getBoundingClientRect();
          const resizeRect = resizeHandle.getBoundingClientRect();
          assert(resizeRect.left - listRect.right >= 1.5, 'Resize handle must not overlap list scrollbar');
          assert(
            document.elementFromPoint(listRect.right - 4, listRect.top + listRect.height / 2) === list,
            'List scrollbar must be directly hit-testable',
          );
          assert(
            document.elementFromPoint(resizeRect.left + resizeRect.width / 2, resizeRect.top + resizeRect.height / 2) === resizeHandle,
            'Resize handle must remain directly hit-testable',
          );
          assert(list.querySelectorAll('.conversation-group, h2').length === 0, 'Sidebar list must not render Current/Previous group headings');
          const renderedTitles = [...list.querySelectorAll('.conversation-item strong')].map((el) => el.textContent);
          assert(renderedTitles[0] === 'Session 2', 'Expected newest updated conversation first, got: ' + renderedTitles[0]);
          assert(renderedTitles[14] === 'Session 1', 'Expected active conversation sorted by updatedAt at index 14, got: ' + renderedTitles[14]);
          assert(renderedTitles[23] === 'Session 24', 'Expected oldest updated conversation last, got: ' + renderedTitles[23]);
          const activeDots = list.querySelectorAll('.conversation-button-title i[aria-label]');
          assert(activeDots.length === 1 && activeDots[0].closest('.conversation-item')?.querySelector('strong')?.textContent === 'Session 1', 'Active conversation keeps inline active dot');

          states = getFadeStates('.conversation-sidebar-list-viewport');
          assert(states.top === 'false', 'At top: top fade hidden');
          assert(states.bottom === 'true', 'At top: bottom fade visible');

          // Scroll to middle
          list.scrollTop = Math.round((list.scrollHeight - list.clientHeight) / 2);
          list.dispatchEvent(new Event('scroll'));
          await nextFrames();
          states = getFadeStates('.conversation-sidebar-list-viewport');
          assert(states.top === 'true' && states.bottom === 'true', 'In middle: both fades visible');

          // Scroll to bottom
          list.scrollTop = list.scrollHeight - list.clientHeight;
          list.dispatchEvent(new Event('scroll'));
          await nextFrames();
          states = getFadeStates('.conversation-sidebar-list-viewport');
          assert(states.top === 'true' && states.bottom === 'false', 'At bottom: only top fade visible');

          // Ensure items remain clickable beneath fade layers
          const topFadeRect = list.parentElement
            .querySelector('.sidebar-scroll-fade-top')
            .getBoundingClientRect();
          const hitEl = document.elementFromPoint(topFadeRect.left + 40, topFadeRect.top + 8);
          assert(hitEl && !hitEl.classList.contains('sidebar-scroll-fade'), 'Top fade must not intercept pointer hit-testing');

          const lastButton = list.querySelector('.conversation-item:last-child .conversation-button');
          assert(lastButton, 'Missing last conversation button');
          lastButton.click();
          assert(selected.includes('conv-23'), 'Clicking conversation item should work');

          // 3. Collapsed rail scrolling
          window.__setSidebarOpen(false);
          await nextFrames();
          const rail = document.querySelector('.sidebar-conversation-rail');
          assert(rail && rail.scrollHeight > rail.clientHeight + 20, 'Collapsed rail must overflow');
          const railButtons = [...rail.querySelectorAll('.sidebar-rail-conversation')];
          assert(railButtons[0]?.getAttribute('aria-label')?.includes('Session 2'), 'Collapsed rail must sort newest updatedAt first');
          assert(railButtons[14]?.querySelector('i[aria-label]'), 'Collapsed rail keeps inline active dot on active conversation at its sorted position');

          states = getFadeStates('.sidebar-rail-viewport');
          assert(states.top === 'false' && states.bottom === 'true', 'Collapsed rail at top: bottom fade visible');

          rail.scrollTop = Math.round((rail.scrollHeight - rail.clientHeight) / 2);
          rail.dispatchEvent(new Event('scroll'));
          await nextFrames();
          states = getFadeStates('.sidebar-rail-viewport');
          assert(states.top === 'true' && states.bottom === 'true', 'Collapsed rail in middle: both fades visible');

          rail.scrollTop = rail.scrollHeight - rail.clientHeight;
          rail.dispatchEvent(new Event('scroll'));
          await nextFrames();
          states = getFadeStates('.sidebar-rail-viewport');
          assert(states.top === 'true' && states.bottom === 'false', 'Collapsed rail at bottom: only top fade visible');

          // 4. Toggle back to expanded and verify re-measurement
          window.__setSidebarOpen(true);
          await nextFrames();
          states = getFadeStates('.conversation-sidebar-list-viewport');
          assert(states.top === 'false' && states.bottom === 'true', 'Re-expanded list resets to top scroll edge state');

          // 5. Verify continuous ramp progress & smooth opacity transition animation
          const waitMs = (ms) => new Promise((r) => setTimeout(r, ms));
          const listViewport = document.querySelector('.conversation-sidebar-list-viewport');
          const listFades = listViewport.querySelector('.sidebar-scroll-fades');
          const topFadeEl = listViewport.querySelector('.sidebar-scroll-fade-top');
          const animatedList = document.querySelector('.conversation-sidebar-list');

          // Scroll into middle of 28px ramp (threshold 2 + 14 = 16 -> progress 0.500)
          animatedList.scrollTop = 16;
          animatedList.dispatchEvent(new Event('scroll'));
          await waitMs(340);
          assert(listFades.style.getPropertyValue('--sidebar-fade-top') === '0.500', 'Expected mid-ramp CSS var 0.500');
          const midStyle = getComputedStyle(topFadeEl);
          const midOpacity = Number(midStyle.opacity);
          assert(midOpacity > 0.35 && midOpacity < 0.65, 'Expected mid-ramp opacity near 0.5, got: ' + midOpacity);

          // Return to 0 and let exit transition settle
          animatedList.scrollTop = 0;
          animatedList.dispatchEvent(new Event('scroll'));
          await waitMs(280);
          assert(getComputedStyle(topFadeEl).opacity === '0', 'Settled top=0 opacity must be 0');

          // Jump to full scroll and observe mid-transition interpolation before settling
          animatedList.scrollTop = 200;
          animatedList.dispatchEvent(new Event('scroll'));
          await waitMs(80);
          const animOpacity = Number(getComputedStyle(topFadeEl).opacity);
          assert(animOpacity > 0 && animOpacity < 1, 'Expected active enter transition opacity between 0 and 1, got: ' + animOpacity);
          await waitMs(320);
          assert(getComputedStyle(topFadeEl).opacity === '1', 'Settled full fade opacity must be 1');

          // 6. Verify large conversation catalog (> 50 items) virtualizes both expanded list and collapsed rail
          window.__setConversationCount(80);
          await nextFrames();
          assert(animatedList.dataset.virtualized === 'true', 'Expanded sidebar list should virtualize past 50 conversations');
          const virtualRowCount = animatedList.querySelectorAll('.conversation-item').length;
          assert(virtualRowCount > 0 && virtualRowCount < 40, 'Expanded virtualized sidebar should mount only a subset of rows, got: ' + virtualRowCount);

          window.__setSidebarOpen(false);
          await nextFrames();
          const virtualRail = document.querySelector('.sidebar-conversation-rail');
          assert(virtualRail && virtualRail.dataset.virtualized === 'true', 'Collapsed sidebar rail should virtualize past 50 conversations');
          const virtualRailCount = virtualRail.querySelectorAll('.sidebar-rail-conversation').length;
          assert(virtualRailCount > 0 && virtualRailCount < 40, 'Collapsed virtualized rail should mount only a subset of buttons, got: ' + virtualRailCount);

          // Restore 24-item expanded list for optional visual capture
          window.__setConversationCount(24);
          window.__setSidebarOpen(true);
          await nextFrames();
          const restoredList = document.querySelector('.conversation-sidebar-list');

          // Leave list scrolled slightly so both top/bottom fades are active for optional visual capture
          restoredList.scrollTop = 96;
          restoredList.dispatchEvent(new Event('scroll'));
          await waitMs(320);
          await nextFrames();

          document.getElementById('result').textContent = 'PASS';
        } catch (error) {
          document.getElementById('result').textContent = 'FAIL: ' + (error?.stack || error?.message || String(error));
        }
      `,
    },
    bundle: true,
    write: false,
    outfile: "conversation-sidebar-scroll-fade-test.js",
    format: "esm",
    platform: "browser",
    jsx: "automatic",
    define: { "import.meta.env.VITE_VRCS_SESSION_TOKEN": '""' },
  });

  const directory = mkdtempSync(join(testDirectory, ".conversation-sidebar-scroll-fade-"));
  let browserProcess, socket, send, server;
  try {
    const javascript = bundle.outputFiles.find((file) => file.path.endsWith(".js")).text;
    const stylesheet = bundle.outputFiles.find((file) => file.path.endsWith(".css")).text;
    const html = '<!doctype html><link rel="stylesheet" href="/test.css"><div id="root"></div><pre id="result">PENDING</pre>'
      + '<script>window.addEventListener("error", e => document.getElementById("result").textContent = "ERR: " + e.message); window.addEventListener("unhandledrejection", e => document.getElementById("result").textContent = "REJ: " + String(e.reason));</script>'
      + '<script type="module" src="/test.js"></script>';
    server = createServer((req, res) => {
      if (req.url === "/test.js") {
        res.writeHead(200, { "Content-Type": "application/javascript; charset=utf-8" });
        res.end(javascript);
      } else if (req.url === "/test.css") {
        res.writeHead(200, { "Content-Type": "text/css; charset=utf-8" });
        res.end(stylesheet);
      } else {
        res.writeHead(200, { "Content-Type": "text/html; charset=utf-8" });
        res.end(html);
      }
    });
    await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
    const { port } = server.address();
    const testUrl = `http://127.0.0.1:${port}/`;
    browserProcess = spawn(browser, [
      "--headless=new", "--no-sandbox", "--disable-gpu", "--disable-crash-reporter", "--no-first-run", "--disable-background-networking", "--disable-extensions",
      "--window-size=1180,760", "--remote-debugging-port=0",
      "--user-data-dir=" + join(directory, "profile"), "about:blank",
    ], { timeout: 30000, windowsHide: true });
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
    socket.addEventListener("message", (event) => {
      const response = JSON.parse(event.data);
      const request = pending.get(response.id);
      if (request) {
        pending.delete(response.id);
        response.error ? request.reject(new Error(response.error.message)) : request.resolve(response.result);
      }
    });
    const sendCdp = (method, params = {}, sessionId) => new Promise((resolve, reject) => {
      const requestId = ++id;
      pending.set(requestId, { resolve, reject });
      socket.send(JSON.stringify({ id: requestId, method, params, sessionId }));
    });
    send = sendCdp;
    const { targetInfos } = await send("Target.getTargets");
    const page = targetInfos.find((target) => target.type === "page");
    const { sessionId } = await send("Target.attachToTarget", { targetId: page.targetId, flatten: true });
    await send("Runtime.enable", {}, sessionId);
    await send("Page.enable", {}, sessionId);
    const errors = [];
    socket.addEventListener("message", (event) => {
      const msg = JSON.parse(event.data);
      if (msg.method === "Runtime.exceptionThrown") {
        errors.push(JSON.stringify(msg.params.exceptionDetails));
      } else if (msg.method === "Runtime.consoleAPICalled" && msg.params.type === "error") {
        errors.push(msg.params.args.map((a) => a.value ?? a.description).join(" "));
      }
    });
    await send("Page.navigate", { url: testUrl }, sessionId);
    let outcome;
    for (let attempt = 0; attempt < 250; attempt++) {
      const response = await send("Runtime.evaluate", {
        expression: "document.getElementById('result')?.textContent",
        returnByValue: true,
      }, sessionId);
      outcome = response.result?.value;
      if (outcome && outcome !== "PENDING") break;
      await new Promise((resolve) => setTimeout(resolve, 60));
    }
    assert.equal(outcome, "PASS", errors.join("\n"));
    if (process.env.SIDEBAR_FADE_SCREENSHOT_PATH) {
      if (process.env.SIDEBAR_FADE_THEME === "dark") {
        await send("Runtime.evaluate", {
          expression: `new Promise((resolve) => {
            document.documentElement.dataset.theme = 'dark';
            setTimeout(() => requestAnimationFrame(() => requestAnimationFrame(resolve)), 240);
          })`,
          awaitPromise: true,
        }, sessionId);
      }
      const boxResp = await send("Runtime.evaluate", {
        expression: `(() => {
          const r = document.querySelector('.conversation-sidebar')?.getBoundingClientRect();
          return r ? { x: Math.max(0, r.left - 8), y: Math.max(0, r.top - 8), width: r.width + 16, height: r.height + 16 } : null;
        })()`,
        returnByValue: true,
      }, sessionId);
      const clip = boxResp.result?.value;
      const shot = await send("Page.captureScreenshot", {
        format: "png",
        ...(clip ? { clip: { ...clip, scale: 2 } } : {}),
      }, sessionId);
      mkdirSync(dirname(process.env.SIDEBAR_FADE_SCREENSHOT_PATH), { recursive: true });
      writeFileSync(process.env.SIDEBAR_FADE_SCREENSHOT_PATH, Buffer.from(shot.data, "base64"));
    }
  } finally {
    if (socket?.readyState === WebSocket.OPEN && send) {
      await send("Browser.close").catch(() => undefined);
      socket.close();
    } else {
      socket?.close();
    }
    server?.close();
    if (browserProcess?.pid && browserProcess.exitCode === null) {
      const exited = new Promise((resolve) => browserProcess.once("exit", resolve));
      const timeout = setTimeout(() => {
        if (browserProcess.exitCode === null) browserProcess.kill();
      }, 2000);
      await exited;
      clearTimeout(timeout);
    }
    try {
      rmSync(directory, { recursive: true, force: true, maxRetries: 15, retryDelay: 200 });
    } catch {
      // Ignore transient Windows file lock on headless browser profile cleanup.
    }
  }
});
