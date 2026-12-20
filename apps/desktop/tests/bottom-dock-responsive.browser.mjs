import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import test from "node:test";
import { build } from "esbuild";

const testDirectory = dirname(fileURLToPath(import.meta.url));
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

const screenshotDir = process.env.CAPTURE_SCREENSHOTS_DIR || "";

test("BottomDock stays within viewport bounds, exposes accessible overflow menu at <=480px, keeps chatboxButtonRef valid, and Settings local device grids do not overflow at 320px", {
  timeout: 45000,
  skip: !browser && "Chrome or Edge is required",
}, async () => {
  const bundle = await build({
    stdin: {
      resolveDir: join(testDirectory, ".."),
      loader: "tsx",
      contents: String.raw`
        import React, { useRef, useState } from 'react';
        import { createRoot } from 'react-dom/client';
        import { flushSync } from 'react-dom';
        import i18next from 'i18next';
        import { initReactI18next } from 'react-i18next';
        import en from './src/i18n/locales/en-US.json';
        import { BottomDock } from './src/shell/BottomDock';
        import { Select } from './src/settings/SettingsControls';
        import './src/styles.css';
        import './src/styles/app-shell.css';

        await i18next.use(initReactI18next).init({
          lng: 'en-US',
          resources: { 'en-US': { translation: en.translation } },
        });

        const calls = [];
        let setHarnessState;
        let chatboxRef;

        function Harness() {
          const ref = useRef(null);
          chatboxRef = ref;
          const [state, setState] = useState({
            mode: 'dock',
            sidebarState: 'sidebar-collapsed',
            networkCaptureVisible: true,
            chatboxOpen: false,
            page: 'live',
          });
          setHarnessState = (patch) => flushSync(() => setState((prev) => ({ ...prev, ...patch })));

          if (state.mode === 'settings') {
            return (
              <div className="app-shell">
                <div className="window-chrome" />
                <div className="app-body">
                  <div className="workspace-frame">
                    <div className="app-scroll-region">
                      <div className="workspace workspace-settings">
                        <div className="settings-surface">
                          <div className="local-models-section">
                            <div className="local-model-category">
                              <section className="model-section">
                                <div className="section-heading">
                                  <div><h3>Local GPU acceleration</h3></div>
                                  <button type="button" className="secondary-button">Refresh</button>
                                </div>
                                <div className="local-gpu-select-row">
                                  <Select
                                    label="Default GPU"
                                    value="auto"
                                    options={[
                                      { value: 'auto', label: 'Auto (NVIDIA GeForce RTX 4090 Laptop GPU)' },
                                      { value: 'cpu', label: 'CPU' },
                                    ]}
                                    disabled={false}
                                    onChange={() => {}}
                                  />
                                </div>
                              </section>
                            </div>
                            <div className="local-model-category">
                              <section className="model-section">
                                <div className="section-heading">
                                  <div><h3>Local translation device</h3></div>
                                </div>
                                <div className="local-translation-device-grid">
                                  <Select
                                    label="Compute device"
                                    value="auto"
                                    options={[
                                      { value: 'auto', label: 'Auto select' },
                                      { value: 'gpu', label: 'Vulkan GPU' },
                                      { value: 'cpu', label: 'CPU' },
                                    ]}
                                    disabled={false}
                                    onChange={() => {}}
                                  />
                                  <Select
                                    label="Target GPU"
                                    value="follow"
                                    options={[
                                      { value: 'follow', label: 'Follow global default GPU setting' },
                                      { value: 'gpu0', label: 'NVIDIA GeForce RTX 4090 Laptop GPU' },
                                    ]}
                                    disabled={false}
                                    onChange={() => {}}
                                  />
                                </div>
                              </section>
                            </div>
                          </div>
                        </div>
                      </div>
                    </div>
                  </div>
                </div>
              </div>
            );
          }

          return (
            <div className={'app-shell live-shell ' + state.sidebarState}>
              <div className="window-chrome" />
              <div className="app-body">
                <div className="workspace-frame">
                  <div className="app-scroll-region">
                    <div className="workspace workspace-live">
                      <div className="conversation-stage">
                        <div className="message-group">
                          <div className="message-card">
                            <p>Narrow viewport responsive dock verification</p>
                          </div>
                        </div>
                      </div>
                    </div>
                  </div>
                </div>
              </div>
              <BottomDock
                learningAvailable={true}
                chatboxAvailable={true}
                page={state.page}
                running={false}
                captureDisabled={false}
                networkCaptureVisible={state.networkCaptureVisible}
                networkCaptureRunning={false}
                networkCaptureDisabled={false}
                chatboxOpen={state.chatboxOpen}
                chatboxDisabled={false}
                chatboxButtonRef={ref}
                onPageChange={(next) => {
                  calls.push('page:' + next);
                  setState((prev) => ({ ...prev, page: next }));
                }}
                onCompact={() => calls.push('compact')}
                onChatbox={() => {
                  calls.push('chatbox');
                  setState((prev) => ({ ...prev, chatboxOpen: !prev.chatboxOpen }));
                }}
                onCapture={() => calls.push('capture')}
                onNetworkCapture={() => calls.push('network')}
                onVision={() => calls.push('vision')}
                visionDisabled={false}
              />
            </div>
          );
        }

        const root = createRoot(document.getElementById('root'));
        flushSync(() => root.render(<Harness />));

        window.__dockHarness = {
          setState: (patch) => setHarnessState(patch),
          getCalls: () => [...calls],
          clearCalls: () => { calls.length = 0; },
          getChatboxRefInfo: () => {
            const el = chatboxRef?.current ?? null;
            if (!el) return null;
            const r = el.getBoundingClientRect();
            return {
              connected: el.isConnected,
              tagName: el.tagName,
              ariaLabel: el.getAttribute('aria-label'),
              isOverflowTrigger: el.classList.contains('dock-overflow-trigger'),
              width: r.width,
              height: r.height,
            };
          },
          measureDock: () => {
            const dock = document.querySelector('.bottom-dock');
            const rect = dock.getBoundingClientRect();
            const dockStyle = getComputedStyle(dock);
            const buttons = Array.from(dock.querySelectorAll(':scope > .dock-button')).map((b) => {
              const br = b.getBoundingClientRect();
              return {
                label: b.getAttribute('aria-label'),
                width: br.width,
                height: br.height,
                expanded: b.getAttribute('aria-expanded'),
                isOverflow: b.classList.contains('dock-overflow-trigger'),
              };
            });
            const popover = dock.querySelector('.dock-overflow-popover');
            const popoverRect = popover ? popover.getBoundingClientRect() : null;
            return {
              innerWidth: window.innerWidth,
              left: rect.left,
              right: rect.right,
              width: rect.width,
              centerOffset: Math.abs((rect.left + rect.right) / 2 - window.innerWidth / 2),
              overflowX: dockStyle.overflowX,
              overflowY: dockStyle.overflowY,
              buttons,
              popover: popoverRect ? {
                left: popoverRect.left,
                right: popoverRect.right,
                top: popoverRect.top,
                bottom: popoverRect.bottom,
                itemLabels: Array.from(popover.querySelectorAll('[role="menuitem"]')).map((el) => el.textContent.trim()),
              } : null,
            };
          },
          measureSettingsGrids: () => {
            const grids = ['.local-gpu-select-row', '.local-translation-device-grid'].map((selector) => {
              const el = document.querySelector(selector);
              const rect = el.getBoundingClientRect();
              const childOverflows = Array.from(el.children).filter((child) => {
                const cr = child.getBoundingClientRect();
                return cr.left < -0.5 || cr.right > window.innerWidth + 0.5;
              }).length;
              return {
                selector,
                clientWidth: el.clientWidth,
                scrollWidth: el.scrollWidth,
                left: rect.left,
                right: rect.right,
                childOverflows,
              };
            });
            return {
              innerWidth: window.innerWidth,
              docScrollWidth: document.documentElement.scrollWidth,
              grids,
            };
          },
        };
        document.getElementById('ready').textContent = 'READY';
      `,
    },
    bundle: true,
    format: "esm",
    write: false,
    jsx: "automatic",
    outdir: "out",
  });

  const jsFile = bundle.outputFiles.find((file) => file.path.endsWith(".js"));
  const cssFile = bundle.outputFiles.find((file) => file.path.endsWith(".css"));
  const directory = mkdtempSync(join(testDirectory, ".bottom-dock-responsive-"));
  const html = join(directory, "index.html");
  writeFileSync(
    html,
    `<!doctype html><html data-theme="dark"><head><meta charset="utf-8"><style>${cssFile?.text ?? ""}\nhtml,body,#root{height:100%;margin:0;}</style></head><body><div id="root"></div><pre id="ready" hidden>PENDING</pre><script>window.addEventListener("error", e => { document.getElementById("ready").textContent = "ERROR: " + (e.error?.stack ?? e.message); }); window.addEventListener("unhandledrejection", e => { document.getElementById("ready").textContent = "ERROR: " + (e.reason?.stack ?? e.reason); });</script><script type="module">${jsFile.text.replace(/<\/script/gi, "<\\/script")}</script></body></html>`,
  );

  let browserProcess;
  let socket;
  try {
    browserProcess = spawn(browser, [
      "--headless=new",
      "--no-sandbox",
      "--disable-gpu",
      "--no-first-run",
      "--disable-background-networking",
      "--disable-extensions",
      "--window-size=680,720",
      "--remote-debugging-port=0",
      "--user-data-dir=" + join(directory, "profile"),
      "about:blank",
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
    const send = (method, params = {}, sessionId) => new Promise((resolve, reject) => {
      const requestId = ++id;
      pending.set(requestId, { resolve, reject });
      socket.send(JSON.stringify({ id: requestId, method, params, sessionId }));
    });

    const { targetInfos } = await send("Target.getTargets");
    const page = targetInfos.find((target) => target.type === "page");
    const { sessionId } = await send("Target.attachToTarget", { targetId: page.targetId, flatten: true });

    const setViewport = async (width, height = 640) => {
      await send("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 1, mobile: false }, sessionId);
      await new Promise((resolve) => setTimeout(resolve, 60));
    };

    const evaluate = async (expression) => {
      const response = await send("Runtime.evaluate", {
        expression,
        returnByValue: true,
        awaitPromise: true,
      }, sessionId);
      if (response.exceptionDetails) {
        throw new Error(response.exceptionDetails.exception?.description ?? response.exceptionDetails.text);
      }
      return response.result?.value;
    };

    const captureScreenshot = async (filename) => {
      if (!screenshotDir) return;
      mkdirSync(screenshotDir, { recursive: true });
      const { data } = await send("Page.captureScreenshot", { format: "png" }, sessionId);
      writeFileSync(join(screenshotDir, filename), Buffer.from(data, "base64"));
    };

    await setViewport(680, 640);
    await send("Page.navigate", { url: pathToFileURL(html).href }, sessionId);

    const deadline = Date.now() + 15000;
    while (Date.now() < deadline) {
      const ready = await evaluate("document.getElementById('ready')?.textContent");
      if (ready === "READY") break;
      await new Promise((resolve) => setTimeout(resolve, 40));
    }
    assert.equal(await evaluate("document.getElementById('ready')?.textContent"), "READY");

    // 1. Check bounding box within 12px of viewport edges at 320, 380, 480, 495, 680
    //    in both sidebar-open and sidebar-collapsed states with 7 and 8 buttons.
    for (const width of [320, 380, 480, 495, 680]) {
      await setViewport(width, 640);
      for (const sidebarState of ["sidebar-open", "sidebar-collapsed"]) {
        for (const networkCaptureVisible of [false, true]) {
          await evaluate(`window.__dockHarness.setState({ mode: 'dock', sidebarState: ${JSON.stringify(sidebarState)}, networkCaptureVisible: ${networkCaptureVisible} })`);
          await new Promise((resolve) => setTimeout(resolve, 30));
          const m = await evaluate("window.__dockHarness.measureDock()");
          assert.equal(m.innerWidth, width);
          assert.ok(m.left >= 12, `width=${width} ${sidebarState} net=${networkCaptureVisible}: left=${m.left} < 12`);
          assert.ok(width - m.right >= 12, `width=${width} ${sidebarState} net=${networkCaptureVisible}: right margin=${width - m.right} < 12`);
          assert.ok(m.centerOffset <= 2, `width=${width} ${sidebarState}: dock not centered (offset=${m.centerOffset})`);
          assert.equal(m.overflowX, "visible", "bottom-dock must not use overflow-x clipping");
          assert.equal(m.overflowY, "visible", "bottom-dock must not clip tooltips vertically");

          if (width <= 480) {
            assert.equal(m.buttons.length, 5, `width=${width}: expected 5 visible dock buttons in compact mode`);
            assert.ok(m.buttons.some((b) => b.isOverflow), `width=${width}: expected overflow trigger button`);
            for (const btn of m.buttons) {
              assert.ok(btn.width >= 40 && btn.height >= 40, `compact button too small: ${btn.width}x${btn.height}`);
            }
          } else {
            const expectedCount = networkCaptureVisible ? 8 : 7;
            assert.equal(m.buttons.length, expectedCount, `width=${width}: expected ${expectedCount} dock buttons`);
            for (const btn of m.buttons) {
              assert.ok(btn.width >= 44 && btn.height >= 44, `standard button too small: ${btn.width}x${btn.height}`);
            }
          }
        }
      }
      if (width === 495) {
        await captureScreenshot("dock-495px-collapsed.png");
      }
    }

    // 2. Test overflow popover at 320px: click open, keyboard nav, Escape dismissal, action trigger, tooltip visibility
    await setViewport(320, 640);
    await evaluate(`window.__dockHarness.setState({ mode: 'dock', sidebarState: 'sidebar-collapsed', networkCaptureVisible: true, chatboxOpen: false })`);
    await evaluate("window.__dockHarness.clearCalls()");

    // Verify chatboxButtonRef points to mounted overflow trigger in compact mode
    const compactRef = await evaluate("window.__dockHarness.getChatboxRefInfo()");
    assert.ok(compactRef?.connected && compactRef.isOverflowTrigger, "chatboxButtonRef must stay valid on overflow trigger at <=480px");

    // Verify focus tooltip on visible dock button is unclipped
    await evaluate("document.querySelector('.bottom-dock > .dock-button').focus()");
    const tooltipCheck = await evaluate(`(() => {
      const btn = document.querySelector('.bottom-dock > .dock-button');
      const after = getComputedStyle(btn, '::after');
      return { content: after.content, position: after.position };
    })()`);
    assert.ok(tooltipCheck.content && tooltipCheck.content !== "none", "dock button tooltip content must be present");

    // Open overflow popover by clicking trigger
    await evaluate("document.querySelector('.dock-overflow-trigger').click()");
    await new Promise((resolve) => setTimeout(resolve, 40));
    const openMeasure = await evaluate("window.__dockHarness.measureDock()");
    assert.ok(openMeasure.popover, "overflow popover should open on trigger click");
    assert.deepEqual(openMeasure.popover.itemLabels, [
      "Floating subtitles",
      "Chatbox message",
      "Visual Q&A",
      "Start network capture",
    ]);
    assert.ok(openMeasure.popover.left >= 12, `popover left clipped at 320px: ${openMeasure.popover.left}`);
    assert.ok(320 - openMeasure.popover.right >= 12, `popover right clipped at 320px: ${320 - openMeasure.popover.right}`);
    assert.ok(openMeasure.popover.bottom < 640 - 60, "popover should render above the dock");

    await captureScreenshot("dock-320px-overflow-open.png");

    // Verify keyboard navigation inside menu (ArrowDown, ArrowUp, Escape)
    const focusedAfterOpen = await evaluate("document.activeElement?.textContent?.trim()");
    assert.equal(focusedAfterOpen, "Floating subtitles");

    await send("Input.dispatchKeyEvent", { type: "keyDown", key: "ArrowDown", code: "ArrowDown" }, sessionId);
    await send("Input.dispatchKeyEvent", { type: "keyUp", key: "ArrowDown", code: "ArrowDown" }, sessionId);
    assert.equal(await evaluate("document.activeElement?.textContent?.trim()"), "Chatbox message");

    await send("Input.dispatchKeyEvent", { type: "keyDown", key: "End", code: "End" }, sessionId);
    await send("Input.dispatchKeyEvent", { type: "keyUp", key: "End", code: "End" }, sessionId);
    assert.equal(await evaluate("document.activeElement?.textContent?.trim()"), "Start network capture");

    await send("Input.dispatchKeyEvent", { type: "keyDown", key: "Escape", code: "Escape" }, sessionId);
    await send("Input.dispatchKeyEvent", { type: "keyUp", key: "Escape", code: "Escape" }, sessionId);
    await new Promise((resolve) => setTimeout(resolve, 30));
    assert.equal(await evaluate("document.querySelector('.dock-overflow-popover')"), null, "Escape should close overflow popover");
    assert.equal(
      await evaluate("document.activeElement?.classList.contains('dock-overflow-trigger')"),
      true,
      "Escape should return focus to overflow trigger",
    );

    // Reopen and click a secondary action -> callback fires and popover closes
    await evaluate("document.querySelector('.dock-overflow-trigger').click()");
    await new Promise((resolve) => setTimeout(resolve, 30));
    await evaluate(`Array.from(document.querySelectorAll('[role="menuitem"]')).find((el) => el.textContent.includes('Visual Q&A')).click()`);
    await new Promise((resolve) => setTimeout(resolve, 30));
    assert.equal(await evaluate("document.querySelector('.dock-overflow-popover')"), null, "clicking action should close popover");
    assert.deepEqual(await evaluate("window.__dockHarness.getCalls()"), ["vision"]);

    // 3. Resize 320px -> 680px -> 320px and verify chatboxButtonRef transitions cleanly
    await evaluate("document.querySelector('.dock-overflow-trigger').click()");
    await setViewport(680, 640);
    assert.equal(await evaluate("document.querySelector('.dock-overflow-popover')"), null, "resizing above 480px should close overflow popover");
    const wideRef = await evaluate("window.__dockHarness.getChatboxRefInfo()");
    assert.ok(wideRef?.connected && !wideRef.isOverflowTrigger && wideRef.ariaLabel === "Chatbox message", "chatboxButtonRef should move to inline Chatbox button above 480px");

    await setViewport(380, 640);
    const compactRefAgain = await evaluate("window.__dockHarness.getChatboxRefInfo()");
    assert.ok(compactRefAgain?.connected && compactRefAgain.isOverflowTrigger, "chatboxButtonRef should return to overflow trigger at <=480px");

    // 4. Settings local GPU & translation device grids at 320px: zero horizontal overflow
    await setViewport(320, 640);
    await evaluate(`window.__dockHarness.setState({ mode: 'settings' })`);
    await new Promise((resolve) => setTimeout(resolve, 50));
    const settingsMeasure = await evaluate("window.__dockHarness.measureSettingsGrids()");
    assert.ok(settingsMeasure.docScrollWidth <= 320, `document overflowed horizontally at 320px: scrollWidth=${settingsMeasure.docScrollWidth}`);
    for (const grid of settingsMeasure.grids) {
      assert.ok(grid.scrollWidth <= grid.clientWidth + 1, `${grid.selector} overflowed: scrollWidth=${grid.scrollWidth} > clientWidth=${grid.clientWidth}`);
      assert.ok(grid.left >= 0 && grid.right <= 320.5, `${grid.selector} outside 320px viewport: [${grid.left}, ${grid.right}]`);
      assert.equal(grid.childOverflows, 0, `${grid.selector} had overflowing children`);
    }

    await captureScreenshot("settings-local-grids-320px.png");

    await send("Browser.close");
  } finally {
    socket?.close();
    if (browserProcess?.pid && browserProcess.exitCode === null) {
      browserProcess.kill("SIGKILL");
      await new Promise((resolve) => browserProcess.exitCode !== null ? resolve() : browserProcess.once("exit", resolve));
    }
    try {
      rmSync(directory, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
    } catch {
      // Ignore transient Chrome profile lock cleanup errors on exit.
    }
  }
});
