import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { existsSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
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

test("virtualized LearningSourceBrowser bounds mounted rows for 400 subtitles and preserves selection and filter scroll reset", {
  timeout: 30000,
  skip: !browser && "Chrome or Edge is required",
}, async () => {
  const bundle = await build({
    stdin: {
      resolveDir: join(testDirectory, ".."),
      loader: "tsx",
      contents: String.raw`
        import React, { StrictMode } from 'react';
        import { createRoot } from 'react-dom/client';
        import { flushSync } from 'react-dom';
        import i18next from 'i18next';
        import { initReactI18next } from 'react-i18next';
        import en from './src/i18n/locales/en-US.json';
        import { LearningSourceBrowser } from './src/learning/components/LearningSourceBrowser';
        import './src/styles.css';
        import './src/styles/app-shell.css';
        import './src/styles/layout/learning-workspace.css';

        await i18next.use(initReactI18next).init({
          lng: 'en-US',
          resources: { 'en-US': { translation: en.translation } },
        });

        const now = Date.now();
        const subtitles = Array.from({ length: 400 }, (_, i) => ({
          id: i + 1,
          conversation_id: 'conv-1',
          text: 'Learning source line #' + (i + 1) + (i % 10 === 0 ? ' special-token' : ' regular-copy'),
          source: i % 3 === 0 ? 'microphone' : 'speaker',
          language: i % 2 === 0 ? 'ja' : 'en',
          created_at: new Date(now - i * 10_000).toISOString(),
          started_at: null,
          ended_at: null,
          translations: [{
            text: 'Translation for line #' + (i + 1),
            source_language: i % 2 === 0 ? 'ja' : 'en',
            target_language: 'en',
            provider: 'local',
            model: null,
            created_at: new Date(now - i * 10_000).toISOString(),
          }],
        }));

        const conversation = {
          id: 'conv-1',
          title: 'VRChat Study Session',
          startedAt: subtitles[0].created_at,
          subtitleCount: subtitles.length,
        };

        const workspace = {
          items: [],
          selectedId: null,
          setSelectedId: () => {},
          statusFilter: 'all',
          setStatusFilter: () => {},
          itemEdits: {},
          editItem: () => {},
          loading: false,
          loadingMore: false,
          hasMore: false,
          loadMore: async () => {},
          error: '',
          itemErrors: {},
          busyByItem: {},
          locale: 'en-US',
          isItemBusy: () => false,
          isCollecting: () => false,
          isCaptured: () => false,
          preferences: { profileId: '', model: '' },
          updateWorkingText: async () => null,
          saveDraft: async () => null,
          generateDraft: async () => null,
          exportItem: async () => null,
          collectSubtitle: async () => null,
          collectSubtitles: async () => null,
          analyze: async () => null,
          archiveItem: async () => null,
          restoreItem: async () => null,
          deleteItem: async () => null,
        };

        function Harness() {
          return (
            <div style={{ height: 720, display: 'flex', flexDirection: 'column', overflow: 'hidden' }}>
              <LearningSourceBrowser
                conversation={conversation}
                conversations={[conversation]}
                activeConversationId="conv-1"
                subtitles={subtitles}
                workspace={workspace}
                onSelect={async () => {}}
                hasOlder={false}
                loading={false}
                loadingOlder={false}
                onLoadOlder={async () => {}}
                onBackToInbox={() => {}}
                onCollected={() => {}}
              />
            </div>
          );
        }

        const check = (cond, msg) => { if (!cond) throw new Error(msg); };
        const wait = async (pred, label) => {
          for (let i = 0; i < 100; i++) {
            if (pred()) return;
            await new Promise((r) => setTimeout(r, 20));
          }
          throw new Error('Timed out: ' + label);
        };

        try {
          flushSync(() => createRoot(document.getElementById('root')).render(<StrictMode><Harness /></StrictMode>));
          const scroll = document.querySelector('.learning-material-scroll');
          await wait(() => document.querySelectorAll('.learning-material-group > div > article').length > 0, 'initial rows');

          // 1. Verify bounded mounted rows at top
          const mountedAtTop = document.querySelectorAll('.learning-material-group > div > article').length;
          check(mountedAtTop > 0 && mountedAtTop <= 40, 'Expected bounded mounted rows at top, got ' + mountedAtTop);
          check(Boolean(document.querySelector('[data-virtual-spacer="true"]')), 'Expected virtual spacer at top');

          // 2. Click first row checkbox, scroll down to middle, Shift+click a row to verify range selection across off-screen rows
          const firstCheckbox = document.querySelector('.learning-material-group > div > article input[type="checkbox"]');
          firstCheckbox.click();
          await wait(() => document.querySelector('.learning-selection-status')?.textContent.includes('1'), 'first item selected');

          scroll.scrollTop = 7600;
          await wait(() => {
            const articles = [...document.querySelectorAll('.learning-material-group > div > article')];
            return articles.some((el) => el.textContent.includes('line #105'));
          }, 'scrolled to middle rows');

          const mountedAtMid = document.querySelectorAll('.learning-material-group > div > article').length;
          check(mountedAtMid > 0 && mountedAtMid <= 40, 'Expected bounded mounted rows at middle, got ' + mountedAtMid);

          const row105 = [...document.querySelectorAll('.learning-material-group > div > article')]
            .find((el) => el.textContent.includes('line #105'));
          row105.querySelector('input[type="checkbox"]').dispatchEvent(
            new MouseEvent('click', { bubbles: true, shiftKey: true }),
          );
          await wait(() => document.querySelector('.learning-selection-status')?.textContent.includes('105'), 'shift+click selected range 1..105');

          // 3. Scroll to very bottom and verify no bottom spacer and borderless last-child
          scroll.scrollTop = scroll.scrollHeight;
          await wait(() => {
            const articles = [...document.querySelectorAll('.learning-material-group > div > article')];
            return articles.some((el) => el.textContent.includes('line #400'));
          }, 'scrolled to bottom row 400');

          const groupInner = document.querySelector('.learning-material-group > div');
          check(groupInner.lastElementChild?.tagName === 'ARTICLE', 'Last child at bottom should be <article> with no bottom spacer');
          check(getComputedStyle(groupInner.lastElementChild).borderBottomWidth === '0px', 'Last article at bottom should have border-bottom: 0');

          // 4. Filter via search input and verify scrollTop resets to 0
          const searchInput = document.querySelector('.learning-material-search input[type="search"]');
          Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(searchInput, 'special-token');
          searchInput.dispatchEvent(new Event('input', { bubbles: true }));
          await wait(() => document.querySelector('.learning-material-count')?.textContent.includes('40'), 'filtered count updated to 40');
          await wait(() => scroll.scrollTop === 0, 'scrollTop reset to 0 after filter change');

          // 5. Clear search and test Select All caps at 200
          Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(searchInput, '');
          searchInput.dispatchEvent(new Event('input', { bubbles: true }));
          await wait(() => document.querySelector('.learning-material-count')?.textContent.includes('400'), 'restored 400 items');
          const selectAllBtn = [...document.querySelectorAll('.learning-selection-actions button')][0];
          selectAllBtn.click();
          await wait(() => document.querySelector('.learning-selection-status')?.textContent.includes('200'), 'Select All capped at 200');

          document.getElementById('result').textContent = JSON.stringify({
            status: 'PASS',
            mountedAtTop,
            mountedAtMid,
          });
        } catch (error) {
          document.getElementById('result').textContent = error.stack || String(error);
        }
      `,
    },
    plugins: [{
      name: "locale-catalog-fixture",
      setup(pluginBuild) {
        pluginBuild.onResolve({ filter: /(?:i18n\/catalog|^\.\/catalog)$/ }, () => ({
          path: "locale-catalog",
          namespace: "fixture",
        }));
        pluginBuild.onLoad({ filter: /.*/, namespace: "fixture" }, () => ({
          resolveDir: join(testDirectory, ".."),
          contents: 'import en from "./src/i18n/locales/en-US.json"; export const localeCatalog = [en]; export const supportedUiLocales = ["en-US"]; export const localeResources = { "en-US": { translation: en.translation } };',
        }));
      },
    }],
    bundle: true,
    write: false,
    outfile: "test.js",
    format: "esm",
    platform: "browser",
    jsx: "automatic",
    loader: { ".md": "text" },
    define: { "import.meta.env.VITE_VRCS_SESSION_TOKEN": '""' },
  });

  const directory = mkdtempSync(join(testDirectory, ".learning-source-browser-"));
  let browserProcess;
  let socket;
  try {
    const javascript = bundle.outputFiles.find((file) => file.path.endsWith(".js")).text;
    const stylesheet = bundle.outputFiles.find((file) => file.path.endsWith(".css")).text;
    const html = join(directory, "test.html");
    writeFileSync(
      html,
      '<!doctype html><style>' + stylesheet + '</style><div id="root"></div><pre id="result" hidden>PENDING</pre>'
      + '<script>window.addEventListener("error", e => document.getElementById("result").textContent = e.error?.stack ?? e.message)</script><script type="module">'
      + javascript.replace(/<\/script/gi, "<\\/script") + '</script>',
    );
    browserProcess = spawn(browser, [
      "--headless=new",
      "--no-sandbox",
      "--disable-gpu",
      "--no-first-run",
      "--disable-background-networking",
      "--disable-extensions",
      "--window-size=1180,760",
      "--remote-debugging-port=0",
      "--user-data-dir=" + join(directory, "profile"),
      "about:blank",
    ], { timeout: 20000, windowsHide: true });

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
    await send("Emulation.setDeviceMetricsOverride", { width: 1180, height: 760, deviceScaleFactor: 1, mobile: false }, sessionId);
    await send("Page.navigate", { url: pathToFileURL(html).href }, sessionId);

    let outcome;
    const deadline = Date.now() + 15000;
    while (Date.now() < deadline) {
      const response = await send("Runtime.evaluate", {
        expression: "document.getElementById('result')?.textContent",
        returnByValue: true,
      }, sessionId);
      outcome = response.result?.value;
      if (outcome && outcome !== "PENDING") break;
      await new Promise((resolve) => setTimeout(resolve, 40));
    }

    if (process.env.VRCS_BROWSER_SCREENSHOT) {
      const shot = await send("Page.captureScreenshot", { format: "png" }, sessionId);
      writeFileSync(process.env.VRCS_BROWSER_SCREENSHOT, Buffer.from(shot.data, "base64"));
    }

    let parsed;
    try {
      parsed = JSON.parse(outcome);
    } catch {
      assert.fail("Browser test failed:\n" + outcome);
    }
    assert.equal(parsed.status, "PASS");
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
