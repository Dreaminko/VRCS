import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { existsSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import test from "node:test";
import { build } from "esbuild";

const testDirectory = dirname(fileURLToPath(import.meta.url));
const browser = [
  "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
  "/Applications/Chromium.app/Contents/MacOS/Chromium",
  "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
  "/usr/bin/google-chrome",
  "/usr/bin/chromium",
  "/usr/bin/chromium-browser",
  ...[process.env.PROGRAMFILES, process.env["PROGRAMFILES(X86)"], process.env.LOCALAPPDATA]
    .filter(Boolean).flatMap(root => [
      join(root, "Google/Chrome/Application/chrome.exe"),
      join(root, "Microsoft/Edge/Application/msedge.exe"),
    ]),
].find(existsSync);

test("scrollbar thumb at top position is clickable/draggable below window chrome without regressing chrome controls or layout", {
  timeout: 45000,
  skip: !browser && "No installed Chrome or Edge executable was found.",
}, async t => {
  const bundle = await build({
    stdin: {
      resolveDir: join(testDirectory, ".."),
      loader: "tsx",
      contents: `
        import React, { useState } from 'react';
        import { createRoot } from 'react-dom/client';
        import { flushSync } from 'react-dom';
        import './src/styles.css';
        import './src/styles/app-shell.css';

        let setPlatformState;
        function App() {
          const [platform, setPlatform] = useState(undefined);
          setPlatformState = setPlatform;
          const isMac = platform === 'macos';
          return (
            <div className="app-shell live-shell sidebar-collapsed" style={{ width: 900, height: 560 }}>
              <header
                className="window-chrome window-chrome-has-center"
                data-platform={platform}
                data-tauri-drag-region=""
              >
                {isMac ? (
                  <div className="window-chrome-left" data-tauri-drag-region="">
                    <div className="window-actions">
                      <button type="button" className="window-close" aria-label="Close">×</button>
                      <button type="button" className="window-minimize" aria-label="Minimize">−</button>
                      <button type="button" className="window-maximize" aria-label="Maximize">□</button>
                    </div>
                    <div className="window-drag-region" data-tauri-drag-region="" />
                  </div>
                ) : (
                  <div className="window-drag-region" data-tauri-drag-region="" />
                )}
                <div className="window-chrome-center">
                  <div style={{ width: 280, height: 34, borderRadius: 999, background: 'var(--surface)' }}>Search</div>
                </div>
                <div className="window-chrome-right" data-tauri-drag-region="">
                  <div className="window-drag-region" data-tauri-drag-region="" />
                  {!isMac && (
                    <div className="window-actions">
                      <button type="button" className="window-minimize" aria-label="Minimize">−</button>
                      <button type="button" className="window-maximize" aria-label="Maximize">□</button>
                      <button type="button" className="window-close" aria-label="Close">×</button>
                    </div>
                  )}
                </div>
              </header>
              <div className="app-body">
                <div className="workspace-frame">
                  <div className="app-scroll-region app-scroll-region-live">
                    <main className="workspace workspace-live">
                      {Array.from({ length: 80 }, (_, index) => (
                        <div key={index} style={{ padding: '12px 16px', marginBottom: 8, borderRadius: 10, background: 'var(--surface)' }}>
                          Message row #{index + 1} — verifying scrollbar top-position hit target and hover interaction.
                        </div>
                      ))}
                    </main>
                  </div>
                </div>
              </div>
            </div>
          );
        }

        const root = createRoot(document.getElementById('root'));
        flushSync(() => root.render(<App />));
        const region = () => document.querySelector('.app-scroll-region');
        const chrome = () => document.querySelector('.window-chrome');

        window.fixture = {
          setPlatform(platform) {
            flushSync(() => setPlatformState(platform));
            region().scrollTop = 0;
          },
          resetScroll() {
            region().scrollTop = 0;
          },
          metrics() {
            const r = region();
            const c = chrome();
            const regionRect = r.getBoundingClientRect();
            const chromeRect = c.getBoundingClientRect();
            const closeBtn = c.querySelector('.window-close')?.getBoundingClientRect() ?? null;
            const dragRegion = c.querySelector('.window-drag-region')?.getBoundingClientRect() ?? null;
            return {
              scrollTop: r.scrollTop,
              scrollHeight: r.scrollHeight,
              clientHeight: r.clientHeight,
              offsetWidth: r.offsetWidth,
              clientWidth: r.clientWidth,
              scrollbarWidth: r.offsetWidth - r.clientWidth,
              regionRect: { left: regionRect.left, top: regionRect.top, right: regionRect.right, bottom: regionRect.bottom },
              chromeRect: { left: chromeRect.left, top: chromeRect.top, right: chromeRect.right, bottom: chromeRect.bottom },
              closeBtn: closeBtn ? { x: closeBtn.left + closeBtn.width / 2, y: closeBtn.top + closeBtn.height / 2 } : null,
              dragRegion: dragRegion ? { x: dragRegion.left + dragRegion.width / 2, y: dragRegion.top + dragRegion.height / 2 } : null,
            };
          },
          hitTest(x, y) {
            const el = document.elementFromPoint(x, y);
            return el ? el.className : null;
          },
        };
      `,
    },
    bundle: true,
    write: false,
    outfile: "scrollbar-interaction-test.js",
    format: "esm",
    platform: "browser",
    jsx: "automatic",
  });

  const directory = mkdtempSync(join(testDirectory, ".scrollbar-browser-"));
  let browserProcess;
  let socket;
  try {
    const javascript = bundle.outputFiles.find(file => file.path.endsWith(".js")).text;
    const stylesheet = bundle.outputFiles.find(file => file.path.endsWith(".css")).text;
    const html = join(directory, "test.html");
    writeFileSync(
      html,
      '<!doctype html><style>' + stylesheet
      + '</style><div id="root" style="width:900px;height:560px"></div><script type="module">'
      + javascript.replace(/<\/script/gi, "<\\/script") + "</script>",
    );

    browserProcess = spawn(browser, [
      "--headless=new",
      "--no-sandbox",
      "--remote-debugging-port=0",
      "--disable-gpu",
      "--no-first-run",
      "--disable-background-networking",
      "--disable-extensions",
      "--window-size=1000,700",
      "--user-data-dir=" + join(directory, "profile"),
      pathToFileURL(html).href,
    ], { timeout: 40000, windowsHide: true });

    const endpoint = await new Promise((resolve, reject) => {
      let stderr = "";
      browserProcess.once("error", reject);
      browserProcess.once("exit", code => reject(new Error("Browser exited: " + code + " " + stderr)));
      browserProcess.stderr.on("data", chunk => {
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
    socket.addEventListener("message", event => {
      const response = JSON.parse(event.data);
      const request = pending.get(response.id);
      if (request) {
        pending.delete(response.id);
        response.error ? request.reject(new Error(response.error.message)) : request.resolve(response.result);
      }
    });

    const send = (method, params = {}, sessionId) => new Promise((resolve, reject) => {
      const requestId = ++id;
      pending.set(requestId, { resolve, reject });
      socket.send(JSON.stringify({ id: requestId, method, params, sessionId }));
    });

    const { targetInfos } = await send("Target.getTargets");
    const page = targetInfos.find(target => target.type === "page");
    const { sessionId } = await send("Target.attachToTarget", { targetId: page.targetId, flatten: true });
    await send("Runtime.enable", {}, sessionId);

    const evaluate = async expression => {
      const { result, exceptionDetails } = await send("Runtime.evaluate", {
        expression,
        awaitPromise: true,
        returnByValue: true,
      }, sessionId);
      if (exceptionDetails) throw new Error(exceptionDetails.exception?.description ?? exceptionDetails.text);
      return result.value;
    };
    const input = (method, params) => send(`Input.${method}`, params, sessionId);

    // Wait for fixture to be ready
    const deadline = Date.now() + 10000;
    while (Date.now() < deadline) {
      if (await evaluate("Boolean(window.fixture)")) break;
      await new Promise(resolve => setTimeout(resolve, 25));
    }

    await t.test("default (Windows/Linux) chrome: top-positioned thumb is hit-testable and draggable below chrome, with zero hover reflow", async () => {
      await evaluate("fixture.setPlatform(undefined)");
      const before = await evaluate("fixture.metrics()");
      assert.equal(before.scrollbarWidth, 12, `Expected 12px scrollbar gutter, got ${before.scrollbarWidth}`);
      assert.equal(before.scrollTop, 0);
      assert.ok(before.scrollHeight > before.clientHeight * 3, "Expected overflowing scroll container");

      // Top of the scrollbar track starts at chromeRect.bottom + 6px; thumb center is around +18px below chrome.
      const thumbX = before.regionRect.right - 6;
      const thumbY = before.chromeRect.bottom + 18;

      const hitTarget = await evaluate(`fixture.hitTest(${thumbX}, ${thumbY})`);
      assert.match(String(hitTarget), /\bapp-scroll-region\b/, `Expected scrollbar top thumb to hit .app-scroll-region, got: ${hitTarget}`);

      // Hovering over the scrollbar must not cause horizontal layout shift.
      await input("dispatchMouseEvent", { type: "mouseMoved", x: thumbX, y: thumbY });
      const hovered = await evaluate("fixture.metrics()");
      assert.equal(hovered.clientWidth, before.clientWidth, "Hovering scrollbar must not shift content width");

      // Drag the top-positioned thumb downward and verify it scrolls the container.
      await input("dispatchMouseEvent", { type: "mousePressed", x: thumbX, y: thumbY, button: "left", buttons: 1, clickCount: 1 });
      await new Promise(resolve => setTimeout(resolve, 40));
      await input("dispatchMouseEvent", { type: "mouseMoved", x: thumbX, y: thumbY + 180, button: "left", buttons: 1 });
      await new Promise(resolve => setTimeout(resolve, 40));
      await input("dispatchMouseEvent", { type: "mouseReleased", x: thumbX, y: thumbY + 180, button: "left", buttons: 0, clickCount: 1 });

      const afterDrag = await evaluate("fixture.metrics()");
      assert.ok(afterDrag.scrollTop > 100, `Expected dragging top scrollbar thumb to scroll container, got scrollTop=${afterDrag.scrollTop}`);

      // Verify window chrome buttons and drag region remain hit-testable.
      const closeHit = await evaluate(`fixture.hitTest(${before.closeBtn.x}, ${before.closeBtn.y})`);
      assert.match(String(closeHit), /\bwindow-close\b/, `Expected window close button to stay hit-testable, got: ${closeHit}`);
      const dragHit = await evaluate(`fixture.hitTest(${before.dragRegion.x}, ${before.dragRegion.y})`);
      assert.match(String(dragHit), /\bwindow-drag-region\b/, `Expected window drag region to stay hit-testable, got: ${dragHit}`);
    });

    await t.test("macOS chrome: top-positioned thumb is hit-testable and draggable below right-side drag region", async () => {
      await evaluate("fixture.setPlatform('macos')");
      const before = await evaluate("fixture.metrics()");
      assert.equal(before.scrollTop, 0);

      const thumbX = before.regionRect.right - 6;
      const thumbY = before.chromeRect.bottom + 18;

      const hitTarget = await evaluate(`fixture.hitTest(${thumbX}, ${thumbY})`);
      assert.match(String(hitTarget), /\bapp-scroll-region\b/, `Expected macOS scrollbar top thumb to hit .app-scroll-region, got: ${hitTarget}`);

      await input("dispatchMouseEvent", { type: "mousePressed", x: thumbX, y: thumbY, button: "left", buttons: 1, clickCount: 1 });
      await new Promise(resolve => setTimeout(resolve, 40));
      await input("dispatchMouseEvent", { type: "mouseMoved", x: thumbX, y: thumbY + 180, button: "left", buttons: 1 });
      await new Promise(resolve => setTimeout(resolve, 40));
      await input("dispatchMouseEvent", { type: "mouseReleased", x: thumbX, y: thumbY + 180, button: "left", buttons: 0, clickCount: 1 });

      const afterDrag = await evaluate("fixture.metrics()");
      assert.ok(afterDrag.scrollTop > 100, `Expected dragging top scrollbar thumb on macOS to scroll container, got scrollTop=${afterDrag.scrollTop}`);
    });
  } finally {
    socket?.close();
    if (browserProcess) {
      browserProcess.kill();
      await new Promise(resolve => (browserProcess.exitCode !== null ? resolve() : browserProcess.once("exit", resolve)));
    }
    rmSync(directory, { recursive: true, force: true, maxRetries: 5, retryDelay: 50 });
  }
});
