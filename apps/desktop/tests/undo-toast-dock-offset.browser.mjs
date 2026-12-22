import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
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

test("UndoToast viewport clears BottomDock in desktop shell and reverts to 24px in modal, compact, and onboarding views", {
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
        import { ModalDialog } from './src/shared/ui/ModalDialog';
        import { UndoToastProvider, useUndoToast } from './src/shared/ui/UndoToast';
        import './src/styles.css';
        import './src/styles/app-shell.css';

        await i18next.use(initReactI18next).init({
          lng: 'en-US',
          resources: { 'en-US': { translation: en.translation } },
        });

        const events = [];
        let setHarnessState;
        let triggerToast;
        let dismissToast;

        function HarnessInner() {
          const chatboxButtonRef = useRef(null);
          const returnFocusRef = useRef(null);
          const { showUndoToast, dismissUndoToast } = useUndoToast();
          const [state, setState] = useState({
            mode: 'desktop',
            modalOpen: false,
            warningOpen: false,
            shellHidden: false,
            page: 'settings',
          });

          setHarnessState = (patch) => flushSync(() => setState((prev) => ({ ...prev, ...patch })));
          triggerToast = (message = 'Deleted translation route "Japanese -> English"') => {
            flushSync(() => {
              showUndoToast({
                message,
                durationMs: 60000,
                onUndo: () => events.push('undo'),
              });
            });
          };
          dismissToast = () => flushSync(() => dismissUndoToast());

          return (
            <>
              {state.mode === 'desktop' && (
                <div className="app-shell" hidden={state.shellHidden}>
                  <div className="window-chrome" />
                  <div className="app-body">
                    <div className="workspace-frame">
                      <div className="app-scroll-region app-scroll-region-settings">
                        <div className="workspace workspace-settings">
                          <section className="settings-card">
                            <h2>Translation routes</h2>
                            <p>Delete a route and verify undo toast clears the floating bottom dock.</p>
                          </section>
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
                    networkCaptureVisible={false}
                    networkCaptureRunning={false}
                    networkCaptureDisabled={false}
                    chatboxOpen={false}
                    chatboxDisabled={false}
                    chatboxButtonRef={chatboxButtonRef}
                    onPageChange={(next) => {
                      events.push('page:' + next);
                      setState((prev) => ({ ...prev, page: next }));
                    }}
                    onCompact={() => events.push('compact')}
                    onChatbox={() => events.push('chatbox')}
                    onCapture={() => events.push('capture')}
                    onNetworkCapture={() => events.push('network')}
                    onVision={() => events.push('vision')}
                    visionDisabled={false}
                  />
                </div>
              )}

              {state.mode === 'compact' && (
                <div className="compact-root">
                  <div style={{ padding: 24 }}>Compact overlay mode (no BottomDock)</div>
                </div>
              )}

              {state.mode === 'onboarding' && (
                <div className="app-shell onboarding-shell">
                  <div style={{ padding: 24 }}>Onboarding flow (no BottomDock)</div>
                </div>
              )}

              <ModalDialog
                open={state.modalOpen}
                label="Glossary entries"
                saving={false}
                returnFocusRef={returnFocusRef}
                onClose={() => setState((prev) => ({ ...prev, modalOpen: false }))}
              >
                <div className="api-profile-editor">
                  <div className="api-profile-editor-heading">
                    <strong>Glossary entries</strong>
                  </div>
                  <div className="api-profile-editor-content" style={{ padding: '0 24px 24px' }}>
                    <p>Undo toast should anchor at bottom: 24px above this modal backdrop.</p>
                  </div>
                </div>
              </ModalDialog>

              {state.warningOpen && (
                <div className="warning-dialog-backdrop">
                  <div className="warning-dialog" role="alertdialog">
                    <div>Warning modal backdrop</div>
                  </div>
                </div>
              )}
            </>
          );
        }

        function App() {
          return (
            <UndoToastProvider>
              <HarnessInner />
            </UndoToastProvider>
          );
        }

        const root = createRoot(document.getElementById('root'));
        flushSync(() => root.render(<App />));

        window.__toastHarness = {
          setState: (patch) => setHarnessState(patch),
          showToast: (message) => triggerToast(message),
          dismissToast: () => dismissToast(),
          getEvents: () => [...events],
          clearEvents: () => { events.length = 0; },
          measure: () => {
            const viewport = document.querySelector('.undo-toast-viewport');
            const toast = document.querySelector('.undo-toast');
            const dock = document.querySelector('.bottom-dock');
            const backdrop = document.querySelector('.api-profile-dialog-backdrop, .warning-dialog-backdrop');
            const viewportStyle = viewport ? getComputedStyle(viewport) : null;
            const toastRect = toast ? toast.getBoundingClientRect() : null;
            const dockRect = dock ? dock.getBoundingClientRect() : null;
            const backdropStyle = backdrop ? getComputedStyle(backdrop) : null;

            const dockButtons = dock
              ? Array.from(dock.querySelectorAll(':scope > .dock-button')).map((btn) => {
                  const r = btn.getBoundingClientRect();
                  const hit = document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2);
                  return {
                    label: btn.getAttribute('aria-label'),
                    clickable: Boolean(hit && (hit === btn || btn.contains(hit))),
                  };
                })
              : [];

            const undoButton = toast?.querySelector('.undo-toast-action') ?? null;
            let undoButtonClickable = false;
            if (undoButton) {
              const r = undoButton.getBoundingClientRect();
              const hit = document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2);
              undoButtonClickable = Boolean(hit && (hit === undoButton || undoButton.contains(hit)));
            }

            return {
              innerWidth: window.innerWidth,
              innerHeight: window.innerHeight,
              viewportBottom: viewportStyle?.bottom ?? null,
              viewportPointerEvents: viewportStyle?.pointerEvents ?? null,
              viewportZIndex: viewportStyle ? Number.parseInt(viewportStyle.zIndex, 10) : null,
              backdropZIndex: backdropStyle ? Number.parseInt(backdropStyle.zIndex, 10) : null,
              toastRect: toastRect
                ? { left: toastRect.left, right: toastRect.right, top: toastRect.top, bottom: toastRect.bottom, width: toastRect.width, height: toastRect.height }
                : null,
              dockRect: dockRect
                ? { left: dockRect.left, right: dockRect.right, top: dockRect.top, bottom: dockRect.bottom, width: dockRect.width, height: dockRect.height }
                : null,
              clearancePx: toastRect && dockRect ? dockRect.top - toastRect.bottom : null,
              dockButtons,
              undoButtonClickable,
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
  const directory = mkdtempSync(join(tmpdir(), "vrcs-undo-toast-dock-offset-"));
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
      "--window-size=1024,720",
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

    const setViewport = async (width, height = 720) => {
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

    await setViewport(1024, 720);
    await send("Page.navigate", { url: pathToFileURL(html).href }, sessionId);

    const deadline = Date.now() + 15000;
    while (Date.now() < deadline) {
      const ready = await evaluate("document.getElementById('ready')?.textContent");
      if (ready === "READY") break;
      await new Promise((resolve) => setTimeout(resolve, 40));
    }
    assert.equal(await evaluate("document.getElementById('ready')?.textContent"), "READY");

    // 1. Desktop shell with visible BottomDock: toast clears dock by >= 12px and all dock buttons are clickable
    await evaluate("window.__toastHarness.showToast()");
    await new Promise((resolve) => setTimeout(resolve, 240));
    const desktopMeasure = await evaluate("window.__toastHarness.measure()");
    assert.equal(desktopMeasure.viewportBottom, "96px", "Expected .undo-toast-viewport at bottom: 96px above BottomDock");
    assert.equal(desktopMeasure.viewportPointerEvents, "none");
    assert.equal(desktopMeasure.viewportZIndex, 910);
    assert.ok(desktopMeasure.clearancePx !== null && desktopMeasure.clearancePx >= 11.5, `Expected >= 12px clearance above BottomDock, got ${desktopMeasure.clearancePx}`);
    assert.ok(desktopMeasure.dockButtons.length >= 6, "Expected BottomDock buttons to be mounted");
    for (const btn of desktopMeasure.dockButtons) {
      assert.equal(btn.clickable, true, `Dock button "${btn.label}" should not be obstructed by undo toast`);
    }
    assert.equal(desktopMeasure.undoButtonClickable, true, "Undo button inside toast should be clickable");

    await captureScreenshot("undo-toast-desktop-dock-visible.png");

    // Click a dock button while toast is visible, then click Undo
    await evaluate("window.__toastHarness.clearEvents()");
    await evaluate("document.querySelector('.bottom-dock > .dock-button').click()");
    await evaluate("document.querySelector('.undo-toast-action').click()");
    await new Promise((resolve) => setTimeout(resolve, 220));
    const clickedEvents = await evaluate("window.__toastHarness.getEvents()");
    assert.ok(clickedEvents.some((e) => e.startsWith("page:")), "Expected dock button click to register while toast is visible");
    assert.ok(clickedEvents.includes("undo"), "Expected undo button click to register");

    // 2. Modal dialog open (.api-profile-dialog-backdrop): toast anchors at bottom: 24px above backdrop
    await evaluate("window.__toastHarness.setState({ mode: 'desktop', modalOpen: true })");
    await evaluate("window.__toastHarness.showToast('Removed glossary entry \"VRChat\"')");
    await new Promise((resolve) => setTimeout(resolve, 240));
    const modalMeasure = await evaluate("window.__toastHarness.measure()");
    assert.equal(modalMeasure.viewportBottom, "24px", "Expected .undo-toast-viewport at bottom: 24px when modal backdrop is open");
    assert.ok(modalMeasure.viewportZIndex > modalMeasure.backdropZIndex, "Expected toast z-index above modal backdrop");
    assert.equal(modalMeasure.undoButtonClickable, true, "Undo button should remain clickable above modal backdrop");

    await captureScreenshot("undo-toast-modal-open.png");

    // 3. Warning dialog backdrop: also keeps toast at bottom: 24px
    await evaluate("window.__toastHarness.setState({ mode: 'desktop', modalOpen: false, warningOpen: true })");
    await new Promise((resolve) => setTimeout(resolve, 220));
    const warningMeasure = await evaluate("window.__toastHarness.measure()");
    assert.equal(warningMeasure.viewportBottom, "24px", "Expected .undo-toast-viewport at bottom: 24px when warning backdrop is open");

    // 4. Compact mode (no BottomDock): restores bottom: 24px
    await evaluate("window.__toastHarness.setState({ mode: 'compact', modalOpen: false, warningOpen: false })");
    await new Promise((resolve) => setTimeout(resolve, 60));
    const compactMeasure = await evaluate("window.__toastHarness.measure()");
    assert.equal(compactMeasure.dockRect, null);
    assert.equal(compactMeasure.viewportBottom, "24px", "Expected .undo-toast-viewport at bottom: 24px in compact mode");

    // 5. Onboarding mode (app-shell without BottomDock): stays at bottom: 24px
    await evaluate("window.__toastHarness.setState({ mode: 'onboarding' })");
    await new Promise((resolve) => setTimeout(resolve, 60));
    const onboardingMeasure = await evaluate("window.__toastHarness.measure()");
    assert.equal(onboardingMeasure.dockRect, null);
    assert.equal(onboardingMeasure.viewportBottom, "24px", "Expected .undo-toast-viewport at bottom: 24px in onboarding mode");

    // 6. Narrow viewports (680px and 380px): toast stays within viewport width and clears BottomDock
    await evaluate("window.__toastHarness.setState({ mode: 'desktop', modalOpen: false, warningOpen: false, shellHidden: false })");
    for (const width of [680, 380]) {
      await setViewport(width, 640);
      await new Promise((resolve) => setTimeout(resolve, 60));
      const narrowMeasure = await evaluate("window.__toastHarness.measure()");
      assert.equal(narrowMeasure.viewportBottom, "96px", `width=${width}: expected bottom: 96px`);
      assert.ok(narrowMeasure.clearancePx >= 11.5, `width=${width}: expected >= 12px clearance, got ${narrowMeasure.clearancePx}`);
      assert.ok(narrowMeasure.toastRect.left >= 15.5, `width=${width}: toast clipped on left (${narrowMeasure.toastRect.left})`);
      assert.ok(narrowMeasure.toastRect.right <= width - 15.5, `width=${width}: toast clipped on right (${narrowMeasure.toastRect.right} > ${width - 16})`);
      if (width === 680) {
        await captureScreenshot("undo-toast-desktop-680px.png");
      }
    }

    await send("Browser.close");
  } finally {
    socket?.close();
    if (browserProcess?.pid && browserProcess.exitCode === null) {
      browserProcess.kill("SIGKILL");
      await new Promise((resolve) => browserProcess.exitCode !== null ? resolve() : browserProcess.once("exit", resolve));
    }
    try {
      rmSync(directory, { recursive: true, force: true, maxRetries: 5, retryDelay: 50 });
    } catch {
      // Ignore transient Chrome profile lock cleanup errors on exit.
    }
  }
});
