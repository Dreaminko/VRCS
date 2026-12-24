import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { existsSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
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

test("compact capture button lives in the top header, reclaims full subtitle width, preserves drag/focus, and handles narrow width and error banners", {
  timeout: 60000,
  skip: !browser && "Chrome or Edge is required",
}, async () => {
  const bundle = await build({
    stdin: {
      resolveDir: join(testDirectory, ".."),
      loader: "tsx",
      contents: String.raw`
        import React, { useState } from 'react';
        import { createRoot } from 'react-dom/client';
        import { flushSync } from 'react-dom';
        import { mockIPC, mockWindows } from '@tauri-apps/api/mocks';
        import i18next from 'i18next';
        import { initReactI18next } from 'react-i18next';
        import locale from './src/i18n/locales/zh-CN.json';
        import { CompactEntry } from './src/app/CompactEntry';
        import { useRuntimeErrors } from './src/core-client/useRuntimeErrors';
        import { useCompactWindow } from './src/shell/useCompactWindow';
        import { useChatboxWorkspace } from './src/chatbox/useChatboxWorkspace';
        import { publishSubtitleItems } from './src/subtitles/subtitle-store';
        import { COMPACT_LAYOUT } from './src/shell/compact-layout';
        import './src/styles.css';

        const check = (condition, message) => { if (!condition) throw new Error(message); };
        const wait = async (predicate, label = '') => {
          const end = Date.now() + 5000;
          while (!predicate()) {
            if (Date.now() > end) throw new Error('Timed out: ' + (label || predicate.toString()));
            await new Promise((resolve) => setTimeout(resolve, 20));
          }
        };
        const settle = () => new Promise((resolve) => setTimeout(resolve, 80));
        const noop = () => {};

        let nativeSize = { width: 1180, height: 760 };
        const applySize = (size) => {
          nativeSize = size;
          document.documentElement.style.setProperty('--test-width', size.width + 'px');
          document.documentElement.style.setProperty('--test-height', size.height + 'px');
          window.dispatchEvent(new Event('resize'));
        };

        mockWindows('main');
        mockIPC(async (cmd, args) => {
          if (cmd === 'plugin:window|inner_size') return nativeSize;
          if (cmd === 'plugin:window|scale_factor') return 1;
          if (cmd === 'plugin:window|outer_position') return { x: 100, y: 100 };
          if (cmd === 'plugin:window|outer_size') return nativeSize;
          if (cmd === 'plugin:window|is_maximized') return false;
          if (cmd === 'plugin:window|is_minimized') return false;
          if (cmd === 'plugin:window|set_size') {
            applySize(args.value.size);
            return;
          }
          if (cmd === 'plugin:window|set_size_constraints' || cmd === 'plugin:window|set_resizable' || cmd === 'plugin:window|set_shadow') return;
          if (cmd === 'set_compact_window_topmost' || cmd === 'configure_compact_lock') return;
          if (cmd === 'resize_compact_window') {
            const input = args.args;
            const baseHeight = input.syncUserHeight
              ? Math.min(720, Math.max(160, Math.round(input.baseHeight + nativeSize.height - input.previousNativeHeight)))
              : Math.min(720, Math.max(160, Math.round(input.baseHeight)));
            const extra = input.overlayOpen ? 0 : Math.min(560, Math.max(0, Math.ceil(input.chatboxHeight)));
            const targetHeight = input.overlayOpen ? 520 : Math.min(720, Math.max(160, Math.round(baseHeight + extra)));
            await new Promise((resolve) => setTimeout(resolve, 20));
            applySize({ width: nativeSize.width, height: targetHeight });
            return { width: nativeSize.width, height: targetHeight, baseHeight };
          }
        }, { shouldMockEvents: true });

        await i18next.use(initReactI18next).init({
          lng: 'zh-CN',
          resources: { 'zh-CN': { translation: locale.translation } },
        });

        publishSubtitleItems([
          {
            id: 1,
            text: 'Moving the transcription button to the top bar gives floating subtitles full horizontal width.',
            language: 'en',
            source: 'speaker',
            started_at: null,
            ended_at: null,
            created_at: '2026-10-26T00:00:00Z',
            translations: [
              {
                text: '将开始转写按钮移至顶部栏后，悬浮字幕内容区可以完整利用横向宽度。',
                source_language: 'en',
                target_language: 'zh-Hans',
                provider: 'local',
                model: null,
                created_at: '2026-10-26T00:00:00Z',
              },
            ],
          },
        ]);

        let controller;
        let runtimeErrors;
        let update;
        let captureToggleCount = 0;
        let networkToggleCount = 0;

        function Fixture() {
          const [state, setState] = useState({
            running: false,
            networkCaptureVisible: true,
            networkCaptureRunning: false,
            vrchatMuted: false,
            perPlayer: true,
          });
          runtimeErrors = useRuntimeErrors();
          update = (partial) => flushSync(() => {
            if ('error' in partial) {
              if (partial.error) {
                runtimeErrors.reportMessage(partial.source ?? 'capture', partial.error);
              } else {
                runtimeErrors.clearError();
              }
            }
            const rest = { ...partial };
            delete rest.error;
            delete rest.source;
            if (Object.keys(rest).length > 0) {
              setState((current) => ({ ...current, ...rest }));
            }
          });
          const settings = {
            features: { learning: false, anki: false },
            anki: { enabled: false },
            osc: { enabled: true },
            unitext: { enabled: false },
            translation: { microphone_targets: [{ target_language: 'zh-Hans' }] },
            audio: { output: { mode: state.perPlayer ? 'vrchat_players' : 'system', player_audio: { max_visible_players: 4 } } },
          };
          controller = useCompactWindow({
            alwaysOnTopAvailable: true,
            desktopOs: 'windows',
            clearErrorFrom: noop,
            reportError: noop,
          });
          const chat = useChatboxWorkspace(settings, null);

          return controller.compact ? (
            <CompactEntry
              compact={{ ...controller, overlayOpen: false, selectionPanelOpen: false }}
              chatbox={chat}
              providers={{ translationLanguageCodes: ['zh-Hans', 'en'], allowCustomTranslationLanguage: true }}
              runtime={{
                ready: true,
                error: runtimeErrors.error,
                startupFailed: Boolean(runtimeErrors.error),
                retry: async () => {},
                dismissError: runtimeErrors.dismissError,
                suppressErrorForSession: runtimeErrors.suppressErrorForSession,
                reportError: runtimeErrors.reportError,
                health: {
                  capture_requested: state.running,
                  network_capture_requested: state.networkCaptureRunning,
                },
                vrchatMuteStatus: { muted: state.vrchatMuted },
              }}
              capture={{
                pending: false,
                available: true,
                toggleCapture: () => {
                  captureToggleCount++;
                  setState((current) => ({ ...current, running: !current.running }));
                },
                networkCaptureVisible: state.networkCaptureVisible,
                networkPending: false,
                networkAvailable: true,
                toggleNetworkCapture: () => {
                  networkToggleCount++;
                  setState((current) => ({ ...current, networkCaptureRunning: !current.networkCaptureRunning }));
                },
              }}
              settings={{ value: settings }}
              selection={{ target: null, clear: noop, selectText: async () => {} }}
              learning={{ workspace: {} }}
              playerDisplay={{ hiddenTracks: [], hiddenSourceLanguages: [] }}
            />
          ) : null;
        }

        const root = createRoot(document.getElementById('root'));
        flushSync(() => root.render(<Fixture />));

        const rect = (selector) => document.querySelector(selector)?.getBoundingClientRect();
        const bannerHeight = () => Math.ceil(rect('.compact-error-banner')?.height ?? 0);

        window.__compactHeaderTest = {
          showIdle: async () => {
            if (document.activeElement instanceof HTMLElement) document.activeElement.blur();
            update({ running: false, networkCaptureRunning: false, vrchatMuted: false, perPlayer: false, error: null });
            if (controller.transparentBackground) flushSync(() => controller.toggleCompactBackground());
            applySize({ width: 720, height: 160 });
            await wait(() => !document.querySelector('.compact-error-banner') && nativeSize.height === 160, 'idle shot');
            await settle();
          },
          showRunning: async () => {
            if (document.activeElement instanceof HTMLElement) document.activeElement.blur();
            update({ running: true, networkCaptureRunning: true, vrchatMuted: false, perPlayer: false, error: null });
            if (controller.transparentBackground) flushSync(() => controller.toggleCompactBackground());
            applySize({ width: 720, height: 160 });
            await wait(() => nativeSize.height === 160, 'running shot');
            await settle();
          },
          showNarrowError: async () => {
            if (document.activeElement instanceof HTMLElement) document.activeElement.blur();
            update({ running: false, networkCaptureRunning: false, vrchatMuted: true, perPlayer: true, error: '音频采集设备已断开，请重新连接麦克风后重试。', source: 'narrow-shot' });
            if (controller.transparentBackground) flushSync(() => controller.toggleCompactBackground());
            applySize({ width: 480, height: 160 });
            await wait(() => bannerHeight() > 0 && nativeSize.height === 160 + bannerHeight(), 'narrow error shot');
            await settle();
          },
          showTransparent: async () => {
            if (document.activeElement instanceof HTMLElement) document.activeElement.blur();
            update({ running: true, networkCaptureRunning: true, vrchatMuted: false, perPlayer: false, error: null });
            if (!controller.transparentBackground) flushSync(() => controller.toggleCompactBackground());
            applySize({ width: 720, height: 160 });
            await wait(() => !document.querySelector('.compact-error-banner') && nativeSize.height === 160, 'transparent shot');
            await settle();
          },
        };

        try {
          await wait(() => controller, 'controller mounted');
          await controller.enterCompact();
          await wait(() => document.querySelector('.compact-capture-button') && nativeSize.height === 160, 'compact entered');
          await settle();

          const header = document.querySelector('.compact-header');
          const leading = document.querySelector('.compact-header-leading');
          const body = document.querySelector('.compact-body');
          const content = document.querySelector('.compact-content');
          const actions = document.querySelector('.compact-actions');
          const captureBtn = document.querySelector('.compact-capture-button');
          const networkBtn = document.querySelector('.compact-network-button');
          const windowActions = document.querySelector('.compact-window-actions');

          // 1. Capture and network buttons are relocated into compact-header, not compact-body
          check(header.contains(actions), 'compact-actions is inside compact-header');
          check(header.contains(captureBtn), 'compact-capture-button is inside compact-header');
          check(header.contains(networkBtn), 'compact-network-button is inside compact-header');
          check(!body.contains(actions), 'compact-body no longer contains compact-actions');
          check(body.children.length === 1 && body.firstElementChild === content, 'compact-content is the sole child of compact-body');

          // 2. Subtitle content area reclaims full horizontal width (body width minus horizontal padding)
          const bodyRect = body.getBoundingClientRect();
          const contentRect = content.getBoundingClientRect();
          const expectedContentWidth = bodyRect.width - COMPACT_LAYOUT.bodyPaddingX * 2;
          check(
            Math.abs(contentRect.width - expectedContentWidth) <= 1,
            'compact-content spans full compact-body inner width (' + contentRect.width + ' vs ' + expectedContentWidth + ')',
          );

          // 3. Drag region attributes preserved on header/leading/status, absent on interactive buttons
          check(header.hasAttribute('data-tauri-drag-region'), 'compact-header keeps data-tauri-drag-region');
          check(leading.hasAttribute('data-tauri-drag-region'), 'compact-header-leading keeps data-tauri-drag-region');
          check(document.querySelector('.compact-status').hasAttribute('data-tauri-drag-region'), 'compact-status keeps data-tauri-drag-region');
          check(!captureBtn.hasAttribute('data-tauri-drag-region'), 'capture button does not have data-tauri-drag-region');
          check(!networkBtn.hasAttribute('data-tauri-drag-region'), 'network button does not have data-tauri-drag-region');

          // 4. Accessibility, keyboard focus, and idle/active toggling
          check(captureBtn.getAttribute('aria-pressed') === 'false', 'capture button starts idle (aria-pressed=false)');
          check(captureBtn.getAttribute('aria-label') === locale.translation.capture.start, 'idle capture button uses start label');
          captureBtn.focus();
          check(document.activeElement === captureBtn, 'capture button is keyboard focusable');
          flushSync(() => captureBtn.click());
          check(captureToggleCount === 1 && captureBtn.getAttribute('aria-pressed') === 'true', 'clicking capture button toggles active state');
          check(captureBtn.getAttribute('aria-label') === locale.translation.capture.pause, 'active capture button uses pause label');
          flushSync(() => networkBtn.click());
          check(networkToggleCount === 1 && networkBtn.getAttribute('aria-pressed') === 'true', 'clicking network button toggles active state');

          // 5. Narrow 480px width with ALL header buttons + muted status + error banner: zero overflow or overlap
          applySize({ width: 480, height: 160 });
          update({ vrchatMuted: true, error: '音频采集设备已断开，请重新连接麦克风后重试。', source: 'narrow-check' });
          await wait(() => bannerHeight() > 0 && nativeSize.height === 160 + bannerHeight(), 'narrow error expand');
          await settle();

          const headerRect = header.getBoundingClientRect();
          const leadingRect = leading.getBoundingClientRect();
          const windowActionsRect = windowActions.getBoundingClientRect();
          const narrowCaptureRect = captureBtn.getBoundingClientRect();
          const narrowNetworkRect = networkBtn.getBoundingClientRect();
          const narrowBodyRect = body.getBoundingClientRect();
          const narrowContentRect = content.getBoundingClientRect();
          const narrowBannerRect = rect('.compact-error-banner');
          const narrowShellRect = rect('.compact-shell');

          check(header.scrollWidth <= header.clientWidth + 1, 'Header does not overflow horizontally at 480px width');
          check(narrowCaptureRect.left >= headerRect.left && narrowCaptureRect.right <= headerRect.right, 'Capture button stays inside 480px header');
          check(narrowCaptureRect.top >= headerRect.top && narrowCaptureRect.bottom <= headerRect.bottom, 'Capture button fits vertically inside 32px header');
          check(narrowNetworkRect.left >= narrowCaptureRect.right, 'Network button sits beside capture button without overlap');
          check(leadingRect.right <= windowActionsRect.left + 1, 'Leading cluster does not overlap window action controls at 480px');
          check(windowActionsRect.right <= headerRect.right + 1, 'Window action controls stay inside 480px header');
          check(
            Math.abs(narrowContentRect.width - (narrowBodyRect.width - COMPACT_LAYOUT.bodyPaddingX * 2)) <= 1,
            'Subtitle content keeps full width at 480px',
          );
          check(narrowBannerRect.top >= narrowShellRect.bottom - 1, 'Error banner sits cleanly below subtitle shell at 480px');

          document.getElementById('result').textContent = 'PASS';
        } catch (error) {
          document.getElementById('result').textContent = 'FAIL: ' + (error?.stack || error?.message || String(error));
        }
      `,
    },
    bundle: true,
    write: false,
    outfile: "compact-header-capture.js",
    format: "esm",
    platform: "browser",
    jsx: "automatic",
    loader: { ".png": "dataurl" },
    define: { "import.meta.env.VITE_VRCS_SESSION_TOKEN": '""' },
  });

  const directory = mkdtempSync(join(tmpdir(), "vrcs-compact-header-capture-"));
  try {
    const html = join(directory, "test.html");
    const javascript = bundle.outputFiles.find((file) => file.path.endsWith(".js")).text;
    const stylesheet = bundle.outputFiles.find((file) => file.path.endsWith(".css"))?.text ?? "";
    writeFileSync(
      html,
      '<!doctype html><meta charset="utf-8"><style>'
      + stylesheet
      + 'body{margin:0;padding:16px;background:#dfe6ef}.compact-root,.compact-root.compact-root-locked:not(.compact-root-overlay){width:var(--test-width,720px);height:var(--test-height,160px)}.compact-root:is(.compact-root-chatbox,.compact-root-error){height:auto;max-height:var(--test-height,160px)}</style>'
      + '<div id="root"></div><pre id="result" hidden>PENDING</pre>'
      + '<script>globalThis.isTauri=true;window.addEventListener("error",e=>document.getElementById("result").textContent="FAIL: "+e.message);window.addEventListener("unhandledrejection",e=>document.getElementById("result").textContent="FAIL: "+e.reason);</script>'
      + '<script type="module">' + javascript.replace(/<\/script/gi, "<\\/script") + "</script>",
    );
    const result = await runBrowserFixture(html, directory, process.env.VRCS_CAPTURE_SCREENSHOTS === "1");
    assert.equal(result, "PASS");
  } finally {
    try {
      rmSync(directory, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
    } catch {
      /* Ignore transient headless Chrome profile lock during temp dir cleanup. */
    }
  }
});

async function runBrowserFixture(html, directory, captureScreenshots) {
  const child = spawn(browser, [
    "--headless=new",
    "--remote-debugging-port=0",
    "--disable-gpu",
    "--no-first-run",
    "--no-sandbox",
    "--disable-background-networking",
    "--disable-extensions",
    "--window-size=800,500",
    "--force-device-scale-factor=1",
    "--user-data-dir=" + join(directory, "profile"),
    pathToFileURL(html).href,
  ], { windowsHide: true, timeout: 50000 });

  let socket;
  const pending = new Map();
  try {
    const endpoint = await new Promise((resolve, reject) => {
      let stderr = "";
      child.once("error", reject);
      child.once("exit", (code) => reject(new Error("Browser exited: " + code + " " + stderr)));
      child.stderr.on("data", (chunk) => {
        stderr += chunk;
        const match = stderr.match(/DevTools listening on (ws:\/\/[^\s]+)/);
        if (match) resolve(match[1]);
      });
    });
    socket = new WebSocket(endpoint);
    await new Promise((resolve, reject) => {
      socket.onopen = resolve;
      socket.onerror = reject;
    });
    let id = 0;
    const send = (method, params = {}, sessionId) => new Promise((resolve, reject) => {
      const requestId = ++id;
      pending.set(requestId, { resolve, reject });
      socket.send(JSON.stringify({ id: requestId, method, params, ...(sessionId ? { sessionId } : {}) }));
    });
    socket.onmessage = (event) => {
      const message = JSON.parse(event.data);
      const item = pending.get(message.id);
      if (!item) return;
      pending.delete(message.id);
      if (message.error) item.reject(new Error(message.error.message));
      else item.resolve(message.result);
    };
    const { targetInfos } = await send("Target.getTargets");
    const page = targetInfos.find((info) => info.type === "page");
    const { sessionId } = await send("Target.attachToTarget", { targetId: page.targetId, flatten: true });
    const evaluate = async (expression) => {
      const { result, exceptionDetails } = await send("Runtime.evaluate", {
        expression,
        awaitPromise: true,
        returnByValue: true,
      }, sessionId);
      if (exceptionDetails) throw new Error(exceptionDetails.text || "Evaluate failed");
      return result?.value;
    };

    const deadline = Date.now() + 40000;
    let status = "PENDING";
    while (status === "PENDING" && Date.now() < deadline) {
      status = await evaluate('document.getElementById("result")?.textContent ?? "PENDING"');
      if (status === "PENDING") await new Promise((resolve) => setTimeout(resolve, 100));
    }

    if (status === "PASS" && captureScreenshots) {
      const shots = [
        ["idle", "window.__compactHeaderTest.showIdle()"],
        ["running", "window.__compactHeaderTest.showRunning()"],
        ["narrow-error", "window.__compactHeaderTest.showNarrowError()"],
        ["transparent", "window.__compactHeaderTest.showTransparent()"],
      ];
      for (const [name, expr] of shots) {
        await evaluate(expr);
        const clip = await evaluate(`(() => {
          const r = document.querySelector('.compact-root').getBoundingClientRect();
          return { x: Math.max(0, r.left - 12), y: Math.max(0, r.top - 12), width: r.width + 24, height: r.height + 24, scale: 1 };
        })()`);
        const capture = await send("Page.captureScreenshot", { format: "png", clip }, sessionId);
        writeFileSync(`/tmp/compact-header-${name}.png`, Buffer.from(capture.data, "base64"));
      }
    }

    return status;
  } finally {
    socket?.close();
    if (child.exitCode === null && !child.killed) {
      const exited = new Promise((resolve) => child.once("exit", resolve));
      child.kill();
      await Promise.race([exited, new Promise((resolve) => setTimeout(resolve, 2000))]);
    }
  }
}
