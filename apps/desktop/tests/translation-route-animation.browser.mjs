import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { existsSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import test from "node:test";
import { build } from "esbuild";

const testDirectory = dirname(fileURLToPath(import.meta.url));
const browser = [process.env.PROGRAMFILES, process.env["PROGRAMFILES(X86)"], process.env.LOCALAPPDATA]
  .filter(Boolean).flatMap(root => [
    join(root, "Google/Chrome/Application/chrome.exe"),
    join(root, "Microsoft/Edge/Application/msedge.exe"),
  ]).find(existsSync);

const SHARED_BROWSER_HELPERS = `
  const check = (condition, message) => {
    if (!condition) throw new Error(message);
  };
  const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
  const rect = (element) => element.getBoundingClientRect();
  const waapiAnimations = (element) => element.getAnimations().filter((anim) => !anim.animationName);
  const cssAnimations = (element) => element.getAnimations().filter((anim) => Boolean(anim.animationName));
  const waitForSettled = async (element) => {
    for (let i = 0; i < 60; i++) {
      if (element.getAnimations({ subtree: true }).length === 0) return;
      await sleep(20);
    }
    throw new Error('Timed out waiting for animations to settle');
  };
  const parseTranslate = (transform) => {
    const match = /translate\\(([-\\d.]+)px,\\s*([-\\d.]+)px\\)/.exec(transform || '');
    if (!match) return null;
    return { x: Number(match[1]), y: Number(match[2]) };
  };
`;

async function runBrowserHarness(entryContents) {
  const bundle = await build({
    stdin: {
      resolveDir: join(testDirectory, ".."),
      loader: "tsx",
      contents: entryContents,
    },
    plugins: [{
      name: "locale-fixture",
      setup(buildPlugin) {
        buildPlugin.onResolve({ filter: /i18n\/catalog$/ }, () => ({ path: "locale-catalog", namespace: "fixture" }));
        buildPlugin.onLoad({ filter: /.*/, namespace: "fixture" }, () => ({
          resolveDir: join(testDirectory, ".."),
          contents: 'import zh from "./src/i18n/locales/zh-CN.json"; export const localeCatalog = [zh]; export const supportedUiLocales = ["zh-CN"]; export const localeResources = { "zh-CN": { translation: zh.translation } };',
        }));
      },
    }],
    bundle: true,
    write: false,
    outfile: "translation-route-animation-test.js",
    format: "esm",
    platform: "browser",
    jsx: "automatic",
    define: { "import.meta.env.VITE_VRCS_SESSION_TOKEN": '""' },
  });

  const directory = mkdtempSync(join(tmpdir(), "vrcs-route-anim-"));
  let browserProcess;
  let socket;
  try {
    const javascript = bundle.outputFiles.find((file) => file.path.endsWith(".js")).text;
    const stylesheet = bundle.outputFiles.find((file) => file.path.endsWith(".css")).text;
    const html = join(directory, "test.html");
    writeFileSync(
      html,
      `<style>${stylesheet}</style><div id="root"></div><pre id="result">PENDING</pre>`
      + `<script>window.addEventListener("error", event => { document.getElementById("result").textContent = "FAIL: " + (event.error?.stack || event.message); }); window.addEventListener("unhandledrejection", event => { document.getElementById("result").textContent = "FAIL: " + (event.reason?.stack || String(event.reason)); });</script>`
      + `<script type="module">${javascript.replace(/<\/script/gi, "<\\/script")}</script>`,
    );

    browserProcess = spawn(
      browser,
      [
        "--headless=new",
        ...(process.env.VRCS_BROWSER_NO_SANDBOX === "1" ? ["--no-sandbox"] : []),
        "--remote-debugging-port=0",
        "--disable-gpu",
        "--no-first-run",
        "--disable-background-networking",
        "--disable-extensions",
        "--window-size=1200,900",
        "--user-data-dir=" + join(directory, "profile"),
        pathToFileURL(html).href,
      ],
      { timeout: 30000 },
    );

    const endpoint = await new Promise((resolve, reject) => {
      let stderr = "";
      browserProcess.once("error", reject);
      browserProcess.once("exit", (code) => reject(new Error(`Browser exited: ${code} ${stderr}`)));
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
    let report;
    for (let i = 0; i < 150; i++) {
      const response = await send(
        "Runtime.evaluate",
        { expression: 'document.getElementById("result")?.textContent', returnByValue: true },
        sessionId,
      );
      report = response.result?.value;
      if (report && report !== "PENDING") break;
      await new Promise((resolve) => setTimeout(resolve, 100));
    }
    assert.equal(report, "PASS");
  } finally {
    socket?.close();
    if (browserProcess) {
      browserProcess.kill();
      await new Promise((resolve) => (browserProcess.exitCode !== null ? resolve() : browserProcess.once("exit", resolve)));
    }
    rmSync(directory, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
  }
}

test("adding, scrolling, removing, and reordering target languages animates smoothly without list jitter", {
  timeout: 45000,
  skip: !browser && "No installed Chrome or Edge executable was found.",
}, async () => {
  await runBrowserHarness(`
    import React, { useState } from 'react';
    import { createRoot } from 'react-dom/client';
    import { flushSync } from 'react-dom';
    import i18next from 'i18next';
    import { initReactI18next } from 'react-i18next';
    import zh from './src/i18n/locales/zh-CN.json';
    import { TranslationSettingsSection } from './src/settings/sections/TranslationSettingsSection';
    import './src/styles.css';
    import './src/styles/settings.css';
    import './src/styles/responsive.css';

    await i18next.use(initReactI18next).init({
      lng: 'zh-CN',
      resources: { 'zh-CN': { translation: zh.translation } },
    });

    const initialDraft = {
      schema_version: 37,
      asr: {
        backend: 'qwen_local_managed',
        active_profile_id: null,
        language: 'auto',
        speaker_languages: [],
        microphone_languages: [],
      },
      model_defaults: {
        translation: { backend: 'api', profile_id: null, model: '' },
      },
      translation: {
        mode: 'automatic',
        model_selection: { backend: 'api', profile_id: null, model: '', use_default_model: true },
        microphone_targets: [
          { target_language: 'ja', backend: 'api', profile_id: null, model: '', use_default_model: true, thinking_enabled: false },
        ],
        speaker_targets: [
          { target_language: 'zh-CN', backend: 'api', profile_id: null, model: '', use_default_model: true, thinking_enabled: false },
        ],
        prompt: {
          use_custom: false,
          custom_prompt: '',
          context_enabled: false,
          context_sources: [],
          max_context_messages: 5,
          max_context_chars: 1000,
        },
      },
      language_presets: [],
    };

    function Harness() {
      const [draft, setDraft] = useState(initialDraft);
      return (
        <div className="settings-surface" style={{ height: '420px', overflowY: 'auto' }}>
          <TranslationSettingsSection
            draft={draft}
            apiProfiles={[]}
            applySettings={(updater) => setDraft((current) => updater(current))}
          />
        </div>
      );
    }

    const root = createRoot(document.getElementById('root'));
    flushSync(() => root.render(<Harness />));
    ${SHARED_BROWSER_HELPERS}

    try {
      const scroller = document.querySelector('.settings-surface');
      await waitForSettled(scroller);

      const groups = [...document.querySelectorAll('.translation-route-group')];
      const group1 = groups[0];
      const addBtn1 = group1.querySelector('.translation-route-add');

      // 1. Add first extra target (1 -> 2 rows)
      const row0Before1 = rect(group1.querySelectorAll('.translation-route-row')[0]);
      const group1Before1 = rect(group1);
      flushSync(() => addBtn1.click());

      const rowsAfter1 = [...group1.querySelectorAll('.translation-route-row')];
      check(rowsAfter1.length === 2, 'First add creates 2 rows');
      check(waapiAnimations(rowsAfter1[0]).length === 0, 'Existing row 0 has no WAAPI FLIP animation on first add');
      check(waapiAnimations(rowsAfter1[1]).length === 0, 'New row 1 has no WAAPI FLIP animation on first add');
      check(
        cssAnimations(rowsAfter1[1]).some((anim) => anim.animationName === 'translation-item-in'),
        'New row 1 plays CSS entrance animation',
      );

      const row0Immed1 = rect(rowsAfter1[0]);
      check(
        Math.abs(row0Immed1.top - row0Before1.top) <= 0.5
          && Math.abs(row0Immed1.left - row0Before1.left) <= 0.5
          && Math.abs(row0Immed1.height - row0Before1.height) <= 0.5,
        'Existing row 0 does not jump immediately after first add',
      );

      const groupAnim1 = waapiAnimations(group1);
      check(groupAnim1.length === 1, 'Container runs height animation on first add');
      const groupKfs1 = groupAnim1[0].effect.getKeyframes();
      const heightDelta1 = parseFloat(groupKfs1[1].height) - parseFloat(groupKfs1[0].height);
      check(Math.abs(parseFloat(groupKfs1[0].height) - group1Before1.height) <= 1, 'Container height animation starts from pre-add height');

      const addAnims1 = waapiAnimations(addBtn1);
      check(addAnims1.length === 1, 'Add button runs FLIP animation on first add');
      const addFrom1 = parseTranslate(addAnims1[0].effect.getKeyframes()[0].transform);
      check(
        addFrom1 && Math.abs(addFrom1.x) <= 0.5 && Math.abs(addFrom1.y + heightDelta1) <= 1,
        'Add button FLIP offset matches negative container height delta without initial CSS transform snap',
      );

      await sleep(50);
      const row0Mid1 = rect(group1.querySelectorAll('.translation-route-row')[0]);
      check(
        Math.abs(row0Mid1.top - row0Before1.top) <= 0.5
          && Math.abs(row0Mid1.left - row0Before1.left) <= 0.5
          && Math.abs(row0Mid1.height - row0Before1.height) <= 0.5,
        'Existing row 0 stays still mid-animation after first add',
      );
      await waitForSettled(group1);
      const row0Settled1 = rect(group1.querySelectorAll('.translation-route-row')[0]);
      check(
        Math.abs(row0Settled1.top - row0Before1.top) <= 0.5
          && Math.abs(row0Settled1.left - row0Before1.left) <= 0.5,
        'Existing row 0 stays still after first add settles',
      );

      // 2. Add second extra target (2 -> 3 rows)
      const row0Before2 = rect(group1.querySelectorAll('.translation-route-row')[0]);
      const row1Before2 = rect(group1.querySelectorAll('.translation-route-row')[1]);
      flushSync(() => addBtn1.click());

      const rowsAfter2 = [...group1.querySelectorAll('.translation-route-row')];
      check(rowsAfter2.length === 3, 'Second add creates 3 rows');
      check(waapiAnimations(rowsAfter2[0]).length === 0, 'Existing row 0 has no WAAPI FLIP animation on second add');
      check(waapiAnimations(rowsAfter2[1]).length === 0, 'Existing row 1 has no WAAPI FLIP animation on second add');
      check(waapiAnimations(rowsAfter2[2]).length === 0, 'New row 2 has no WAAPI FLIP animation on second add');

      const row0Immed2 = rect(rowsAfter2[0]);
      const row1Immed2 = rect(rowsAfter2[1]);
      check(
        Math.abs(row0Immed2.top - row0Before2.top) <= 0.5
          && Math.abs(row0Immed2.left - row0Before2.left) <= 0.5
          && Math.abs(row1Immed2.top - row1Before2.top) <= 0.5
          && Math.abs(row1Immed2.left - row1Before2.left) <= 0.5,
        'Existing rows 0 and 1 do not jump immediately after second add',
      );
      await sleep(50);
      const row1Mid2 = rect(group1.querySelectorAll('.translation-route-row')[1]);
      check(
        Math.abs(row1Mid2.top - row1Before2.top) <= 0.5
          && Math.abs(row1Mid2.left - row1Before2.left) <= 0.5,
        'Existing row 1 stays still mid-animation after second add',
      );
      await waitForSettled(group1);

      // 3. Scroll the container and add on second target list
      scroller.scrollTop = 80;
      await sleep(50);
      const group2 = groups[1];
      const addBtn2 = group2.querySelector('.translation-route-add');
      const g2Row0Before = rect(group2.querySelectorAll('.translation-route-row')[0]);
      flushSync(() => addBtn2.click());

      const g2RowsAfter = [...group2.querySelectorAll('.translation-route-row')];
      check(g2RowsAfter.length === 2, 'Scrolled second list add creates 2 rows');
      check(waapiAnimations(g2RowsAfter[0]).length === 0, 'Existing row 0 in scrolled list has no WAAPI FLIP animation');
      const g2Row0After = rect(g2RowsAfter[0]);
      check(
        Math.abs(g2Row0After.top - g2Row0Before.top) <= 0.5
          && Math.abs(g2Row0After.left - g2Row0Before.left) <= 0.5,
        'Existing row 0 in scrolled list does not jump by scroll offset',
      );
      const g2GroupAnim = waapiAnimations(group2);
      check(g2GroupAnim.length === 1, 'Scrolled list container runs height animation');
      const g2Kfs = g2GroupAnim[0].effect.getKeyframes();
      const g2HeightDelta = parseFloat(g2Kfs[1].height) - parseFloat(g2Kfs[0].height);
      const g2AddAnims = waapiAnimations(addBtn2);
      check(g2AddAnims.length === 1, 'Scrolled list add button runs FLIP animation');
      const g2AddFrom = parseTranslate(g2AddAnims[0].effect.getKeyframes()[0].transform);
      check(
        g2AddFrom && Math.abs(g2AddFrom.x) <= 0.5 && Math.abs(g2AddFrom.y + g2HeightDelta) <= 1,
        'Scrolled list add button FLIP delta matches height delta, not scrollTop',
      );
      await waitForSettled(group2);

      // 4. Remove the last row in group1 (3 -> 2 rows)
      const row0BeforeRemove = rect(group1.querySelectorAll('.translation-route-row')[0]);
      const row1BeforeRemove = rect(group1.querySelectorAll('.translation-route-row')[1]);
      const deleteBtn2 = group1.querySelectorAll('.translation-route-row')[2].querySelector('.translation-route-actions button:last-child');
      flushSync(() => deleteBtn2.click());
      await sleep(140);

      const remainingAfterRemove = [...group1.querySelectorAll('.translation-route-row')];
      check(remainingAfterRemove.length === 2, 'Removing third row leaves 2 rows');
      check(waapiAnimations(remainingAfterRemove[0]).length === 0, 'Remaining row 0 has no spurious WAAPI FLIP animation on remove');
      check(waapiAnimations(remainingAfterRemove[1]).length === 0, 'Remaining row 1 has no spurious WAAPI FLIP animation on remove');
      const row0DuringRemove = rect(remainingAfterRemove[0]);
      const row1DuringRemove = rect(remainingAfterRemove[1]);
      check(
        Math.abs(row0DuringRemove.height - row0BeforeRemove.height) <= 1
          && Math.abs(row1DuringRemove.height - row1BeforeRemove.height) <= 1
          && Math.abs(row0DuringRemove.top - row0BeforeRemove.top) <= 0.5
          && Math.abs(row1DuringRemove.top - row1BeforeRemove.top) <= 0.5,
        'Remaining rows do not stretch or shift vertically during container shrink',
      );
      await waitForSettled(group1);

      // 5. Reorder rows (Move Down on row 0)
      const moveRow0Before = rect(group1.querySelectorAll('.translation-route-row')[0]);
      const moveRow1Before = rect(group1.querySelectorAll('.translation-route-row')[1]);
      const expectedSwapDelta = moveRow1Before.top - moveRow0Before.top;
      const moveDownBtn = group1.querySelectorAll('.translation-route-row')[0].querySelectorAll('.translation-route-actions button')[1];
      flushSync(() => moveDownBtn.click());

      const swappedRows = [...group1.querySelectorAll('.translation-route-row')];
      const swapAnim0 = waapiAnimations(swappedRows[0]);
      const swapAnim1 = waapiAnimations(swappedRows[1]);
      check(swapAnim0.length === 1 && swapAnim1.length === 1, 'Both swapped rows run WAAPI FLIP animations');
      const from0 = parseTranslate(swapAnim0[0].effect.getKeyframes()[0].transform);
      const from1 = parseTranslate(swapAnim1[0].effect.getKeyframes()[0].transform);
      check(
        from0 && from1
          && Math.abs(from0.y - expectedSwapDelta) <= 1
          && Math.abs(from1.y + expectedSwapDelta) <= 1,
        'Swapped rows animate by equal-and-opposite +/-deltaY',
      );
      await waitForSettled(group1);

      root.unmount();
      document.getElementById('result').textContent = 'PASS';
    } catch (error) {
      document.getElementById('result').textContent = 'FAIL: ' + (error?.stack || error?.message || String(error));
    }
  `);
});

test("learning source and explanation language fields animate add, scroll, reorder, and remove smoothly", {
  timeout: 45000,
  skip: !browser && "No installed Chrome or Edge executable was found.",
}, async () => {
  await runBrowserHarness(`
    import React, { useState } from 'react';
    import { createRoot } from 'react-dom/client';
    import { flushSync } from 'react-dom';
    import i18next from 'i18next';
    import { initReactI18next } from 'react-i18next';
    import zh from './src/i18n/locales/zh-CN.json';
    import { LearningLanguagePresetField } from './src/learning/components/LearningLanguagePresetField';
    import './src/styles.css';
    import './src/styles/settings.css';
    import './src/styles/layout/learning-workspace.css';
    import './src/styles/responsive.css';

    await i18next.use(initReactI18next).init({
      lng: 'zh-CN',
      resources: { 'zh-CN': { translation: zh.translation } },
    });

    function Harness() {
      const [speaking, setSpeaking] = useState({ languages: [], defaultLanguage: 'auto' });
      const [explainIn, setExplainIn] = useState({ languages: ['zh-CN'], defaultLanguage: 'zh-CN' });
      return (
        <div className="settings-surface" style={{ height: '320px', overflowY: 'auto', padding: '16px' }}>
          <div className="learning-ai-settings-grid">
            <LearningLanguagePresetField
              label={i18next.t('learning.ai.speaking')}
              hint={i18next.t('learning.ai.speakingHint')}
              languages={speaking.languages}
              defaultLanguage={speaking.defaultLanguage}
              fallbackValue="auto"
              fallbackLabel={i18next.t('learning.ai.autoSpeaking')}
              onChange={(languages, defaultLanguage) => setSpeaking({ languages, defaultLanguage })}
            />
            <LearningLanguagePresetField
              label={i18next.t('learning.ai.explainIn')}
              hint={i18next.t('learning.ai.explainInHint')}
              languages={explainIn.languages}
              defaultLanguage={explainIn.defaultLanguage}
              fallbackValue="ui"
              fallbackLabel={i18next.t('learning.ai.followUiLanguage')}
              onChange={(languages, defaultLanguage) => setExplainIn({ languages, defaultLanguage })}
            />
          </div>
        </div>
      );
    }

    const root = createRoot(document.getElementById('root'));
    flushSync(() => root.render(<Harness />));
    ${SHARED_BROWSER_HELPERS}

    try {
      const scroller = document.querySelector('.settings-surface');
      await waitForSettled(scroller);

      const groups = [...document.querySelectorAll('.learning-language-preset-field')];
      const group1 = groups[0];
      const group2 = groups[1];
      const addBtn1 = group1.querySelector('.translation-route-add');

      // 1. 0 -> 1 add
      check(Boolean(group1.querySelector('.learning-route-empty')), 'Field 1 starts with empty fallback box');
      const group1Before01 = rect(group1);
      flushSync(() => addBtn1.click());

      const rows01 = [...group1.querySelectorAll('.translation-route-row')];
      check(rows01.length === 1 && !group1.querySelector('.learning-route-empty'), '0 -> 1 add replaces empty fallback with 1 row');
      check(waapiAnimations(rows01[0]).length === 0, 'New row 0 on 0 -> 1 add has no WAAPI FLIP animation');
      check(
        cssAnimations(rows01[0]).some((anim) => anim.animationName === 'translation-item-in'),
        'New row 0 on 0 -> 1 add plays CSS entrance animation',
      );
      const groupAnim01 = waapiAnimations(group1);
      check(groupAnim01.length === 1, 'Container runs height animation on 0 -> 1 add');
      const kfs01 = groupAnim01[0].effect.getKeyframes();
      const heightDelta01 = parseFloat(kfs01[1].height) - parseFloat(kfs01[0].height);
      check(Math.abs(parseFloat(kfs01[0].height) - group1Before01.height) <= 1, '0 -> 1 height animation starts from pre-add height');
      const addAnims01 = waapiAnimations(addBtn1);
      check(addAnims01.length === 1, 'Add button runs FLIP animation on 0 -> 1 add');
      const addFrom01 = parseTranslate(addAnims01[0].effect.getKeyframes()[0].transform);
      check(
        addFrom01 && Math.abs(addFrom01.x) <= 0.5 && Math.abs(addFrom01.y + heightDelta01) <= 1,
        'Add button FLIP delta on 0 -> 1 matches negative height delta',
      );
      await waitForSettled(group1);

      // 2. 1 -> 2 add
      const row0Before12 = rect(group1.querySelectorAll('.translation-route-row')[0]);
      flushSync(() => addBtn1.click());

      const rows12 = [...group1.querySelectorAll('.translation-route-row')];
      check(rows12.length === 2, '1 -> 2 add creates 2 rows');
      check(waapiAnimations(rows12[0]).length === 0, 'Existing row 0 has no WAAPI FLIP animation on 1 -> 2 add');
      check(waapiAnimations(rows12[1]).length === 0, 'New row 1 has no WAAPI FLIP animation on 1 -> 2 add');
      check(
        cssAnimations(rows12[1]).some((anim) => anim.animationName === 'translation-item-in'),
        'New row 1 plays CSS entrance animation',
      );
      const row0Immed12 = rect(rows12[0]);
      check(
        Math.abs(row0Immed12.top - row0Before12.top) <= 0.5
          && Math.abs(row0Immed12.left - row0Before12.left) <= 0.5
          && Math.abs(row0Immed12.height - row0Before12.height) <= 0.5,
        'Existing row 0 does not move or stretch on 1 -> 2 add',
      );
      const groupAnim12 = waapiAnimations(group1);
      check(groupAnim12.length === 1, 'Container runs height animation on 1 -> 2 add');
      const kfs12 = groupAnim12[0].effect.getKeyframes();
      const heightDelta12 = parseFloat(kfs12[1].height) - parseFloat(kfs12[0].height);
      const addAnims12 = waapiAnimations(addBtn1);
      check(addAnims12.length === 1, 'Add button runs FLIP animation on 1 -> 2 add');
      const addFrom12 = parseTranslate(addAnims12[0].effect.getKeyframes()[0].transform);
      check(
        addFrom12 && Math.abs(addFrom12.x) <= 0.5 && Math.abs(addFrom12.y + heightDelta12) <= 1,
        'Add button FLIP delta on 1 -> 2 matches negative height delta',
      );
      await waitForSettled(group1);

      // 3. Scroll + add on second field (explainIn)
      scroller.scrollTop = 80;
      await sleep(50);
      const addBtn2 = group2.querySelector('.translation-route-add');
      const g2Row0Before = rect(group2.querySelectorAll('.translation-route-row')[0]);
      flushSync(() => addBtn2.click());

      const g2RowsAfter = [...group2.querySelectorAll('.translation-route-row')];
      check(g2RowsAfter.length === 2, 'Scrolled field 2 add creates 2 rows');
      check(waapiAnimations(g2RowsAfter[0]).length === 0, 'Existing row 0 in scrolled field 2 has no WAAPI FLIP animation');
      const g2Row0After = rect(g2RowsAfter[0]);
      check(
        Math.abs(g2Row0After.top - g2Row0Before.top) <= 0.5
          && Math.abs(g2Row0After.left - g2Row0Before.left) <= 0.5,
        'Existing row 0 in scrolled field 2 does not jump by scroll offset',
      );
      const g2GroupAnim = waapiAnimations(group2);
      check(g2GroupAnim.length === 1, 'Scrolled field 2 runs height animation');
      const g2Kfs = g2GroupAnim[0].effect.getKeyframes();
      const g2HeightDelta = parseFloat(g2Kfs[1].height) - parseFloat(g2Kfs[0].height);
      const g2AddAnims = waapiAnimations(addBtn2);
      check(g2AddAnims.length === 1, 'Scrolled field 2 add button runs FLIP animation');
      const g2AddFrom = parseTranslate(g2AddAnims[0].effect.getKeyframes()[0].transform);
      check(
        g2AddFrom && Math.abs(g2AddFrom.x) <= 0.5 && Math.abs(g2AddFrom.y + g2HeightDelta) <= 1,
        'Scrolled field 2 add button FLIP offset matches -heightDelta',
      );
      await waitForSettled(group2);

      // 4. Reorder (Move Down on row 0 in field 1)
      const moveRow0Before = rect(group1.querySelectorAll('.translation-route-row')[0]);
      const moveRow1Before = rect(group1.querySelectorAll('.translation-route-row')[1]);
      const expectedSwapDelta = moveRow1Before.top - moveRow0Before.top;
      const moveDownBtn = group1.querySelectorAll('.translation-route-row')[0].querySelectorAll('.translation-route-actions button')[1];
      flushSync(() => moveDownBtn.click());

      const swappedRows = [...group1.querySelectorAll('.translation-route-row')];
      const swapAnim0 = waapiAnimations(swappedRows[0]);
      const swapAnim1 = waapiAnimations(swappedRows[1]);
      check(swapAnim0.length === 1 && swapAnim1.length === 1, 'Both swapped rows in learning field run WAAPI FLIP animations');
      const from0 = parseTranslate(swapAnim0[0].effect.getKeyframes()[0].transform);
      const from1 = parseTranslate(swapAnim1[0].effect.getKeyframes()[0].transform);
      check(
        from0 && from1
          && Math.abs(from0.y - expectedSwapDelta) <= 1
          && Math.abs(from1.y + expectedSwapDelta) <= 1,
        'Swapped rows in learning field animate by equal-and-opposite +/-deltaY',
      );
      await waitForSettled(group1);

      // 5a. Remove 2 -> 1
      const row0BeforeRemove = rect(group1.querySelectorAll('.translation-route-row')[0]);
      const row1ToDelete = group1.querySelectorAll('.translation-route-row')[1];
      const deleteBtn1 = row1ToDelete.querySelector('.translation-route-actions button:last-child');
      flushSync(() => deleteBtn1.click());

      check(row1ToDelete.classList.contains('is-removing'), 'Deleting row immediately gets .is-removing class');
      const controlsDuringExit = [...row1ToDelete.querySelectorAll('button')];
      check(controlsDuringExit.length >= 4 && controlsDuringExit.every((button) => button.disabled), 'Controls on removing row are disabled during exit');

      await sleep(140);
      const remaining21 = [...group1.querySelectorAll('.translation-route-row')];
      check(remaining21.length === 1, 'Removing second row leaves 1 row');
      check(waapiAnimations(remaining21[0]).length === 0, 'Remaining row 0 has no spurious WAAPI FLIP animation on 2 -> 1 remove');
      const row0DuringRemove = rect(remaining21[0]);
      check(
        Math.abs(row0DuringRemove.height - row0BeforeRemove.height) <= 1
          && Math.abs(row0DuringRemove.top - row0BeforeRemove.top) <= 0.5,
        'Remaining row keeps its height and position during 2 -> 1 shrink',
      );
      await waitForSettled(group1);

      // 5b. Remove last row 1 -> 0
      const lastRow = group1.querySelector('.translation-route-row');
      const group1Before10 = rect(group1);
      flushSync(() => lastRow.querySelector('.translation-route-actions button:last-child').click());
      check(lastRow.classList.contains('is-removing'), 'Last row gets .is-removing class during 1 -> 0 exit');

      await sleep(140);
      check(group1.querySelectorAll('.translation-route-row').length === 0, 'Removing last row leaves 0 rows');
      const emptyBox = group1.querySelector('.learning-route-empty');
      check(Boolean(emptyBox), 'Removing last row restores .learning-route-empty');
      const groupAnim10 = waapiAnimations(group1);
      check(groupAnim10.length === 1, 'Container runs height animation on 1 -> 0 remove');
      const kfs10 = groupAnim10[0].effect.getKeyframes();
      check(Math.abs(parseFloat(kfs10[0].height) - group1Before10.height) <= 1, '1 -> 0 height animation starts from single-row height');
      check(parseFloat(kfs10[1].height) < parseFloat(kfs10[0].height), '1 -> 0 height animation shrinks toward empty state height');
      await waitForSettled(group1);

      root.unmount();
      document.getElementById('result').textContent = 'PASS';
    } catch (error) {
      document.getElementById('result').textContent = 'FAIL: ' + (error?.stack || error?.message || String(error));
    }
  `);
});
