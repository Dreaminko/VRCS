// Run with an installed Chrome or Edge: node --test tests/text-selection.browser.mjs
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

test("UI copy and placeholders are non-selectable while user content and inputs remain selectable", {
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
        import { EmptyLiveView, LivePartials } from './src/subtitles/components/LivePartials';
        import { SubtitleBubble } from './src/subtitles/components/SubtitleBubble';
        import { CompactView } from './src/shell/CompactView';
        import { COMPACT_LAYOUT, compactFontMetrics } from './src/shell/compact-layout';
        import { OcrWindow } from './src/ocr/OcrWindow';
        import './src/styles.css';
        import './src/styles/compact.css';

        await i18next.use(initReactI18next).init({
          lng: 'zh-CN',
          resources: { 'zh-CN': { translation: locale.translation } },
        });

        const baseSubtitle = {
          id: 2,
          text: 'Hello world',
          language: 'en',
          created_at: '2026-10-25T00:00:00Z',
          started_at: null,
          ended_at: null,
          source: 'speaker',
          speaker: { id: 'actor-1', index: 0, display_name: 'Alice' },
          translations: [{
            text: '你好，世界',
            source_language: 'en',
            target_language: 'zh-CN',
            provider: 'openai',
            model: null,
            created_at: '2026-10-25T00:00:00Z',
            source_group: { subtitle_ids: [1, 2], text: 'Hello world' },
          }],
        };

        const preset = compactFontMetrics(19);
        const compactStyle = {
          ...Object.fromEntries(Object.entries(COMPACT_LAYOUT).map(([name, value]) => [
            '--compact-' + name.replace(/[A-Z]/g, letter => '-' + letter.toLowerCase()),
            value + 'px',
          ])),
          '--compact-original-size': preset.original + 'px',
          '--compact-original-line': preset.originalLine + 'px',
          '--compact-translation-size': preset.translation + 'px',
          '--compact-translation-line': preset.translationLine + 'px',
          width: '480px',
          height: '240px',
        };

        function Fixture() {
          return (
            <div>
              <div id="empty-idle">
                <EmptyLiveView running={false} />
              </div>
              <div id="empty-listening">
                <EmptyLiveView running={true} />
              </div>
              <div id="live-partials">
                <LivePartials subtitles={[baseSubtitle]} />
              </div>
              <div id="subtitle-bubble">
                <SubtitleBubble
                  subtitle={baseSubtitle}
                  focused={false}
                  selected={false}
                  selection={null}
                  onClearSelection={() => {}}
                  onSelect={async () => {}}
                  onCopyFeedback={() => {}}
                />
              </div>
              <div id="compact-empty" className="compact-root" style={compactStyle}>
                <CompactView
                  transparentBackground={false}
                  onToggleBackground={() => {}}
                  backgroundOpacity={85}
                  onBackgroundOpacityChange={() => {}}
                  fontSize={19}
                  onFontSizeChange={() => {}}
                  subtitles={[]}
                  subtitleHistory={[]}
                  selectionTarget={null}
                  running={false}
                  vrchatMuted={false}
                  captureDisabled={false}
                  onSelect={async () => {}}
                  onCapture={() => {}}
                  onRestore={() => {}}
                  onClose={() => {}}
                  onResize={() => {}}
                />
              </div>
              <div id="compact-filled" className="compact-root" style={compactStyle}>
                <CompactView
                  transparentBackground={false}
                  onToggleBackground={() => {}}
                  backgroundOpacity={85}
                  onBackgroundOpacityChange={() => {}}
                  fontSize={19}
                  onFontSizeChange={() => {}}
                  subtitles={[baseSubtitle]}
                  subtitleHistory={[baseSubtitle]}
                  selectionTarget={null}
                  running={true}
                  vrchatMuted={false}
                  captureDisabled={false}
                  onSelect={async () => {}}
                  onCapture={() => {}}
                  onRestore={() => {}}
                  onClose={() => {}}
                  onResize={() => {}}
                />
              </div>
              <div id="form-controls">
                <input id="test-input" type="text" defaultValue="Editable" />
                <textarea id="test-textarea" defaultValue="Editable" />
              </div>
              <div id="ocr-empty-host">
                <OcrWindow />
              </div>
              <div id="ocr-results-host" className="ocr-window">
                <div className="ocr-result-list">
                  <article className="ocr-result-block">
                    <p className="ocr-result-source">Recognized source</p>
                    <p className="ocr-result-translation">Translated text</p>
                    <p className="ocr-result-translation ocr-result-placeholder">翻译中…</p>
                  </article>
                </div>
              </div>
            </div>
          );
        }

        const root = createRoot(document.getElementById('root'));
        flushSync(() => root.render(<Fixture />));

        const check = (condition, message) => {
          if (!condition) throw new Error(message);
        };
        const userSelect = (el) => {
          const style = getComputedStyle(el);
          return style.userSelect || style.webkitUserSelect;
        };

        try {
          check(userSelect(document.body) === 'none', 'body defaults to user-select: none');

          const idleText = document.querySelector('#empty-idle .empty-state p');
          check(idleText && idleText.textContent === '开始转写后，字幕会显示在这里。', 'idle empty text matches');
          check(userSelect(idleText) === 'none', 'idle startHint is non-selectable');

          const listeningText = document.querySelector('#empty-listening .empty-state p');
          check(listeningText && userSelect(listeningText) === 'none', 'listening empty text is non-selectable');

          const transcribingBubble = document.querySelector('#live-partials .bubble[role="status"]');
          check(transcribingBubble && userSelect(transcribingBubble) === 'none', 'transcribing status bubble is non-selectable');
          const ellipsis = document.querySelector('#live-partials .streaming-ellipsis');
          check(ellipsis && userSelect(ellipsis) === 'none', 'streaming ellipsis is non-selectable');

          const meta = document.querySelector('#subtitle-bubble .message-meta');
          const bubble = document.querySelector('#subtitle-bubble .bubble');
          const original = document.querySelector('#subtitle-bubble .bubble-original');
          const translation = document.querySelector('#subtitle-bubble .bubble-translation');
          const groupLabel = document.querySelector('#subtitle-bubble .bubble-translation-group');
          check(meta && userSelect(meta) === 'none', 'subtitle meta is non-selectable');
          check(bubble && userSelect(bubble) === 'text', 'subtitle bubble is selectable');
          check(original && userSelect(original) === 'text', 'subtitle original is selectable');
          check(translation && userSelect(translation) === 'text', 'subtitle translation is selectable');
          check(groupLabel && userSelect(groupLabel) === 'none', 'shared translation group note is non-selectable');

          const compactPlaceholder = document.querySelector('#compact-empty .compact-original.compact-placeholder');
          check(compactPlaceholder && userSelect(compactPlaceholder) === 'none', 'compact waiting placeholder is non-selectable');
          check(compactPlaceholder && getComputedStyle(compactPlaceholder).cursor === 'default', 'compact placeholder uses default cursor');

          const compactSpeaker = document.querySelector('#compact-filled .compact-speaker');
          const compactOriginal = document.querySelector('#compact-filled .compact-original:not(.compact-placeholder)');
          const compactTranslation = document.querySelector('#compact-filled .compact-translation');
          check(compactSpeaker && userSelect(compactSpeaker) === 'none', 'compact speaker is non-selectable');
          check(compactOriginal && userSelect(compactOriginal) === 'text', 'compact original is selectable');
          check(compactTranslation && userSelect(compactTranslation) === 'text', 'compact translation is selectable');

          check(userSelect(document.getElementById('test-input')) === 'text', 'input is selectable');
          check(userSelect(document.getElementById('test-textarea')) === 'text', 'textarea is selectable');

          await new Promise(resolve => setTimeout(resolve, 60));
          const ocrEmpty = document.querySelector('#ocr-empty-host .ocr-window-empty p');
          const ocrSource = document.querySelector('#ocr-results-host .ocr-result-source');
          const ocrTranslation = document.querySelector('#ocr-results-host .ocr-result-translation:not(.ocr-result-placeholder)');
          const ocrPlaceholder = document.querySelector('#ocr-results-host .ocr-result-placeholder');
          check(ocrEmpty && userSelect(ocrEmpty) === 'none', 'OCR empty state is non-selectable');
          check(ocrSource && userSelect(ocrSource) === 'text', 'OCR source text is selectable');
          check(ocrTranslation && userSelect(ocrTranslation) === 'text', 'OCR translation text is selectable');
          check(ocrPlaceholder && userSelect(ocrPlaceholder) === 'none', 'OCR pending placeholder is non-selectable');

          document.getElementById('result').textContent = 'PASS';
        } catch (error) {
          document.getElementById('result').textContent = 'FAIL: ' + (error?.stack || error?.message || String(error));
        }
      `,
    },
    bundle: true,
    write: false,
    outfile: "text-selection-test.js",
    format: "esm",
    platform: "browser",
    jsx: "automatic",
    define: { "import.meta.env.VITE_VRCS_SESSION_TOKEN": '""' },
  });

  const directory = mkdtempSync(join(tmpdir(), "vrcs-text-selection-"));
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
    rmSync(directory, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
  }
});
