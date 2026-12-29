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
          holding: bubble()?.classList.contains('is-long-pressing') ?? false,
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

        // 1. Primary press-and-hold shows CSS .is-long-pressing highlight (no SVG ring) and triggers word_for_word_breakdown
        dispatchPointer(bubble(), 'pointerdown', 0, pt.x, pt.y, 11);
        check(bubble().classList.contains('is-long-pressing'), 'primary pointerdown adds CSS hold class');
        check(!document.querySelector('.bubble-long-press-ring'), 'no SVG long-press ring is rendered');
        await wait(() => sentenceCalls.length === 1, 'primary long-press triggers word_for_word_breakdown');
        check(sentenceCalls[0].options.taskType === 'word_for_word_breakdown', 'primary long-press runs word_for_word_breakdown');
        check(sentenceCalls[0].options.openPopover === false, 'primary long-press keeps popover closed');
        check(!bubble().classList.contains('is-long-pressing'), 'hold class clears after trigger');
        dispatchPointer(bubble(), 'pointerup', 0, pt.x, pt.y, 11);

        // Complete breakdown and verify exit analysis button restores plain-text bubble
        flushSync(() => pendingFinishAnalysis?.());
        await wait(() => document.querySelectorAll('.bubble-word-token').length === 3, 'breakdown tokens appear');
        const completedDoneBtn = document.querySelector('.subtitle-analysis-feedback.success');
        const completedExitBtn = document.querySelector('.subtitle-analysis-cancel');
        check(completedExitBtn?.textContent?.includes('退出分析'), 'exit analysis button is rendered');
        check(completedDoneBtn, 'completed analysis button is rendered');
        flushSync(() => completedDoneBtn.click());
        await wait(() => popover(), 'clicking analysis complete button opens detailed analysis popover');
        flushSync(() => completedExitBtn.click());
        await wait(() => document.querySelectorAll('.bubble-word-token').length === 0, 'tokens clear after exit');
        check(document.querySelector('.bubble-original')?.textContent === singleSubtitle.text, 'restores plain-text subtitle');
        await wait(() => !popover(), 'popover closes after exit');

        // 2. Move cancellation clears hold highlight and does not trigger breakdown
        await closeMenuAndResetAnalysis();
        dispatchPointer(bubble(), 'pointerdown', 0, pt.x, pt.y, 12);
        check(bubble().classList.contains('is-long-pressing'), 'hold class appears before move');
        dispatchPointer(window, 'pointermove', 0, pt.x + 14, pt.y, 12);
        check(!bubble().classList.contains('is-long-pressing'), 'hold class clears after pointer move > 6px');
        await settle(650);
        dispatchPointer(bubble(), 'pointerup', 0, pt.x + 14, pt.y, 12);
        check(sentenceCalls.length === 1, 'cancelled move does not trigger breakdown');

        // 3. Active text selection prevents primary long-press from activating
        await closeMenuAndResetAnalysis();
        const selectionTarget = document.getElementById('external-selection-target');
        const range = document.createRange();
        range.selectNodeContents(selectionTarget);
        const sel = window.getSelection();
        sel.removeAllRanges();
        sel.addRange(range);
        check(sel.toString().trim().length > 0, 'text selection is active');
        dispatchPointer(bubble(), 'pointerdown', 0, pt.x, pt.y, 13);
        check(!bubble().classList.contains('is-long-pressing'), 'left-click long-press stays disabled while text is selected');
        await settle(650);
        dispatchPointer(bubble(), 'pointerup', 0, pt.x, pt.y, 13);
        check(sentenceCalls.length === 1, 'text selection prevents breakdown trigger');

        // 4. Right-click opens context menu immediately and runs sentence_analysis from menu
        await closeMenuAndResetAnalysis();
        dispatchPointer(bubble(), 'pointerdown', 2, pt.x, pt.y, 14);
        check(!bubble().classList.contains('is-long-pressing'), 'right-click does not activate primary hold highlight');
        dispatchContextMenu(article(), pt.x, pt.y);
        await wait(() => menu(), 'right-click opens subtitle context menu immediately');
        dispatchPointer(bubble(), 'pointerup', 2, pt.x, pt.y, 14);
        const analyzeMenuItem = [...menu().querySelectorAll('button')].find(btn => btn.textContent?.includes('分析'));
        check(Boolean(analyzeMenuItem), 'context menu includes sentence analysis action');
        flushSync(() => analyzeMenuItem.click());
        await wait(() => sentenceCalls.length === 2, 'clicking sentence analysis menu item triggers sentence_analysis');
        check(sentenceCalls[1].options.taskType === 'sentence_analysis', 'menu triggers sentence_analysis');
        check(sentenceCalls[1].options.openPopover === true, 'menu opens quick analysis popover');

        // 5. Multi-selection mode disables primary long-press and runs selection analysis via context menu
        await closeMenuAndResetAnalysis();
        flushSync(() => setSelectionModeState(true));
        await settle(40);
        dispatchPointer(bubble(), 'pointerdown', 0, pt.x, pt.y, 15);
        check(!bubble().classList.contains('is-long-pressing'), 'primary long-press is disabled in multi-selection mode');
        dispatchPointer(bubble(), 'pointerup', 0, pt.x, pt.y, 15);
        dispatchContextMenu(article(), pt.x, pt.y);
        await wait(() => menu(), 'right-click opens context menu in multi-selection mode');
        const selectionAnalyzeBtn = [...menu().querySelectorAll('button')].find(btn => btn.textContent?.includes('分析'));
        check(Boolean(selectionAnalyzeBtn), 'multi-selection context menu includes sentence analysis action');
        flushSync(() => selectionAnalyzeBtn.click());
        await wait(() => selectionCalls.length === 1, 'multi-selection context menu triggers onAnalyzeSelection');
        check(selectionCalls[0].ids.join(',') === '1,2', 'passes all selected subtitles to onAnalyzeSelection');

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
      ...(process.platform === "win32" ? [] : ["--no-sandbox"]),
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
    rmSync(directory, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
  }
});
