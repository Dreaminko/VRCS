import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { existsSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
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
    .filter(Boolean)
    .flatMap(root => [
      join(root, "Google/Chrome/Application/chrome.exe"),
      join(root, "Microsoft/Edge/Application/msedge.exe"),
    ]),
].filter(Boolean).find(existsSync);

for (const systemReduced of [false, true]) {
  test(`global search animates content changes without flashing (system reduced: ${systemReduced})`, {
    timeout: 45000,
    skip: !browser && "No installed Chrome or Edge executable was found.",
  }, async () => {
    const bundle = await build({
      stdin: {
        resolveDir: join(testDirectory, ".."),
        loader: "tsx",
        contents: `
          import React from 'react';
          import { createRoot } from 'react-dom/client';
          import { flushSync } from 'react-dom';
          import i18next from 'i18next';
          import { initReactI18next } from 'react-i18next';
          import en from './src/i18n/locales/en-US.json';
          import { GlobalSearchPopover } from './src/search/GlobalSearchPopover';
          import { publishConversationCatalog } from './src/conversations/conversation-store';
          import { initializeMotionPreference } from './src/shared/app-motion';
          import './src/styles.css';
          import './src/styles/app-shell.css';

          await i18next.use(initReactI18next).init({
            lng: 'en-US',
            resources: { 'en-US': { translation: en.translation } },
          });

          const stopMotion = initializeMotionPreference();

          const makeHit = (id, text) => ({
            subtitle: {
              id,
              conversation_id: 'conv-1',
              text,
              language: 'en',
              source: 'speaker',
              created_at: '2026-12-20T08:00:00.000Z',
              translations: [],
            },
            matched_field: 'original',
            matched_text: text,
          });

          const pendingFetches = [];
          const originalFetch = window.fetch;
          window.fetch = (input, init) => {
            const url = String(input);
            if (url.includes('/api/subtitles/search?')) {
              const parsed = new URL(url);
              const q = parsed.searchParams.get('q') ?? '';
              return new Promise((resolve, reject) => {
                const entry = {
                  q,
                  signal: init?.signal,
                  resolveItems(items) {
                    resolve(new Response(JSON.stringify({ items, has_more: false }), {
                      status: 200,
                      headers: { 'Content-Type': 'application/json' },
                    }));
                  },
                };
                if (init?.signal) {
                  init.signal.addEventListener('abort', () => reject(new DOMException('Aborted', 'AbortError')), { once: true });
                }
                pendingFetches.push(entry);
              });
            }
            return Promise.resolve(new Response('{}', {
              status: 200,
              headers: { 'Content-Type': 'application/json' },
            }));
          };

          const noop = () => {};
          publishConversationCatalog({
            activeConversationId: 'conv-1',
            conversations: [
              { id: 'conv-1', title: 'Session One', startedAt: '2026-12-20T07:00:00.000Z', subtitleCount: 12 },
            ],
          });

          const root = createRoot(document.getElementById('root'));
          flushSync(() => {
            root.render(
              <div style={{ padding: 16 }}>
                <GlobalSearchPopover
                  enabled={true}
                  coreReady={true}
                  page="live"
                  selectedConversationId="conv-1"
                  learningAvailable={false}
                  onSelectConversation={noop}
                  onSelectSubtitle={noop}
                  onSelectLearningItem={noop}
                  onSelectSettings={noop}
                  onQuickAction={noop}
                  initialOpenOptions={{ tab: 'all' }}
                />
              </div>
            );
          });

          const check = (condition, message) => { if (!condition) throw new Error(message); };
          const sleep = ms => new Promise(resolve => setTimeout(resolve, ms));
          const wait = async (predicate, label, maxTries = 200) => {
            for (let i = 0; i < maxTries; i++) {
              if (predicate()) return;
              await sleep(20);
            }
            throw new Error('Timed out: ' + label);
          };
          const setInputValue = (input, value) => {
            const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
            flushSync(() => {
              setter.call(input, value);
              input.dispatchEvent(new Event('input', { bubbles: true }));
            });
          };
          const bodyEl = () => document.querySelector('.global-search-body');
          const stageEl = () => document.querySelector('.global-search-stage');
          const computedHeight = el => Number.parseFloat(getComputedStyle(el).height);
          const finishBodyAnims = async () => {
            const body = bodyEl();
            if (!body) return;
            for (const anim of body.getAnimations()) anim.finish();
            await sleep(25);
          };

          try {
            const reduced = ${JSON.stringify(systemReduced)};
            await wait(() => Boolean(bodyEl()), 'popover body mounted');
            const popover = document.querySelector('.global-search-popover');
            for (const anim of popover.getAnimations()) anim.finish();
            await sleep(25);

            const homeHeight = computedHeight(bodyEl());
            check(homeHeight > 100, 'Home view renders with non-trivial height: ' + homeHeight);

            const input = document.querySelector('.global-search-bar input');
            check(Boolean(input), 'search input present');

            // 1. Type query with no sync matches; verify no empty flash during debounce/in-flight and body height motion.
            setInputValue(input, 'zxq123alpha');

            check(!document.querySelector('.global-search-empty'), 'No empty state flash immediately after typing');
            check(Boolean(document.querySelector('.global-search-status')), 'Searching status renders during debounce');
            const homeToStatusAnims = bodyEl().getAnimations();
            if (!reduced) {
              check(homeToStatusAnims.length > 0, 'Body animates height when switching from HomeView to searching status');
              const anim = homeToStatusAnims[0];
              const duration = Number(anim.effect.getTiming().duration);
              anim.pause();
              anim.currentTime = duration * 0.5;
              const midHeight = computedHeight(bodyEl());
              const statusHeight = 100;
              check(midHeight < homeHeight - 5 && midHeight > statusHeight - 5,
                'Paused mid-height is between home and status: ' + midHeight + ' (home ' + homeHeight + ')');
              anim.finish();
            } else {
              check(homeToStatusAnims.length === 0, 'Reduced motion skips body height animation');
            }

            // Wait for debounced fetch to start
            await wait(() => pendingFetches.some(f => f.q === 'zxq123alpha'), 'first subtitle search fetch issued');
            check(!document.querySelector('.global-search-empty'), 'No empty state flash while fetch is in flight');
            check(Boolean(document.querySelector('.global-search-status')), 'Searching status stays visible while fetch is in flight');

            // Resolve with 6 subtitle hits
            const firstReq = pendingFetches.find(f => f.q === 'zxq123alpha');
            const statusHeightSettled = computedHeight(bodyEl());
            firstReq.resolveItems([
              makeHit(1, 'zxq123alpha line one'),
              makeHit(2, 'zxq123alpha line two'),
              makeHit(3, 'zxq123alpha line three'),
              makeHit(4, 'zxq123alpha line four'),
              makeHit(5, 'zxq123alpha line five'),
              makeHit(6, 'zxq123alpha line six'),
            ]);
            await wait(() => document.querySelectorAll('[data-result-id^="sub:"]').length === 6, '6 subtitle hits rendered');

            if (!reduced) {
              const expandAnims = bodyEl().getAnimations();
              check(expandAnims.length > 0, 'Body animates height when async subtitle results arrive');
              const anim = expandAnims[0];
              const duration = Number(anim.effect.getTiming().duration);
              anim.pause();
              anim.currentTime = duration * 0.5;
              const midExpandHeight = computedHeight(bodyEl());
              check(midExpandHeight > statusHeightSettled + 10,
                'Expanded mid-height grew from status: ' + midExpandHeight + ' vs ' + statusHeightSettled);
              anim.finish();
            } else {
              check(bodyEl().getAnimations().length === 0, 'Reduced motion skips expand height animation');
            }
            await finishBodyAnims();
            const sixRowsHeight = computedHeight(bodyEl());

            // 2. Edit query while results are visible: stale-while-revalidate must keep old rows mounted.
            setInputValue(input, 'zxq123beta');
            check(document.querySelectorAll('[data-result-id^="sub:"]').length === 6,
              'Previous 6 subtitle rows stay mounted during debounce');
            check(!document.querySelector('.global-search-status'),
              'Does not collapse existing rows into Searching status during debounce');

            await wait(() => pendingFetches.some(f => f.q === 'zxq123beta'), 'second subtitle search fetch issued');
            check(document.querySelectorAll('[data-result-id^="sub:"]').length === 6,
              'Previous 6 subtitle rows stay mounted while refresh is in flight');
            check(Boolean(document.querySelector('.global-search-section-items.is-refreshing')),
              'Section items gain is-refreshing class while refreshing');
            check(Boolean(document.querySelector('.global-search-section-spinner')),
              'Section header spinner renders while refreshing');

            // Resolve second query with 1 shorter hit
            const secondReq = pendingFetches.find(f => f.q === 'zxq123beta');
            secondReq.resolveItems([makeHit(99, 'zxq123beta single match')]);
            await wait(() => document.querySelectorAll('[data-result-id^="sub:"]').length === 1, '1 subtitle hit rendered');
            check(!document.querySelector('.global-search-section-items.is-refreshing'),
              'is-refreshing clears after new results arrive');
            check(!document.querySelector('.global-search-section-spinner'),
              'Section spinner clears after new results arrive');

            if (!reduced) {
              const shrinkAnims = bodyEl().getAnimations();
              check(shrinkAnims.length > 0, 'Body animates height when shrinking from 6 rows to 1 row');
              const anim = shrinkAnims[0];
              const duration = Number(anim.effect.getTiming().duration);
              anim.pause();
              anim.currentTime = duration * 0.5;
              const midShrinkHeight = computedHeight(bodyEl());
              check(midShrinkHeight < sixRowsHeight - 10,
                'Shrinking mid-height decreased from 6 rows: ' + midShrinkHeight + ' vs ' + sixRowsHeight);
              anim.finish();
            } else {
              check(bodyEl().getAnimations().length === 0, 'Reduced motion skips shrink height animation');
            }
            await finishBodyAnims();

            // 3. Switch to subtitles tab -> back to all -> clear query: stage direction must reset to none.
            const tabs = Array.from(document.querySelectorAll('.global-search-tab'));
            const subtitlesTab = tabs.find(t => t.textContent?.includes('Subtitles'));
            const allTab = tabs.find(t => t.textContent?.includes('All'));
            check(Boolean(subtitlesTab && allTab), 'tabs located');

            flushSync(() => subtitlesTab.click());
            check(stageEl().dataset.direction === 'forward', 'Switching all->subtitles sets forward direction');
            await finishBodyAnims();

            flushSync(() => allTab.click());
            check(stageEl().dataset.direction === 'backward', 'Switching subtitles->all sets backward direction');
            await finishBodyAnims();

            setInputValue(input, '');
            check(stageEl().dataset.direction === 'none',
              'Clearing query to HomeView resets stage direction to none, got: ' + stageEl().dataset.direction);

            document.getElementById('result').textContent = 'PASS';
          } catch (error) {
            document.getElementById('result').textContent = 'FAIL: ' + (error?.stack || error?.message || String(error));
          } finally {
            window.fetch = originalFetch;
            stopMotion();
            root.unmount();
          }
        `,
      },
      bundle: true,
      write: false,
      outfile: "global-search-motion-test.js",
      format: "esm",
      platform: "browser",
      jsx: "automatic",
      define: { "import.meta.env.VITE_VRCS_SESSION_TOKEN": '""' },
    });

    const js = bundle.outputFiles.find(file => file.path.endsWith(".js")).text;
    const css = bundle.outputFiles.find(file => file.path.endsWith(".css")).text;
    const directory = mkdtempSync(join(process.env.TEMP || "/tmp", "vrcs-search-motion-"));
    try {
      const html = join(directory, "index.html");
      const script = join(directory, "test.mjs");
      writeFileSync(script, js);
      if (css) writeFileSync(join(directory, "test.css"), css);
      writeFileSync(html, `<!doctype html><html><head><meta charset="utf-8">${css ? '<link rel="stylesheet" href="./test.css">' : ""}</head><body><div id="root"></div><pre id="result">PENDING</pre><script type="module" src="./test.mjs"></script></body></html>`);

      const browserProcess = spawn(browser, [
        "--headless=new",
        "--disable-gpu",
        "--no-sandbox",
        "--remote-debugging-port=0",
        "--window-size=1200,900",
        "--allow-file-access-from-files",
        ...(systemReduced ? ["--force-prefers-reduced-motion=reduce"] : []),
        "--user-data-dir=" + join(directory, "profile"),
        pathToFileURL(html).href,
      ], { timeout: 30000 });
      let socket;
      try {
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
            response.error ? request.reject(response.error) : request.resolve(response.result);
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
        let report;
        for (let i = 0; i < 150; i++) {
          const response = await send("Runtime.evaluate", {
            expression: 'document.getElementById("result")?.textContent',
            returnByValue: true,
          }, sessionId);
          report = response.result?.value;
          if (report && report !== "PENDING") break;
          await new Promise(resolve => setTimeout(resolve, 100));
        }
        assert.equal(report, "PASS");
      } finally {
        socket?.close();
        browserProcess.kill("SIGKILL");
        await new Promise(resolve => (browserProcess.exitCode !== null ? resolve() : browserProcess.once("exit", resolve)));
      }
    } finally {
      try {
        rmSync(directory, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
      } catch {
        // Ignore transient profile cleanup races on headless Chrome exit.
      }
    }
  });
}
