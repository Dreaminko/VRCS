import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import test from "node:test";
import { build } from "esbuild";

const testDirectory = dirname(fileURLToPath(import.meta.url));
const browser = [
  process.env.VRCS_BROWSER_PATH,
  "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
  "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
  "/Applications/Chromium.app/Contents/MacOS/Chromium",
  "/usr/bin/google-chrome-stable",
  "/usr/bin/google-chrome",
  "/usr/bin/chromium",
  "/usr/bin/chromium-browser",
  ...[process.env.PROGRAMFILES, process.env["PROGRAMFILES(X86)"], process.env.LOCALAPPDATA]
    .filter(Boolean).flatMap(root => [
      join(root, "Google/Chrome/Application/chrome.exe"),
      join(root, "Microsoft/Edge/Application/msedge.exe"),
    ]),
].filter(Boolean).find(existsSync);

test("subtitle bubble supports right-click long press for sentence analysis and preserves primary breakdown & context menu", {
  timeout: 60000, skip: !browser && "Chrome or Edge is required",
}, async () => {
  const bundle = await build({
    stdin: { resolveDir: join(testDirectory, ".."), loader: "tsx", contents: `
      import React, { useState } from 'react';
      import { createRoot } from 'react-dom/client';
      import { flushSync } from 'react-dom';
      import i18next from 'i18next';
      import { initReactI18next } from 'react-i18next';
      import locale from './src/i18n/locales/zh-CN.json';
      import { SubtitleBubble } from './src/subtitles/components/SubtitleBubble';
      import './src/styles.css';

      await i18next.use(initReactI18next).init({
        lng: 'zh-CN',
        resources: { 'zh-CN': { translation: locale.translation } },
      });

      window.requestAnimationFrame = callback => setTimeout(() => callback(performance.now()), 16);
      window.cancelAnimationFrame = id => clearTimeout(id);

      const singleSubtitle = {
        id: 1,
        text: '今日はいい天気ですね。',
        language: 'ja',
        created_at: '2026-10-25T00:00:00Z',
        started_at: null,
        ended_at: null,
        source: 'speaker',
        speaker: { id: 'actor-1', index: 1 },
        translations: [{
          text: '今天天气真好啊。',
          source_language: 'ja',
          target_language: 'zh-CN',
          provider: 'openai',
          model: null,
          created_at: '2026-10-25T00:00:00Z',
        }],
      };

      const secondSubtitle = {
        ...singleSubtitle,
        id: 2,
        text: 'ええ、そうですね。',
        created_at: '2026-10-25T00:00:01Z',
      };

      const sentenceSegments = [
        { text: '今日は', reading: 'きょうは', role: '话题', explanation: '今天' },
        { text: 'いい天気ですね', reading: 'いいてんきですね', role: '谓语分句', explanation: '天气真好啊' },
      ];

      const sentenceCalls = [];
      const selectionCalls = [];
      let setAnalysisState;
      let setPopoverOpenState;
      let setSelectionModeState;
      let pendingFinishAnalysis = null;

      function Fixture() {
        const [analysis, setAnalysis] = useState(undefined);
        const [popoverOpen, setPopoverOpen] = useState(false);
        const [selectionMode, setSelectionMode] = useState(false);

        setAnalysisState = setAnalysis;
        setPopoverOpenState = setPopoverOpen;
        setSelectionModeState = setSelectionMode;

        const onAnalyzeSentence = async (subtitle, options = {}) => {
          sentenceCalls.push({ id: subtitle.id, options });
          const taskType = options.taskType ?? 'sentence_analysis';
          const key = 'subtitle:' + subtitle.id;
          setAnalysis({
            key,
            anchorSubtitleId: subtitle.id,
            sourceText: subtitle.text,
            itemId: 101,
            status: 'analyzing',
            taskType,
            analysis: null,
            error: '',
          });
          if (options.openPopover ?? true) {
            setPopoverOpen(true);
          }
          pendingFinishAnalysis = () => {
            const segments = taskType === 'word_for_word_breakdown'
              ? [
                  { text: '今日は', reading: 'きょうは', role: '主题', explanation: '今天' },
                  { text: 'いい', reading: null, role: '形容词', explanation: '好' },
                  { text: '天気', reading: 'てんき', role: '名词', explanation: '天气' },
                ]
              : sentenceSegments;
            setAnalysis({
              key,
              anchorSubtitleId: subtitle.id,
              sourceText: subtitle.text,
              itemId: 101,
              status: 'completed',
              taskType,
              analysis: {
                task_type: taskType,
                summary: '赞叹今天天气很好的表达。',
                sentence_translation: '今天天气真好啊。',
                segments,
                grammar_points: [],
                uncertainties: [],
                examples: [],
                confidence: 'high',
                provider: 'openai',
                model: 'gpt-test',
                prompt_version: 'v1',
              },
              error: '',
              inlineSegments: segments,
              inlineBreakdownReady: taskType === 'word_for_word_breakdown',
            });
          };
        };

        const onAnalyzeSelection = async (subtitles, anchorSubtitleId, options = {}) => {
          selectionCalls.push({
            ids: subtitles.map(item => item.id),
            anchorSubtitleId,
            options,
          });
          setAnalysis({
            key: 'subtitles:' + subtitles.map(item => item.id).join(','),
            anchorSubtitleId,
            sourceText: subtitles.map(item => item.text).join(' '),
            itemId: 202,
            status: 'analyzing',
            taskType: options.taskType ?? 'sentence_analysis',
            analysis: null,
            error: '',
          });
          if (options.openPopover ?? true) {
            setPopoverOpen(true);
          }
        };

        return (
          <div style={{ padding: 24 }}>
            <div id="external-selection-target" style={{ userSelect: 'text' }}>External selectable phrase</div>
            <SubtitleBubble
              subtitle={singleSubtitle}
              focused={false}
              selected={selectionMode}
              selection={selectionMode ? [singleSubtitle, secondSubtitle] : null}
              analysis={analysis}
              analysisPopoverOpen={popoverOpen}
              onClearSelection={() => {}}
              onSelect={async () => {}}
              onAnalyzeSentence={onAnalyzeSentence}
              onAnalyzeSelection={onAnalyzeSelection}
              onOpenQuickAnalysis={() => setPopoverOpen(true)}
              onCloseQuickAnalysis={() => setPopoverOpen(false)}
              onDismissQuickAnalysis={(key) => {
                setAnalysis((current) => (current?.key === key ? undefined : current));
                setPopoverOpen(false);
              }}
              onCopyFeedback={() => {}}
            />
          </div>
        );
      }

      const root = createRoot(document.getElementById('root'));
      flushSync(() => root.render(<Fixture />));

      const check = (condition, message) => {
        if (!condition) throw new Error(message);
      };
      const wait = async (predicate, label = 'predicate') => {
        for (let i = 0; i < 200; i++) {
          if (predicate()) return;
          await new Promise(resolve => setTimeout(resolve, 20));
        }
        const diag = {
          ring: ring() ? { action: ring().dataset.action, className: ring().getAttribute('class') } : null,
          selection: window.getSelection()?.toString() ?? '',
          popover: Boolean(popover()),
          menu: Boolean(menu()),
          sentenceCalls: sentenceCalls.length,
        };
        throw new Error('Timed out waiting for: ' + label + ' ' + JSON.stringify(diag));
      };
      const settle = (ms = 40) => new Promise(resolve => setTimeout(resolve, ms));

      const bubble = () => document.querySelector('.bubble');
      const article = () => document.querySelector('article.message-group');
      const ring = () => document.querySelector('.bubble-long-press-ring');
      const menu = () => document.querySelector('.subtitle-context-menu');
      const popover = () => document.querySelector('.subtitle-analysis-popover');

      const bubbleCenter = () => {
        const rect = bubble().getBoundingClientRect();
        return { x: rect.left + rect.width / 2, y: rect.top + rect.height / 2 };
      };

      const dispatchPointer = (target, type, button, x, y, pointerId = 1, pointerType = 'mouse') => {
        const buttons = type === 'pointerup' || type === 'pointercancel'
          ? 0
          : button === 2 ? 2 : 1;
        flushSync(() => target.dispatchEvent(new PointerEvent(type, {
          bubbles: true,
          cancelable: true,
          pointerId,
          isPrimary: true,
          pointerType,
          button,
          buttons,
          clientX: x,
          clientY: y,
        })));
      };

      const dispatchContextMenu = (target, x, y) => {
        let defaultPrevented = false;
        flushSync(() => {
          const event = new MouseEvent('contextmenu', {
            bubbles: true,
            cancelable: true,
            button: 2,
            clientX: x,
            clientY: y,
          });
          target.dispatchEvent(event);
          defaultPrevented = event.defaultPrevented;
        });
        return defaultPrevented;
      };

      const closeMenuAndResetAnalysis = async () => {
        if (menu()) {
          flushSync(() => document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })));
          await wait(() => !menu(), 'context menu close');
        }
        if (popover()) {
          flushSync(() => document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })));
          await wait(() => !popover(), 'popover close');
        }
        flushSync(() => {
          setAnalysisState(undefined);
          setPopoverOpenState(false);
          setSelectionModeState(false);
        });
        window.getSelection()?.removeAllRanges();
        await settle(60);
      };

      try {
        await wait(() => bubble(), 'bubble mount');
        const pt = bubbleCenter();

        // 1. Windows-style right-click long press: runs sentence_analysis inline without opening popover
        dispatchPointer(bubble(), 'pointerdown', 2, pt.x, pt.y, 11);
        await wait(() => ring()?.dataset.action === 'secondary', 'secondary hold ring appears');
        await wait(() => sentenceCalls.length === 1, 'sentence_analysis triggered');
        check(sentenceCalls[0].options.taskType === 'sentence_analysis', 'triggers sentence_analysis');
        check(sentenceCalls[0].options.openPopover === false, 'does not open quick analysis popover automatically');
        check(sentenceCalls[0].options.force === false, 'uses force: false');
        check(!popover(), 'quick analysis popover stays closed while analyzing');

        // Hold right button past the 400ms mark AFTER completion while secondaryEnabled has become false
        await settle(600);
        dispatchPointer(bubble(), 'pointerup', 2, pt.x, pt.y, 11);
        dispatchContextMenu(article(), pt.x, pt.y);
        await settle(80);
        check(!menu(), 'releasing held right button after completion must not open context menu');

        // Complete sentence_analysis: inline clausal tokens + hover tooltip + 分析完成 button appear; popover remains closed
        flushSync(() => pendingFinishAnalysis?.());
        await wait(() => document.querySelectorAll('.bubble-word-token').length === 2, 'inline clause tokens appear');
        check(!popover(), 'quick analysis popover remains closed after completion');
        const clauseTokens = [...document.querySelectorAll('.bubble-word-token')];
        check(clauseTokens.map(el => el.textContent).join('|') === '今日は|いい天気ですね', 'renders clausal segments inline');
        flushSync(() => clauseTokens[1].dispatchEvent(new MouseEvent('mouseover', { bubbles: true })));
        await wait(() => document.querySelector('.subtitle-word-tooltip'), 'hovering clause token shows tooltip');
        check(document.querySelector('.subtitle-word-tooltip').textContent.includes('谓语分句'), 'tooltip shows clause role');

        const doneBtn = document.querySelector('.subtitle-analysis-feedback.success');
        check(doneBtn, 'analysis complete action button is visible');
        flushSync(() => doneBtn.click());
        await wait(() => popover(), 'clicking analysis complete button opens detailed analysis popover');

        // Second right-click long-press after completion forces re-analysis inline without opening popover
        flushSync(() => document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })));
        await wait(() => !popover(), 'popover closes before repeat right-click long-press');
        dispatchPointer(bubble(), 'pointerdown', 2, pt.x, pt.y, 21);
        await wait(() => ring()?.dataset.action === 'secondary', 'repeat secondary hold ring appears');
        await wait(() => sentenceCalls.length === 2, 'repeat right-click long-press triggers re-analysis');
        check(sentenceCalls[1].options.taskType === 'sentence_analysis', 'repeat triggers sentence_analysis');
        check(sentenceCalls[1].options.openPopover === false, 'repeat keeps quick analysis popover closed');
        check(sentenceCalls[1].options.force === true, 'repeat uses force: true after completion');
        check(!popover(), 'popover stays closed on repeat right-click long-press');
        dispatchPointer(bubble(), 'pointerup', 2, pt.x, pt.y, 21);
        dispatchContextMenu(article(), pt.x, pt.y);
        await settle(60);
        check(!menu(), 'repeat right-click long-press suppresses trailing context menu');

        // 2. Subsequent normal short right-click opens context menu
        await closeMenuAndResetAnalysis();
        dispatchPointer(bubble(), 'pointerdown', 2, pt.x, pt.y, 12);
        await settle(50);
        dispatchPointer(bubble(), 'pointerup', 2, pt.x, pt.y, 12);
        dispatchContextMenu(article(), pt.x, pt.y);
        await wait(() => menu(), 'normal short right-click opens context menu');
        check(sentenceCalls.length === 2, 'short right-click does not trigger sentence_analysis');

        // 3. Move cancellation retracts ring and does not trigger analysis
        await closeMenuAndResetAnalysis();
        dispatchPointer(bubble(), 'pointerdown', 2, pt.x, pt.y, 13);
        await wait(() => ring()?.dataset.action === 'secondary', 'ring appears before move');
        dispatchPointer(window, 'pointermove', 2, pt.x + 14, pt.y, 13);
        await wait(() => !ring(), 'ring retracts after pointer move > 6px');
        await settle(700);
        dispatchPointer(bubble(), 'pointerup', 2, pt.x + 14, pt.y, 13);
        check(sentenceCalls.length === 2, 'cancelled move does not trigger sentence_analysis');

        // 4a. Linux/macOS-style contextmenu on press-down: short right-click defers menu until pointerup
        await closeMenuAndResetAnalysis();
        dispatchPointer(bubble(), 'pointerdown', 2, pt.x, pt.y, 14);
        dispatchContextMenu(article(), pt.x, pt.y);
        await settle(50);
        check(!menu(), 'contextmenu on press-down is deferred while waiting for release/hold');
        dispatchPointer(bubble(), 'pointerup', 2, pt.x, pt.y, 14);
        await wait(() => menu(), 'deferred contextmenu opens on short pointerup');
        check(sentenceCalls.length === 2, 'deferred short right-click does not trigger sentence_analysis');

        // 4b. Linux/macOS-style contextmenu on press-down: long right-click triggers analysis and does NOT open menu
        await closeMenuAndResetAnalysis();
        dispatchPointer(bubble(), 'pointerdown', 2, pt.x, pt.y, 15);
        dispatchContextMenu(article(), pt.x, pt.y);
        await wait(() => ring()?.dataset.action === 'secondary', 'secondary ring after press-down contextmenu');
        await wait(() => sentenceCalls.length === 3, 'sentence_analysis triggers when held after press-down contextmenu');
        await settle(50);
        dispatchPointer(bubble(), 'pointerup', 2, pt.x, pt.y, 15);
        await settle(80);
        check(!menu(), 'long press after press-down contextmenu must not open deferred context menu');

        // 5. Existing text selection does not block right-click long-press, while still blocking left-click long-press
        await closeMenuAndResetAnalysis();
        const selectionTarget = document.getElementById('external-selection-target');
        const range = document.createRange();
        range.selectNodeContents(selectionTarget);
        const sel = window.getSelection();
        sel.removeAllRanges();
        sel.addRange(range);
        check(sel.toString().trim().length > 0, 'text selection is active');

        dispatchPointer(bubble(), 'pointerdown', 0, pt.x, pt.y, 16);
        await settle(220);
        check(!ring(), 'left-click long-press stays disabled while text is selected');
        dispatchPointer(bubble(), 'pointerup', 0, pt.x, pt.y, 16);

        dispatchPointer(bubble(), 'pointerdown', 2, pt.x, pt.y, 17);
        await wait(() => ring()?.dataset.action === 'secondary', 'right-click long-press activates even with active text selection');
        await wait(() => sentenceCalls.length === 4, 'right-click long-press completes with active text selection');
        dispatchPointer(bubble(), 'pointerup', 2, pt.x, pt.y, 17);
        dispatchContextMenu(article(), pt.x, pt.y);
        await settle(60);
        check(!menu(), 'context menu stays suppressed after text-selected right-click long-press');

        // 6. Left-click long-press regression (word_for_word_breakdown)
        await closeMenuAndResetAnalysis();
        dispatchPointer(bubble(), 'pointerdown', 0, pt.x, pt.y, 18);
        await wait(() => ring()?.dataset.action === 'primary', 'primary hold ring appears');
        await wait(() => sentenceCalls.length === 5, 'left-click long-press triggers breakdown');
        check(sentenceCalls[4].options.taskType === 'word_for_word_breakdown', 'left-click long-press runs word_for_word_breakdown');
        check(sentenceCalls[4].options.openPopover === false, 'left-click long-press keeps popover closed');
        dispatchPointer(bubble(), 'pointerup', 0, pt.x, pt.y, 18);

        // 7. Multi-selection mode: left-click long-press disabled, right-click long-press triggers onAnalyzeSelection without opening popover
        await closeMenuAndResetAnalysis();
        flushSync(() => setSelectionModeState(true));
        await settle(40);

        dispatchPointer(bubble(), 'pointerdown', 0, pt.x, pt.y, 19);
        await settle(220);
        check(!ring(), 'left-click long-press is disabled in multi-selection mode');
        dispatchPointer(bubble(), 'pointerup', 0, pt.x, pt.y, 19);

        dispatchPointer(bubble(), 'pointerdown', 2, pt.x, pt.y, 20);
        await wait(() => ring()?.dataset.action === 'secondary', 'right-click long-press activates in multi-selection mode');
        await wait(() => selectionCalls.length === 1, 'multi-selection right-click long-press triggers onAnalyzeSelection');
        check(selectionCalls[0].ids.join(',') === '1,2', 'passes all selected subtitles to onAnalyzeSelection');
        check(selectionCalls[0].anchorSubtitleId === 1, 'anchors analysis popover on pressed subtitle');
        check(selectionCalls[0].options.force === false, 'multi-selection right-click long-press uses force: false');
        check(selectionCalls[0].options.openPopover === false, 'multi-selection right-click long-press keeps popover closed');
        check(!popover(), 'multi-selection quick analysis popover stays closed');
        dispatchPointer(bubble(), 'pointerup', 2, pt.x, pt.y, 20);
        dispatchContextMenu(article(), pt.x, pt.y);
        await settle(60);
        check(!menu(), 'multi-selection right-click long-press suppresses trailing context menu');

        // 8. Exit analysis button restores plain-text bubble and closes popover
        await closeMenuAndResetAnalysis();
        dispatchPointer(bubble(), 'pointerdown', 2, pt.x, pt.y, 22);
        await wait(() => sentenceCalls.length === 6, 'sentence_analysis triggers before exit check');
        dispatchPointer(bubble(), 'pointerup', 2, pt.x, pt.y, 22);
        dispatchContextMenu(article(), pt.x, pt.y);
        await settle(40);
        flushSync(() => pendingFinishAnalysis?.());
        await wait(() => document.querySelectorAll('.bubble-word-token').length === 2, 'tokens appear before exit');
        const completedDoneBtn = document.querySelector('.subtitle-analysis-feedback.success');
        const completedExitBtn = document.querySelector('.subtitle-analysis-cancel');
        check(completedExitBtn?.textContent?.includes('退出分析'), 'exit analysis button is rendered');
        check(completedDoneBtn, 'completed analysis button is rendered');
        check(
          Math.abs(completedDoneBtn.getBoundingClientRect().height - completedExitBtn.getBoundingClientRect().height) <= 1,
          'view analysis and exit analysis buttons share matching height',
        );
        const doneStyle = getComputedStyle(completedDoneBtn);
        check(doneStyle.borderStyle === 'solid', 'view analysis button uses bordered chip style');
        check(doneStyle.backgroundColor !== 'rgba(0, 0, 0, 0)', 'view analysis button uses chip fill background');
        flushSync(() => completedDoneBtn.click());
        await wait(() => popover(), 'popover opens before exiting analysis');
        flushSync(() => completedExitBtn.click());
        await wait(() => document.querySelectorAll('.bubble-word-token').length === 0, 'tokens clear after exit');
        check(document.querySelector('.bubble-original')?.textContent === singleSubtitle.text, 'restores plain-text subtitle');
        await wait(() => !popover(), 'popover closes after exit');
        await wait(() => !document.querySelector('.subtitle-analysis-feedback.success') && !document.querySelector('.subtitle-analysis-cancel'), 'analysis action bar unmounts after exit');

        document.getElementById('result').textContent = 'PASS';
      } catch (error) {
        document.getElementById('result').textContent = 'FAIL: ' + (error?.stack || error?.message || String(error));
      }
    ` },
    bundle: true,
    write: false,
    outfile: "bubble-long-press-test.js",
    format: "esm",
    platform: "browser",
    jsx: "automatic",
    define: { "import.meta.env.VITE_VRCS_SESSION_TOKEN": '""' },
  });

  const directory = mkdtempSync(join(tmpdir(), "vrcs-bubble-long-press-"));
  try {
    const html = join(directory, "index.html");
    const javascript = bundle.outputFiles.find(file => file.path.endsWith(".js")).text;
    const stylesheet = bundle.outputFiles.find(file => file.path.endsWith(".css"))?.text ?? "";
    writeFileSync(
      html,
      "<style>" + stylesheet + '</style><div id="root"></div><pre id="result" hidden>PENDING</pre>'
        + '<script type="module">' + javascript.replace(/<\/script/gi, "<\\/script") + "</script>",
    );
    const result = spawnSync(browser, [
      "--headless=new",
      "--dump-dom",
      "--virtual-time-budget=25000",
      "--disable-gpu",
      "--no-first-run",
      "--disable-background-networking",
      "--disable-extensions",
      "--disable-software-rasterizer",
      "--no-sandbox",
      "--window-size=960,720",
      "--user-data-dir=" + join(directory, "profile"),
      pathToFileURL(html).href,
    ], { encoding: "utf8", timeout: 45000, maxBuffer: 8 * 1024 * 1024 });
    assert.ifError(result.error);
    assert.equal(result.status, 0, result.stderr);
    const report = result.stdout.match(/<pre id="result"[^>]*>([^<]*)<\/pre>/)?.[1];
    assert.equal(report, "PASS", `${report || "No result"}\n${result.stderr}\n${result.stdout.slice(-2000)}`);
  } finally {
    try {
      rmSync(directory, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
    } catch {
      // Ignore residual browser profile lock races on teardown.
    }
  }
});
