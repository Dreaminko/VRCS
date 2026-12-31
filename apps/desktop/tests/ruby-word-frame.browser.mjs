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

test("parsed subtitle word frames keep Ruby annotations outside (above) the frame while preserving alignment and interactions", {
  timeout: 60000, skip: !browser && "Chrome or Edge is required",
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
        import locale from './src/i18n/locales/zh-CN.json';
        import { syncRubyConfig } from './src/ruby/ruby-store';
        import { extractSelectionPlainText } from './src/shared/lib/selection-text';
        import { SubtitleBubble } from './src/subtitles/components/SubtitleBubble';
        import './src/styles.css';

        const MOCK_RUNS = {
          '今日は': [{ k: 'ruby', b: '今日', r: 'きょう' }, { k: 'plain', t: 'は' }],
          '食べ物': [{ k: 'ruby', b: '食', r: 'た' }, { k: 'plain', t: 'べ' }, { k: 'ruby', b: '物', r: 'もの' }],
          '東京': [{ k: 'ruby', b: '東京', r: 'とうきょう' }],
        };
        const origFetch = window.fetch.bind(window);
        window.fetch = async (input, init) => {
          const url = typeof input === 'string' ? input : input.url;
          if (url.includes('/api/ruby/annotate')) {
            const body = JSON.parse(init?.body || '{}');
            const results = (body.items || []).map((item) => {
              const runs = MOCK_RUNS[item.text];
              return runs
                ? { language: 'ja', script: item.script || 'hiragana', has_ruby: true, runs }
                : { language: 'ja', script: item.script || 'hiragana', has_ruby: false, runs: [{ k: 'plain', t: item.text }] };
            });
            return new Response(JSON.stringify({ dictionary_ready: true, revision: 1, results }), {
              status: 200,
              headers: { 'Content-Type': 'application/json' },
            });
          }
          return origFetch(input, init);
        };

        await i18next.use(initReactI18next).init({
          lng: 'zh-CN',
          resources: { 'zh-CN': { translation: locale.translation } },
        });

        syncRubyConfig({
          enabled: true,
          font_scale: 0.55,
          surfaces: { desktop: true, compact: true, vr_headset: true, vr_panel: true, anki_export: false },
          languages: { ja: { enabled: true, script: 'hiragana' } },
        });

        const subtitle = {
          id: 1,
          text: '今日はいい天気ですね。食べ物',
          language: 'ja',
          created_at: '2026-10-25T00:00:00Z',
          started_at: null,
          ended_at: null,
          source: 'speaker',
          speaker: { id: 'actor-1', index: 0, display_name: 'Alice' },
          translations: [{
            text: '東京の食べ物',
            source_language: 'ja',
            target_language: 'ja',
            provider: 'openai',
            model: null,
            created_at: '2026-10-25T00:00:00Z',
          }],
        };

        const segments = [
          { text: '今日は', reading: null, role: '主题', explanation: '今天' },
          { text: 'いい', reading: null, role: '形容词', explanation: '好' },
          { text: '天気', reading: 'てんき', role: '名词', explanation: '天气' },
          { text: 'ですね', reading: null, role: '助动词', explanation: '是呢' },
          { text: '食べ物', reading: null, role: '名词', explanation: '食物' },
        ];

        const analysis = {
          key: 'subtitle:1',
          anchorSubtitleId: 1,
          sourceText: subtitle.text,
          itemId: 101,
          status: 'completed',
          taskType: 'word_for_word_breakdown',
          analysis: {
            task_type: 'word_for_word_breakdown',
            summary: '逐词解析',
            sentence_translation: '東京の食べ物',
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
          inlineBreakdownReady: true,
          alignment: {
            learning_sentence: subtitle.text,
            native_sentence: '東京の食べ物',
            learning_tokens: [
              { id: 0, text: '今日は', start: 0, end: 3, selectable: true, is_content: true },
              { id: 1, text: 'いい', start: 3, end: 5, selectable: true, is_content: true },
              { id: 2, text: '天気', start: 5, end: 7, selectable: true, is_content: true },
              { id: 3, text: 'ですね', start: 7, end: 10, selectable: true, is_content: true },
              { id: 4, text: '。', start: 10, end: 11, selectable: false, is_content: false },
              { id: 5, text: '食べ物', start: 11, end: 14, selectable: true, is_content: true },
            ],
            native_tokens: [
              { id: 0, text: '東京', start: 0, end: 2, selectable: true, is_content: true },
              { id: 1, text: 'の', start: 2, end: 3, selectable: false, is_content: false },
              { id: 2, text: '食べ物', start: 3, end: 6, selectable: true, is_content: true },
            ],
            alignments: [
              { learning_ids: [5], native_ids: [2] },
            ],
            provider: 'openai',
            model: 'gpt-test',
            prompt_version: 'v1',
          },
        };

        const root = createRoot(document.getElementById('root'));
        flushSync(() => root.render(
          <div style={{ padding: '140px 24px 24px', maxWidth: 680 }}>
            <SubtitleBubble
              subtitle={subtitle}
              focused={false}
              selected={false}
              selection={null}
              analysis={analysis}
              ankiEnabled
              onClearSelection={() => {}}
              onSelect={async () => {}}
              onCopyFeedback={() => {}}
            />
          </div>
        ));

        const check = (condition, message) => {
          if (!condition) throw new Error(message);
        };
        const wait = async (predicate, label) => {
          for (let i = 0; i < 150; i++) {
            if (predicate()) return;
            await new Promise((resolve) => setTimeout(resolve, 20));
          }
          throw new Error('Timed out waiting for: ' + label);
        };

        try {
          // Wait for both overrideReading (天気) and async Sudachi runs (今日は, 食べ物, translation 東京/食べ物)
          await wait(
            () => document.querySelectorAll('.bubble-original rt').length >= 4
              && document.querySelectorAll('.bubble-translation rt').length >= 3,
            'ruby annotations in original and translation tokens',
          );
          // Let entrance animations complete
          await new Promise((resolve) => setTimeout(resolve, 600));

          const origTokens = [...document.querySelectorAll('.bubble-original .bubble-word-token')];
          check(origTokens.length === 5, 'expected 5 original word tokens, got ' + origTokens.length);

          // 1. Every <rt> inside both original and translation word tokens must sit above .bubble-word-frame
          const allTokens = [...document.querySelectorAll('.bubble-word-token')];
          for (const token of allTokens) {
            const frame = token.querySelector('.bubble-word-frame');
            check(frame, 'each .bubble-word-token must render an inner .bubble-word-frame');
            const frameRect = frame.getBoundingClientRect();
            const tokenStyle = getComputedStyle(token);
            const frameStyle = getComputedStyle(frame);
            check(tokenStyle.borderTopStyle === 'none', 'outer .bubble-word-token must not draw the frame border');
            check(frameStyle.borderTopStyle !== 'none', 'inner .bubble-word-frame must draw the frame border');

            for (const rt of token.querySelectorAll('rt')) {
              const rtRect = rt.getBoundingClientRect();
              check(
                rtRect.top < frameRect.top,
                'rt top (' + rtRect.top + ') must be above frame top (' + frameRect.top + ') for ' + rt.textContent,
              );
              check(
                rtRect.bottom <= frameRect.top + 2,
                'rt bottom (' + rtRect.bottom + ') must sit outside frame top (' + frameRect.top + ') for ' + rt.textContent,
              );
            }
          }

          // 2. Adjacent Ruby and non-Ruby word frames on the same line share equal height and top alignment
          const kyouFrame = origTokens[0].querySelector('.bubble-word-frame').getBoundingClientRect();
          const iiFrame = origTokens[1].querySelector('.bubble-word-frame').getBoundingClientRect();
          const tenkiFrame = origTokens[2].querySelector('.bubble-word-frame').getBoundingClientRect();
          check(
            Math.abs(kyouFrame.top - iiFrame.top) <= 1 && Math.abs(tenkiFrame.top - iiFrame.top) <= 1,
            'ruby and non-ruby word frames must align horizontally: ' + JSON.stringify({ kyouTop: kyouFrame.top, iiTop: iiFrame.top, tenkiTop: tenkiFrame.top }),
          );
          check(
            Math.abs(kyouFrame.height - iiFrame.height) <= 1 && Math.abs(tenkiFrame.height - iiFrame.height) <= 1,
            'ruby and non-ruby word frames must share height: ' + JSON.stringify({ kyouH: kyouFrame.height, iiH: iiFrame.height, tenkiH: tenkiFrame.height }),
          );

          // 3. Hovering a Ruby word token shows tooltip above its <rt> without overlapping it
          const tenkiToken = origTokens[2];
          const tenkiRtRect = tenkiToken.querySelector('rt').getBoundingClientRect();
          flushSync(() => tenkiToken.dispatchEvent(new MouseEvent('mouseover', { bubbles: true })));
          await wait(() => document.querySelector('.subtitle-word-tooltip'), 'word tooltip appears on hover');
          const tooltipRect = document.querySelector('.subtitle-word-tooltip').getBoundingClientRect();
          check(
            tooltipRect.bottom <= tenkiRtRect.top + 1,
            'tooltip placed above (' + tooltipRect.bottom + ') must clear ruby top (' + tenkiRtRect.top + ')',
          );
          flushSync(() => tenkiToken.dispatchEvent(new MouseEvent('mouseout', { bubbles: true })));

          // 4. Clicking a Ruby word token toggles selection
          flushSync(() => tenkiToken.click());
          check(tenkiToken.classList.contains('is-selected'), 'clicking ruby word token selects it');

          // 5. Text selection across Ruby word tokens strips <rt> readings
          const origP = document.querySelector('.bubble-original');
          const range = document.createRange();
          range.selectNodeContents(origP);
          const sel = window.getSelection();
          sel.removeAllRanges();
          sel.addRange(range);
          check(
            extractSelectionPlainText(sel, origP) === subtitle.text,
            'plain text selection must exclude <rt> readings, got: ' + extractSelectionPlainText(sel, origP),
          );

          document.getElementById('result').textContent = 'PASS';
        } catch (error) {
          document.getElementById('result').textContent = 'FAIL: ' + (error?.stack || error?.message || String(error));
        }
      `,
    },
    bundle: true,
    write: false,
    outfile: "ruby-word-frame-test.js",
    format: "esm",
    platform: "browser",
    jsx: "automatic",
    define: { "import.meta.env.VITE_VRCS_SESSION_TOKEN": '""' },
  });

  const directory = mkdtempSync(join(tmpdir(), "vrcs-ruby-word-frame-"));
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
