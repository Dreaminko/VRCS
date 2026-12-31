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

function parseAlpha(colorString) {
  const rgbaMatch = colorString.match(/rgba\(\s*\d+\s*,\s*\d+\s*,\s*\d+\s*,\s*([0-9.]+)\s*\)/i);
  if (rgbaMatch) return Number.parseFloat(rgbaMatch[1]);
  if (/^rgb\(/i.test(colorString)) return 1;
  return Number.NaN;
}

test("scrollbar thumb at top position is clickable/draggable below window chrome and smoothly animates on hover", {
  timeout: 60000,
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
        import { installScrollbarProximityHover } from './src/shared/scrollbar-proximity';
        import './src/styles.css';
        import './src/styles/app-shell.css';
        import './src/styles/dictionary.css';
        import './src/styles/compact.css';

        installScrollbarProximityHover();

        let setPlatformState;
        let setSceneState;
        function App() {
          const [platform, setPlatform] = useState(undefined);
          const [scene, setScene] = useState('shell');
          setPlatformState = setPlatform;
          setSceneState = setScene;
          const isMac = platform === 'macos';
          if (scene === 'variants') {
            return (
              <div style={{ display: 'flex', gap: 24, padding: 24, width: 900, height: 560, background: 'var(--canvas)' }}>
                <div style={{ width: 260, height: 320, display: 'flex', flexDirection: 'column', background: 'var(--surface)', borderRadius: 12, padding: 12 }}>
                  <div className="dictionary-scroll" style={{ height: '100%' }}>
                    {Array.from({ length: 40 }, (_, i) => (
                      <div key={i} style={{ padding: '6px 8px' }}>Dictionary entry #{i + 1}</div>
                    ))}
                  </div>
                </div>
                <div style={{ width: 260, height: 320, display: 'flex', flexDirection: 'column', background: 'var(--surface)', borderRadius: 12, padding: 12 }}>
                  <div className="compact-subtitle-stack compact-scrollable" id="compact-solid" style={{ height: '100%' }}>
                    {Array.from({ length: 40 }, (_, i) => (
                      <div key={i} style={{ padding: '6px 8px' }}>Compact subtitle #{i + 1}</div>
                    ))}
                  </div>
                </div>
                <div className="compact-root-transparent" style={{ width: 260, height: 320, display: 'flex', flexDirection: 'column', background: '#18202c', borderRadius: 12, padding: 12 }}>
                  <div className="compact-subtitle-stack compact-scrollable" id="compact-transparent" style={{ height: '100%' }}>
                    {Array.from({ length: 40 }, (_, i) => (
                      <div key={i} style={{ padding: '6px 8px', color: '#fff' }}>Transparent subtitle #{i + 1}</div>
                    ))}
                  </div>
                </div>
              </div>
            );
          }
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
                      <div className="non-scrollable-card" style={{ padding: '12px 16px', marginBottom: 8, borderRadius: 10, background: 'var(--surface)' }}>
                        Non-scrollable header card for verifying zero scrollbar transitions on non-scrollable elements.
                      </div>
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
            if (region()) region().scrollTop = 0;
          },
          setScene(scene) {
            flushSync(() => setSceneState(scene));
          },
          setTheme(theme) {
            if (!theme || theme === 'light') {
              document.documentElement.removeAttribute('data-theme');
            } else {
              document.documentElement.dataset.theme = theme;
            }
          },
          setReducedMotion(enabled) {
            if (enabled) {
              document.documentElement.dataset.reducedMotion = 'true';
            } else {
              document.documentElement.removeAttribute('data-reduced-motion');
            }
          },
          resetScroll() {
            if (region()) region().scrollTop = 0;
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
          elementMetrics(selector) {
            const el = document.querySelector(selector);
            const rect = el.getBoundingClientRect();
            const style = getComputedStyle(el);
            return {
              offsetWidth: el.offsetWidth,
              clientWidth: el.clientWidth,
              scrollbarWidth: el.offsetWidth - el.clientWidth,
              rect: { left: rect.left, top: rect.top, right: rect.right, bottom: rect.bottom },
              inset: style.getPropertyValue('--scrollbar-thumb-inset').trim(),
              color: style.getPropertyValue('--scrollbar-thumb-color').trim(),
              transitionDuration: style.getPropertyValue('--scrollbar-transition-duration').trim(),
              scrollbarHover: el.getAttribute('data-scrollbar-hover'),
              transitionProperty: style.transitionProperty,
            };
          },
          sampleTransition(selector, durationMs = 260) {
            return new Promise(resolve => {
              const el = document.querySelector(selector);
              const samples = [];
              const start = performance.now();
              function tick() {
                const style = getComputedStyle(el);
                const animations = el.getAnimations().map(a => a.transitionProperty).filter(Boolean);
                samples.push({
                  t: Math.round(performance.now() - start),
                  inset: Number.parseFloat(style.getPropertyValue('--scrollbar-thumb-inset')),
                  color: style.getPropertyValue('--scrollbar-thumb-color').trim(),
                  animations,
                });
                if (performance.now() - start < durationMs) {
                  requestAnimationFrame(tick);
                } else {
                  resolve(samples);
                }
              }
              requestAnimationFrame(tick);
            });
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
    ], { timeout: 55000, windowsHide: true });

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
      await evaluate("fixture.setScene('shell'); fixture.setPlatform(undefined); fixture.setTheme('light'); fixture.setReducedMotion(false);");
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

    await t.test("global scrollbar stays thin in content center and smoothly animates ONLY near scrollbar edge, respecting themes", async () => {
      await evaluate("fixture.setScene('shell'); fixture.setPlatform(undefined); fixture.setTheme('light'); fixture.setReducedMotion(false);");
      // Move mouse outside scroll region and wait for rest state to settle.
      await input("dispatchMouseEvent", { type: "mouseMoved", x: 950, y: 650 });
      await new Promise(resolve => setTimeout(resolve, 260));

      const rest = await evaluate("fixture.elementMetrics('.app-scroll-region')");
      assert.equal(rest.inset, "4px", `Expected 4px rest inset, got ${rest.inset}`);
      assert.ok(Math.abs(parseAlpha(rest.color) - 0.22) < 0.02, `Expected rest alpha ~0.22, got ${rest.color}`);

      // Moving mouse into the center of the main window / scroll container must keep scrollbar thin with NO animation.
      const centerSamplePromise = evaluate("fixture.sampleTransition('.app-scroll-region', 220)");
      await input("dispatchMouseEvent", { type: "mouseMoved", x: rest.rect.left + 200, y: rest.rect.top + 200 });
      const centerSamples = await centerSamplePromise;
      assert.equal(
        centerSamples.some(s => s.animations.some(prop => prop.startsWith("--scrollbar-thumb-"))),
        false,
        `Expected NO scrollbar transition when hovering content center, samples: ${JSON.stringify(centerSamples.slice(0, 6))}`,
      );
      const centerMetrics = await evaluate("fixture.elementMetrics('.app-scroll-region')");
      assert.equal(centerMetrics.inset, "4px", `Expected scrollbar to remain at 4px rest inset in content center, got ${centerMetrics.inset}`);
      assert.ok(Math.abs(parseAlpha(centerMetrics.color) - 0.22) < 0.02, `Expected scrollbar to remain at rest alpha ~0.22 in content center, got ${centerMetrics.color}`);
      assert.notEqual(centerMetrics.scrollbarHover, "true", "Expected data-scrollbar-hover not to be true in content center");

      // Non-scrollable elements must never run --scrollbar-thumb-* transitions on hover.
      const cardRect = (await evaluate("fixture.elementMetrics('.non-scrollable-card')")).rect;
      const nonScrollableSamplePromise = evaluate("fixture.sampleTransition('.non-scrollable-card', 180)");
      await input("dispatchMouseEvent", { type: "mouseMoved", x: cardRect.left + 80, y: cardRect.top + 12 });
      const nonScrollableSamples = await nonScrollableSamplePromise;
      assert.equal(
        nonScrollableSamples.some(s => s.animations.some(prop => prop.startsWith("--scrollbar-thumb-"))),
        false,
        `Expected non-scrollable element to have zero --scrollbar-thumb-* transitions, samples: ${JSON.stringify(nonScrollableSamples.slice(0, 6))}`,
      );
      const nonScrollableMetrics = await evaluate("fixture.elementMetrics('.non-scrollable-card')");
      assert.equal(nonScrollableMetrics.scrollbarHover, null, "Non-scrollable element should not receive data-scrollbar-hover");

      // Hovering top-right window close button must NOT thicken the scrollbar.
      const shellMetrics = await evaluate("fixture.metrics()");
      await input("dispatchMouseEvent", { type: "mouseMoved", x: shellMetrics.closeBtn.x, y: shellMetrics.closeBtn.y });
      await new Promise(resolve => setTimeout(resolve, 80));
      const afterCloseHover = await evaluate("fixture.elementMetrics('.app-scroll-region')");
      assert.equal(afterCloseHover.inset, "4px", "Hovering window chrome close button must not thicken scrollbar");

      // Move mouse near the scrollbar edge (within proximity band) and verify smooth frame-by-frame interpolation.
      const nearScrollbarX = rest.rect.right - 18;
      const nearScrollbarY = rest.rect.top + 200;
      const hoverSamplePromise = evaluate("fixture.sampleTransition('.app-scroll-region', 280)");
      await input("dispatchMouseEvent", { type: "mouseMoved", x: nearScrollbarX, y: nearScrollbarY });
      const hoverSamples = await hoverSamplePromise;

      const sawInsetTransition = hoverSamples.some(s => s.animations.includes("--scrollbar-thumb-inset"));
      const sawColorTransition = hoverSamples.some(s => s.animations.includes("--scrollbar-thumb-color"));
      assert.ok(sawInsetTransition, `Expected running CSS transition on --scrollbar-thumb-inset, samples: ${JSON.stringify(hoverSamples.slice(0, 6))}`);
      assert.ok(sawColorTransition, `Expected running CSS transition on --scrollbar-thumb-color, samples: ${JSON.stringify(hoverSamples.slice(0, 6))}`);

      const intermediateInset = hoverSamples.some(s => s.inset > 2.05 && s.inset < 3.95);
      const intermediateAlpha = hoverSamples.some(s => {
        const alpha = parseAlpha(s.color);
        return alpha > 0.24 && alpha < 0.82;
      });
      assert.ok(intermediateInset, `Expected intermediate interpolated inset between 2px and 4px, got: ${hoverSamples.map(s => s.inset).join(", ")}`);
      assert.ok(intermediateAlpha, `Expected intermediate interpolated color alpha between 0.22 and 0.84, got: ${hoverSamples.map(s => s.color).join(", ")}`);

      const settledHover = await evaluate("fixture.elementMetrics('.app-scroll-region')");
      assert.equal(settledHover.inset, "2px", `Expected settled hover inset 2px, got ${settledHover.inset}`);
      assert.ok(Math.abs(parseAlpha(settledHover.color) - 0.84) < 0.02, `Expected settled hover alpha ~0.84, got ${settledHover.color}`);
      assert.equal(settledHover.clientWidth, rest.clientWidth, "Smooth hover expansion must not reflow content width");

      // While dragging the scrollbar thumb, drifting horizontally back over content keeps it thickened until release.
      const thumbX = rest.rect.right - 6;
      const thumbY = shellMetrics.chromeRect.bottom + 24;
      await input("dispatchMouseEvent", { type: "mouseMoved", x: thumbX, y: thumbY });
      await input("dispatchMouseEvent", { type: "mousePressed", x: thumbX, y: thumbY, button: "left", buttons: 1, clickCount: 1 });
      await input("dispatchMouseEvent", { type: "mouseMoved", x: rest.rect.left + 200, y: thumbY + 80, button: "left", buttons: 1 });
      await new Promise(resolve => setTimeout(resolve, 60));
      const duringDrag = await evaluate("fixture.elementMetrics('.app-scroll-region')");
      assert.equal(duringDrag.scrollbarHover, "true", "Expected scrollbar to stay thickened while dragging even if pointer drifts horizontally");
      await input("dispatchMouseEvent", { type: "mouseReleased", x: rest.rect.left + 200, y: thumbY + 80, button: "left", buttons: 0, clickCount: 1 });
      await new Promise(resolve => setTimeout(resolve, 260));
      const afterDragRelease = await evaluate("fixture.elementMetrics('.app-scroll-region')");
      assert.equal(afterDragRelease.inset, "4px", "Expected scrollbar to return to 4px rest after releasing drag away from scrollbar");

      // Move back near scrollbar, then move back into content center and verify smooth return interpolation.
      await input("dispatchMouseEvent", { type: "mouseMoved", x: nearScrollbarX, y: nearScrollbarY });
      await new Promise(resolve => setTimeout(resolve, 260));
      const leaveSamplePromise = evaluate("fixture.sampleTransition('.app-scroll-region', 280)");
      await input("dispatchMouseEvent", { type: "mouseMoved", x: rest.rect.left + 200, y: rest.rect.top + 200 });
      const leaveSamples = await leaveSamplePromise;
      assert.ok(leaveSamples.some(s => s.inset > 2.05 && s.inset < 3.95), `Expected intermediate inset on leaving scrollbar edge, got: ${leaveSamples.map(s => s.inset).join(", ")}`);

      const settledRest = await evaluate("fixture.elementMetrics('.app-scroll-region')");
      assert.equal(settledRest.inset, "4px");

      // Verify Dark and OLED theme scrollbar colors.
      for (const theme of ["dark", "oled"]) {
        await evaluate(`fixture.setTheme('${theme}')`);
        await new Promise(resolve => setTimeout(resolve, 260));
        const themedRest = await evaluate("fixture.elementMetrics('.app-scroll-region')");
        assert.match(themedRest.color, /^rgba\(63,\s*185,\s*236,/, `Expected ${theme} theme scrollbar color token, got ${themedRest.color}`);
        assert.ok(Math.abs(parseAlpha(themedRest.color) - 0.20) < 0.02, `Expected ${theme} rest alpha ~0.20, got ${themedRest.color}`);
      }
      await evaluate("fixture.setTheme('light')");
    });

    await t.test("dictionary and compact scrollbars stay thin in content center and smoothly animate near scrollbar edge with 10px hit targets", async () => {
      await evaluate("fixture.setScene('variants'); fixture.setTheme('light'); fixture.setReducedMotion(false);");
      await input("dispatchMouseEvent", { type: "mouseMoved", x: 5, y: 5 });
      await new Promise(resolve => setTimeout(resolve, 260));

      for (const { selector, restAlpha, hoverAlpha } of [
        { selector: ".dictionary-scroll", restAlpha: 0.22, hoverAlpha: 0.68 },
        { selector: "#compact-solid", restAlpha: 0.22, hoverAlpha: 0.84 },
        { selector: "#compact-transparent", restAlpha: 0.24, hoverAlpha: 0.84 },
      ]) {
        const before = await evaluate(`fixture.elementMetrics('${selector}')`);
        assert.equal(before.scrollbarWidth, 10, `Expected 10px scrollbar gutter on ${selector}, got ${before.scrollbarWidth}`);
        assert.equal(before.inset, "3px", `Expected 3px rest inset on ${selector}, got ${before.inset}`);
        assert.ok(Math.abs(parseAlpha(before.color) - restAlpha) < 0.02, `Expected rest alpha ~${restAlpha} on ${selector}, got ${before.color}`);

        // Hovering content center of the container must keep scrollbar in rest state.
        await input("dispatchMouseEvent", { type: "mouseMoved", x: before.rect.left + 40, y: before.rect.top + 80 });
        await new Promise(resolve => setTimeout(resolve, 80));
        const inContent = await evaluate(`fixture.elementMetrics('${selector}')`);
        assert.equal(inContent.inset, "3px", `Hovering content center of ${selector} must keep 3px rest inset, got ${inContent.inset}`);
        assert.ok(Math.abs(parseAlpha(inContent.color) - restAlpha) < 0.02, `Hovering content center of ${selector} must keep rest alpha ~${restAlpha}, got ${inContent.color}`);

        // Approaching the right scrollbar edge smoothly animates directly to 1px inset and full hover alpha.
        const samplePromise = evaluate(`fixture.sampleTransition('${selector}', 280)`);
        await input("dispatchMouseEvent", { type: "mouseMoved", x: before.rect.right - 14, y: before.rect.top + 80 });
        const samples = await samplePromise;
        assert.ok(samples.some(s => s.inset > 1.05 && s.inset < 2.95), `Expected smooth inset interpolation on ${selector}, got: ${samples.map(s => s.inset).join(", ")}`);

        const after = await evaluate(`fixture.elementMetrics('${selector}')`);
        assert.equal(after.inset, "1px", `Expected 1px hover inset on ${selector}, got ${after.inset}`);
        assert.ok(Math.abs(parseAlpha(after.color) - hoverAlpha) < 0.02, `Expected hover alpha ~${hoverAlpha} on ${selector}, got ${after.color}`);
        assert.equal(after.clientWidth, before.clientWidth, `Hovering ${selector} must not cause horizontal reflow`);

        await input("dispatchMouseEvent", { type: "mouseMoved", x: 5, y: 5 });
        await new Promise(resolve => setTimeout(resolve, 260));
      }
    });

    await t.test("reduced motion disables scrollbar hover transition delay", async () => {
      await evaluate("fixture.setScene('shell'); fixture.setTheme('light'); fixture.setReducedMotion(true);");
      await input("dispatchMouseEvent", { type: "mouseMoved", x: 950, y: 650 });
      await new Promise(resolve => setTimeout(resolve, 50));

      const rest = await evaluate("fixture.elementMetrics('.app-scroll-region')");
      assert.equal(rest.transitionDuration, "0ms", `Expected 0ms scrollbar transition duration under app reduced motion, got ${rest.transitionDuration}`);
      assert.equal(rest.inset, "4px");

      await input("dispatchMouseEvent", { type: "mouseMoved", x: rest.rect.right - 14, y: rest.rect.top + 160 });
      // On the very next animation frame (after rAF proximity flush), reduced-motion scrollbar should already be at 2px with no multi-frame lag.
      const nextFrame = await evaluate(`new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(() => resolve(fixture.elementMetrics('.app-scroll-region')))))`);
      assert.equal(nextFrame.inset, "2px", `Expected immediate snap to 2px under app reduced motion, got ${nextFrame.inset}`);
      assert.ok(Math.abs(parseAlpha(nextFrame.color) - 0.84) < 0.02, `Expected immediate snap to hover alpha under app reduced motion, got ${nextFrame.color}`);

      // Also verify OS-level @media (prefers-reduced-motion: reduce).
      await evaluate("fixture.setReducedMotion(false);");
      await send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-reduced-motion", value: "reduce" }] }, sessionId);
      await input("dispatchMouseEvent", { type: "mouseMoved", x: 950, y: 650 });
      await new Promise(resolve => setTimeout(resolve, 50));
      const mediaRest = await evaluate("fixture.elementMetrics('.app-scroll-region')");
      assert.equal(mediaRest.transitionDuration, "0ms", `Expected 0ms scrollbar transition duration under prefers-reduced-motion: reduce, got ${mediaRest.transitionDuration}`);
      await input("dispatchMouseEvent", { type: "mouseMoved", x: mediaRest.rect.right - 14, y: mediaRest.rect.top + 160 });
      const mediaNext = await evaluate(`new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(() => resolve(fixture.elementMetrics('.app-scroll-region')))))`);
      assert.equal(mediaNext.inset, "2px", `Expected immediate snap to 2px under prefers-reduced-motion: reduce, got ${mediaNext.inset}`);
      await send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-reduced-motion", value: "no-preference" }] }, sessionId);
    });
  } finally {
    socket?.close();
    if (browserProcess) {
      browserProcess.kill();
      await new Promise(resolve => (browserProcess.exitCode !== null ? resolve() : browserProcess.once("exit", resolve)));
      await new Promise(resolve => setTimeout(resolve, 100));
    }
    try {
      rmSync(directory, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
    } catch {
      // Ignore transient profile lock races on headless Chrome teardown.
    }
  }
});
