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
    .filter(Boolean)
    .flatMap((root) => [
      join(root, "Google/Chrome/Application/chrome.exe"),
      join(root, "Microsoft/Edge/Application/msedge.exe"),
    ]),
].filter(Boolean).find(existsSync);

async function runBrowserHarness(tsxContents, screenshotPrefix) {
  const bundle = await build({
    stdin: {
      resolveDir: join(testDirectory, ".."),
      loader: "tsx",
      contents: tsxContents,
    },
    bundle: true,
    write: false,
    outfile: "search-dictionary-errors-test.js",
    format: "esm",
    platform: "browser",
    jsx: "automatic",
    define: { "import.meta.env.VITE_VRCS_SESSION_TOKEN": '""' },
  });

  const js = bundle.outputFiles.find((file) => file.path.endsWith(".js")).text;
  const css = bundle.outputFiles.find((file) => file.path.endsWith(".css"))?.text ?? "";
  const directory = mkdtempSync(join(tmpdir(), "vrcs-search-dict-errors-"));
  try {
    const html = join(directory, "index.html");
    const script = join(directory, "test.mjs");
    writeFileSync(script, js);
    if (css) writeFileSync(join(directory, "test.css"), css);
    writeFileSync(
      html,
      `<!doctype html><html><head><meta charset="utf-8">${css ? '<link rel="stylesheet" href="./test.css">' : ""}</head><body><div id="root"></div><pre id="result">PENDING</pre><script type="module" src="./test.mjs"></script></body></html>`,
    );

    const browserProcess = spawn(browser, [
      "--headless=new",
      "--disable-gpu",
      "--no-sandbox",
      "--remote-debugging-port=0",
      "--window-size=960,720",
      "--allow-file-access-from-files",
      "--force-prefers-reduced-motion=reduce",
      "--user-data-dir=" + join(directory, "profile"),
      pathToFileURL(html).href,
    ], { timeout: 30000 });

    let socket;
    try {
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
      socket.addEventListener("close", () => {
        for (const request of pending.values()) request.reject(new Error("Browser connection closed"));
        pending.clear();
      });
      socket.addEventListener("message", (event) => {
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
      const page = targetInfos.find((target) => target.type === "page");
      const { sessionId } = await send("Target.attachToTarget", { targetId: page.targetId, flatten: true });

      const captureScreenshots = process.env.CAPTURE_SCREENSHOTS === "1" && screenshotPrefix;
      let capturedStage = "";
      let report;
      for (let i = 0; i < 200; i++) {
        if (captureScreenshots) {
          const stageRes = await send("Runtime.evaluate", {
            expression: 'window.__screenshotStage || ""',
            returnByValue: true,
          }, sessionId);
          const stage = stageRes.result?.value || "";
          if (stage && stage !== capturedStage) {
            capturedStage = stage;
            const shot = await send("Page.captureScreenshot", { format: "png" }, sessionId);
            writeFileSync(`/tmp/${screenshotPrefix}-${stage}.png`, Buffer.from(shot.data, "base64"));
            await send("Runtime.evaluate", {
              expression: `window.__screenshotDone = ${JSON.stringify(stage)};`,
              returnByValue: true,
            }, sessionId);
          }
        }
        const response = await send("Runtime.evaluate", {
          expression: 'document.getElementById("result")?.textContent',
          returnByValue: true,
        }, sessionId);
        report = response.result?.value;
        if (report && report !== "PENDING") break;
        await new Promise((resolve) => setTimeout(resolve, 60));
      }
      assert.equal(report, "PASS");
    } finally {
      socket?.close();
      browserProcess.kill("SIGKILL");
      await new Promise((resolve) => (
        browserProcess.exitCode !== null ? resolve() : browserProcess.once("exit", resolve)
      ));
    }
  } finally {
    try {
      rmSync(directory, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
    } catch {
      // Ignore transient profile cleanup races on headless Chrome exit.
    }
  }
}

test("GlobalSearch renders per-domain inline errors with targeted retry and handles dictionary collection errors", {
  timeout: 45000,
  skip: !browser && "No installed Chrome or Edge executable was found.",
}, async () => {
  await runBrowserHarness(`
    import React from 'react';
    import { createRoot } from 'react-dom/client';
    import { flushSync } from 'react-dom';
    import i18next from 'i18next';
    import { initReactI18next } from 'react-i18next';
    import en from './src/i18n/locales/en-US.json';
    import { GlobalSearchPopover } from './src/search/GlobalSearchPopover';
    import { initializeMotionPreference } from './src/shared/app-motion';
    import './src/styles.css';
    import './src/styles/app-shell.css';

    await i18next.use(initReactI18next).init({
      lng: 'en-US',
      resources: { 'en-US': { translation: en.translation } },
    });
    initializeMotionPreference();

    const state = {
      subtitlesFail: true,
      learningFail: true,
      dictionaryFail: true,
      collectFail: true,
      counts: { subtitles: 0, learning: 0, dictionary: 0, collect: 0 },
    };

    window.fetch = (input) => {
      const url = String(input);
      if (url.includes('/api/subtitles/search')) {
        state.counts.subtitles += 1;
        if (state.subtitlesFail) {
          return Promise.resolve(new Response(JSON.stringify({ code: 'subtitles.search_failed', detail: 'Subtitle backend down' }), {
            status: 500,
            headers: { 'Content-Type': 'application/json' },
          }));
        }
        return Promise.resolve(new Response(JSON.stringify({
          items: [{
            subtitle: {
              id: 101,
              conversation_id: 'conv-1',
              text: 'sakura blossoms in spring',
              language: 'en',
              source: 'speaker',
              created_at: '2026-12-20T08:00:00.000Z',
              translations: [],
            },
            matched_field: 'original',
            matched_text: 'sakura blossoms in spring',
          }],
          has_more: false,
        }), { status: 200, headers: { 'Content-Type': 'application/json' } }));
      }
      if (url.includes('/api/learning/items')) {
        state.counts.learning += 1;
        if (state.learningFail) {
          return Promise.resolve(new Response(JSON.stringify({ code: 'learning.list_failed', detail: 'Learning DB error' }), {
            status: 500,
            headers: { 'Content-Type': 'application/json' },
          }));
        }
        return Promise.resolve(new Response(JSON.stringify([{
          id: 202,
          selected_text: 'zxq999sakura',
          working_text: 'zxq999sakura',
          source_translation: 'cherry blossom',
          analysis_summary: null,
          status: 'new',
          created_at: '2026-12-20T08:00:00.000Z',
          updated_at: '2026-12-20T08:00:00.000Z',
        }]), { status: 200, headers: { 'Content-Type': 'application/json' } }));
      }
      if (url.includes('/api/dictionary?')) {
        state.counts.dictionary += 1;
        if (state.dictionaryFail) {
          return Promise.resolve(new Response(JSON.stringify({ code: 'dictionary.lookup_failed', detail: 'Dictionary offline' }), {
            status: 500,
            headers: { 'Content-Type': 'application/json' },
          }));
        }
        return Promise.resolve(new Response(JSON.stringify([{
          term: 'sakura',
          reading: 'さくら',
          language: 'ja',
          dictionary: 'JMdict',
          definition: 'cherry blossom',
        }]), { status: 200, headers: { 'Content-Type': 'application/json' } }));
      }
      return Promise.resolve(new Response('{}', { status: 200, headers: { 'Content-Type': 'application/json' } }));
    };

    const noop = () => {};
    const onCollectDictionaryEntry = async () => {
      state.counts.collect += 1;
      if (state.collectFail) {
        throw { code: 'learning.create_failed' };
      }
    };

    const root = createRoot(document.getElementById('root'));
    flushSync(() => {
      root.render(
        <div style={{ padding: '24px 32px' }}>
          <GlobalSearchPopover
            enabled={true}
            coreReady={true}
            page="live"
            conversations={[{ id: 'conv-1', title: 'Daily Chat', startedAt: '2026-12-20T07:00:00.000Z', subtitleCount: 4 }]}
            selectedConversationId="conv-1"
            learningAvailable={true}
            onSelectConversation={noop}
            onSelectSubtitle={noop}
            onSelectLearningItem={noop}
            onSelectSettings={noop}
            onQuickAction={noop}
            onCollectDictionaryEntry={onCollectDictionaryEntry}
            initialOpenOptions={{ tab: 'all', query: 'zxq999sakura' }}
          />
        </div>,
      );
    });

    const check = (cond, msg) => { if (!cond) throw new Error(msg); };
    const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
    const wait = async (pred, label, maxTries = 150) => {
      for (let i = 0; i < maxTries; i++) {
        if (pred()) return;
        await sleep(20);
      }
      throw new Error('Timed out: ' + label);
    };
    const capture = async (stage) => {
      if (!${JSON.stringify(process.env.CAPTURE_SCREENSHOTS === "1")}) return;
      window.__screenshotStage = stage;
      await wait(() => window.__screenshotDone === stage, 'screenshot ' + stage);
    };

    try {
      // 1. Wait for all three domains to fail with zero results and render 3 InlineAlerts with Retry buttons.
      await wait(() => document.querySelectorAll('.global-search-alert').length === 3, 'all 3 domain alerts rendered');
      check(document.querySelectorAll('.global-search-results-section').length === 0, 'zero result sections rendered when all domains fail');
      check(!document.querySelector('.global-search-empty'), 'conversations.searchEmpty must be hidden when async domains fail');
      const alerts = [...document.querySelectorAll('.global-search-alert')];
      check(alerts[0].textContent.includes("We couldn't load search results."), 'subtitle alert text present');
      check(alerts[1].textContent.includes("We couldn't load learning results."), 'learning alert text present');
      check(alerts[2].textContent.includes("We couldn't load dictionary results."), 'dictionary alert text present');
      check(alerts.every((el) => el.querySelector('.inline-alert-action')?.textContent?.includes('Retry')), 'all alerts have Retry buttons');

      await capture('all-failed');

      // 2. Click Retry ONLY on learning; verify only learning re-queries and recovers while subtitles/dictionary alerts stay.
      const beforeRetry = { ...state.counts };
      state.learningFail = false;
      alerts[1].querySelector('.inline-alert-action').click();
      await wait(() => document.querySelectorAll('.global-search-alert').length === 2, 'learning alert cleared after retry');
      check(state.counts.learning === beforeRetry.learning + 1, 'learning retried once');
      check(state.counts.subtitles === beforeRetry.subtitles, 'subtitles not re-queried when retrying learning');
      check(state.counts.dictionary === beforeRetry.dictionary, 'dictionary not re-queried when retrying learning');
      check(Boolean(document.querySelector('[data-result-id="learn:202"]')), 'learning result rendered');

      // 3. Retry dictionary and expand card; test collection failure inline alert and retry Add.
      state.dictionaryFail = false;
      const remainingAlerts = [...document.querySelectorAll('.global-search-alert')];
      remainingAlerts[1].querySelector('.inline-alert-action').click();
      await wait(() => Boolean(document.querySelector('.global-search-dict-trigger')), 'dictionary card rendered after retry');
      document.querySelector('.global-search-dict-trigger').click();
      await wait(() => document.querySelector('.global-search-dict-reveal')?.getAttribute('data-open') === 'true', 'dictionary card expanded');

      const addBtn = [...document.querySelectorAll('.global-search-dict-actions button')][1];
      check(Boolean(addBtn) && !addBtn.disabled, 'Add button present and enabled');
      addBtn.click();
      await wait(() => Boolean(document.querySelector('.global-search-dict-alert')), 'dictionary collect inline alert shown');
      check(!addBtn.disabled, 'Add button re-enabled after collect failure');
      check(document.querySelector('.global-search-dict-alert').textContent.includes('Could not add this word'), 'collect error text shown');

      await capture('partial-and-collect-error');

      // Retry Add and succeed
      state.collectFail = false;
      addBtn.click();
      await wait(() => !document.querySelector('.global-search-dict-alert') && addBtn.disabled, 'collect succeeded and cleared error');

      // 4. Retry subtitles and verify all alerts cleared.
      state.subtitlesFail = false;
      document.querySelector('.global-search-alert .inline-alert-action').click();
      await wait(() => document.querySelectorAll('.global-search-alert').length === 0, 'all alerts cleared');
      check(Boolean(document.querySelector('[data-result-id="sub:conv-1:101"]')), 'subtitle result rendered');

      document.getElementById('result').textContent = 'PASS';
    } catch (err) {
      document.getElementById('result').textContent = 'FAIL: ' + (err?.stack || err);
    }
  `, "global-search-errors");
});

test("DictionaryPopover shows inline error with Retry instead of noDefinitions and recovers on retry", {
  timeout: 45000,
  skip: !browser && "No installed Chrome or Edge executable was found.",
}, async () => {
  await runBrowserHarness(`
    import React, { useEffect, useRef } from 'react';
    import { createRoot } from 'react-dom/client';
    import { flushSync } from 'react-dom';
    import i18next from 'i18next';
    import { initReactI18next } from 'react-i18next';
    import en from './src/i18n/locales/en-US.json';
    import { useDictionaryLookup } from './src/dictionary/useDictionaryLookup';
    import { DictionaryPopover } from './src/dictionary/DictionaryPopover';
    import './src/styles.css';
    import './src/styles/app-shell.css';

    await i18next.use(initReactI18next).init({
      lng: 'en-US',
      resources: { 'en-US': { translation: en.translation } },
    });

    const state = {
      failLookup: true,
      lookupCalls: 0,
      askAiClicks: 0,
      pendingResolve: null,
    };

    window.fetch = (input) => {
      const url = String(input);
      if (url.includes('/api/dictionary?')) {
        state.lookupCalls += 1;
        if (state.failLookup) {
          return Promise.resolve(new Response(JSON.stringify({ code: 'dictionary.lookup_failed', detail: 'Backend unreachable' }), {
            status: 500,
            headers: { 'Content-Type': 'application/json' },
          }));
        }
        return new Promise((resolve) => {
          state.pendingResolve = () => resolve(new Response(JSON.stringify([{
            term: '桜',
            reading: 'さくら',
            language: 'ja',
            dictionary: 'JMdict',
            definition: 'cherry blossom',
          }]), { status: 200, headers: { 'Content-Type': 'application/json' } }));
        });
      }
      return Promise.resolve(new Response('{}', { status: 200, headers: { 'Content-Type': 'application/json' } }));
    };

    const target = {
      selectedText: '桜',
      context: '春になると桜が咲きます。',
      anchor: { left: 260, top: 380, bottom: 404, width: 60 },
      range: document.createRange(),
    };

    function Harness() {
      const { lookup, loading, error, lookupSelection, retryLookup } = useDictionaryLookup({
        reportError: () => {},
      });
      const startedRef = useRef(false);
      useEffect(() => {
        if (startedRef.current) return;
        startedRef.current = true;
        void lookupSelection(target);
      }, [lookupSelection]);

      if (!lookup) return null;
      return (
        <DictionaryPopover
          lookup={lookup}
          loading={loading}
          error={error}
          onRetry={() => void retryLookup()}
          ankiEnabled={true}
          onAskAi={() => { state.askAiClicks += 1; }}
          onAddLearning={async () => ({ id: 1 })}
          onClose={() => {}}
        />
      );
    }

    const root = createRoot(document.getElementById('root'));
    flushSync(() => {
      root.render(<Harness />);
    });

    const check = (cond, msg) => { if (!cond) throw new Error(msg); };
    const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
    const wait = async (pred, label, maxTries = 150) => {
      for (let i = 0; i < maxTries; i++) {
        if (pred()) return;
        await sleep(20);
      }
      throw new Error('Timed out: ' + label);
    };
    const capture = async (stage) => {
      if (!${JSON.stringify(process.env.CAPTURE_SCREENSHOTS === "1")}) return;
      window.__screenshotStage = stage;
      await wait(() => window.__screenshotDone === stage, 'screenshot ' + stage);
    };

    try {
      await wait(() => Boolean(document.querySelector('.dictionary-lookup-error')), 'dictionary inline error rendered');
      check(!document.querySelector('.definition.muted'), 'dictionary.noDefinitions must not render on lookup failure');
      const retryBtn = document.querySelector('.dictionary-lookup-error .inline-alert-action');
      check(Boolean(retryBtn) && retryBtn.textContent.includes('Retry'), 'Retry button rendered inside InlineAlert');
      check(state.lookupCalls === 1, 'initial lookup called once');

      // Ask AI button still works while in error state
      document.querySelector('.dictionary-ai-button').click();
      check(state.askAiClicks === 1, 'Ask AI action remains functional');

      await capture('error');

      // Click Retry -> verify loading spinner appears and failure was not cached
      state.failLookup = false;
      retryBtn.click();
      await wait(() => Boolean(document.querySelector('.dictionary-loading')), 'loading state shown on retry');
      check(!document.querySelector('.dictionary-lookup-error'), 'error cleared during retry');
      check(state.lookupCalls === 2, 'retry re-queried backend without hitting cache');

      await wait(() => typeof state.pendingResolve === 'function', 'retry fetch pending');
      state.pendingResolve();

      await wait(() => Boolean(document.querySelector('.dictionary-definitions')), 'definitions rendered after retry succeeds');
      check(document.querySelector('.definition-glosses').textContent.includes('cherry blossom'), 'definition text rendered');
      check(!document.querySelector('.dictionary-lookup-error'), 'error remains cleared');
      check(!document.querySelector('.anki-button').disabled, 'Anki button enabled once definitions load');

      await capture('recovered');

      document.getElementById('result').textContent = 'PASS';
    } catch (err) {
      document.getElementById('result').textContent = 'FAIL: ' + (err?.stack || err);
    }
  `, "dictionary-popover");
});
