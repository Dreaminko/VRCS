// Run with an installed Chrome or Edge: node --test tests/compact-font-menu.browser.mjs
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

async function runFontMenuBrowserScenario({ compactWidth, compactHeight, scenarioScript, screenshotPath }) {
  const bundle = await build({
    stdin: {
      resolveDir: join(testDirectory, ".."),
      loader: "tsx",
      contents: String.raw`
        import React, { useState } from 'react';
        import { createRoot } from 'react-dom/client';
        import i18next from 'i18next';
        import { initReactI18next } from 'react-i18next';
        import locale from './src/i18n/locales/zh-CN.json';
        import { CompactView } from './src/shell/CompactView';
        import { COMPACT_LAYOUT, compactFontMetrics } from './src/shell/compact-layout';
        import './src/styles.css';
        import './src/styles/compact.css';

        await i18next.use(initReactI18next).init({
          lng: 'zh-CN',
          resources: { 'zh-CN': { translation: locale.translation } },
        });

        let setTransparentState;
        let currentFontSize = 19;
        function Fixture() {
          const [transparent, setTransparent] = useState(false);
          const [fontSize, setFontSize] = useState(19);
          setTransparentState = setTransparent;
          currentFontSize = fontSize;
          const preset = compactFontMetrics(fontSize);
          const style = {
            ...Object.fromEntries(Object.entries(COMPACT_LAYOUT).map(([name, value]) => [
              '--compact-' + name.replace(/[A-Z]/g, letter => '-' + letter.toLowerCase()),
              value + 'px',
            ])),
            '--compact-original-size': preset.original + 'px',
            '--compact-original-line': preset.originalLine + 'px',
            '--compact-translation-size': preset.translation + 'px',
            '--compact-translation-line': preset.translationLine + 'px',
            width: '${compactWidth}px',
            height: '${compactHeight}px',
          };
          return (
            <div className={'compact-root' + (transparent ? ' compact-root-transparent' : '')} style={style}>
              <CompactView
                transparentBackground={transparent}
                onToggleBackground={() => setTransparent(value => !value)}
                backgroundOpacity={85}
                onBackgroundOpacityChange={() => {}}
                fontSize={fontSize}
                onFontSizeChange={setFontSize}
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
          );
        }

        createRoot(document.getElementById('root')).render(<Fixture />);

        const check = (condition, message) => {
          if (!condition) throw new Error(message);
        };
        const wait = async (predicate) => {
          for (let i = 0; i < 120; i++) {
            if (predicate()) return;
            await new Promise(resolve => setTimeout(resolve, 20));
          }
          throw new Error('Timed out');
        };
        const setInputValue = (input, value) => {
          const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
          setter.call(input, String(value));
          input.dispatchEvent(new Event('input', { bubbles: true }));
        };
        const finishAnimations = () => {
          for (const animation of document.getAnimations()) animation.finish();
        };

        try {
          ${scenarioScript}
          document.getElementById('result').textContent = 'PASS';
        } catch (error) {
          document.getElementById('result').textContent = 'FAIL: ' + (error?.stack || error?.message || String(error));
        }
      `,
    },
    bundle: true,
    write: false,
    outfile: "compact-font-menu-test.js",
    format: "esm",
    platform: "browser",
    jsx: "automatic",
    define: { "import.meta.env.VITE_VRCS_SESSION_TOKEN": '""' },
  });

  const directory = mkdtempSync(join(tmpdir(), "vrcs-compact-font-menu-"));
  try {
    const html = join(directory, "index.html");
    const javascript = bundle.outputFiles.find(file => file.path.endsWith(".js")).text;
    const stylesheet = bundle.outputFiles.find(file => file.path.endsWith(".css"))?.text ?? "";
    writeFileSync(
      html,
      '<!doctype html><style>' + stylesheet + '</style><div id="root"></div><pre id="result" hidden>PENDING</pre>'
      + '<script type="module">' + javascript.replace(/<\/script/gi, "<\\/script") + '</script>',
    );
    const result = spawnSync(browser, [
      "--headless=new",
      "--dump-dom",
      "--virtual-time-budget=12000",
      "--disable-gpu",
      "--no-first-run",
      "--disable-background-networking",
      "--disable-extensions",
      "--disable-software-rasterizer",
      "--no-sandbox",
      ...(screenshotPath ? [`--screenshot=${screenshotPath}`] : []),
      "--window-size=800,300",
      `--user-data-dir=${join(directory, "profile")}`,
      pathToFileURL(html).href,
    ], { encoding: "utf8", timeout: 30000, maxBuffer: 8 * 1024 * 1024 });
    assert.ifError(result.error);
    assert.equal(result.status, 0, result.stderr);
    const report = result.stdout.match(/<pre id="result"[^>]*>([^<]*)<\/pre>/)?.[1];
    assert.equal(report, "PASS", `${report || "No result"}\n${result.stderr}\n${result.stdout.slice(-2000)}`);
  } finally {
    rmSync(directory, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
  }
}

test("compact font menu centers under Aa trigger without label, slider, or reset button", {
  timeout: 60000,
  skip: !browser && "Chrome or Edge is required",
}, async () => {
  await runFontMenuBrowserScenario({
    compactWidth: 720,
    compactHeight: 160,
    scenarioScript: String.raw`
      await wait(() => document.querySelector('.compact-font-button'));
      const root = () => document.querySelector('.compact-root');
      const fontButton = () => document.querySelector('.compact-font-button');
      const menu = () => document.querySelector('#compact-font-menu');
      const numberInput = () => document.querySelector('#compact-font-size');
      const stepper = () => document.querySelector('.compact-font-stepper');
      const stepButtons = () => [...document.querySelectorAll('.compact-font-step-button')];

      fontButton().click();
      await wait(() => menu());
      finishAnimations();

      check(!document.querySelector('#compact-font-menu label'), 'Font menu does not render a visible label');
      check(!document.querySelector('#compact-font-menu input[type="range"]'), 'Font menu does not render a range slider');
      check(!document.querySelector('.compact-font-reset'), 'Font menu does not render a reset button');
      check(fontButton().getAttribute('aria-expanded') === 'true', 'Trigger marks aria-expanded="true" when open');
      const normalButtonBg = getComputedStyle(fontButton()).backgroundColor;
      check(normalButtonBg !== 'rgba(0, 0, 0, 0)', 'Open trigger shows highlighted background in normal mode: ' + normalButtonBg);

      const buttonRect = fontButton().getBoundingClientRect();
      const rootRect = root().getBoundingClientRect();
      const rect = menu().getBoundingClientRect();
      const menuCenterX = (rect.left + rect.right) / 2;
      const buttonCenterX = (buttonRect.left + buttonRect.right) / 2;
      check(
        Math.abs(menuCenterX - buttonCenterX) <= 1.5,
        'Font menu is horizontally centered under the Aa trigger: ' + JSON.stringify({ menuCenterX, buttonCenterX, rect: rect.toJSON(), buttonRect: buttonRect.toJSON() }),
      );
      check(
        rect.top >= rootRect.top && rect.left >= rootRect.left && rect.right <= rootRect.right && rect.bottom <= rootRect.bottom,
        'Open font menu fits completely inside 720x160 compact window: ' + JSON.stringify({ rect: rect.toJSON(), root: rootRect.toJSON() }),
      );

      setTransparentState(true);
      await wait(() => document.querySelector('.compact-root-transparent'));
      const transparentButtonBg = getComputedStyle(fontButton()).backgroundColor;
      check(transparentButtonBg !== 'rgba(0, 0, 0, 0)', 'Open trigger keeps surface pill background in transparent mode: ' + transparentButtonBg);
      const transparentRect = menu().getBoundingClientRect();
      const transparentButtonRect = fontButton().getBoundingClientRect();
      check(
        Math.abs((transparentRect.left + transparentRect.right) / 2 - (transparentButtonRect.left + transparentButtonRect.right) / 2) <= 1.5
        && transparentRect.right <= root().getBoundingClientRect().right,
        'Centered font menu stays inside compact window in transparent mode: ' + JSON.stringify({ transparentRect: transparentRect.toJSON(), root: root().getBoundingClientRect().toJSON() }),
      );
      setTransparentState(false);
      await wait(() => !document.querySelector('.compact-root-transparent'));

      stepButtons()[1].click();
      await wait(() => currentFontSize === 20);
      check(numberInput().value === '20', 'Clicking + updates input to 20');

      for (let expected = 19; expected >= 12; expected--) {
        stepButtons()[0].click();
        await wait(() => currentFontSize === expected);
      }
      check(numberInput().value === '12', 'Stepping down reaches min 12');
      check(stepButtons()[0].disabled, 'Minus button disables at minimum font size 12');
      check(Boolean(menu()), 'Stepping to min keeps popover open');

      setInputValue(numberInput(), '48');
      await wait(() => currentFontSize === 48);
      check(stepButtons()[1].disabled, 'Plus button disables at maximum font size 48');
      check(Boolean(menu()), 'Reaching max keeps popover open');

      setInputValue(numberInput(), '60');
      await wait(() => stepper().classList.contains('is-invalid'));
      check(currentFontSize === 48, 'Out-of-range input does not overwrite valid font size');

      setInputValue(numberInput(), '28');
      await wait(() => currentFontSize === 28 && !stepper().classList.contains('is-invalid'));

      stepButtons()[1].focus();
      stepButtons()[1].dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
      await wait(() => {
        finishAnimations();
        return !menu();
      });
      check(document.activeElement === fontButton(), 'Pressing Escape inside popover closes menu and restores focus to trigger');
    `,
  });
});

test("compact font menu fits within minimum 480x160 compact window", {
  timeout: 60000,
  skip: !browser && "Chrome or Edge is required",
}, async () => {
  await runFontMenuBrowserScenario({
    compactWidth: 480,
    compactHeight: 160,
    scenarioScript: String.raw`
      await wait(() => document.querySelector('.compact-font-button'));
      document.querySelector('.compact-font-button').click();
      await wait(() => document.querySelector('#compact-font-menu'));
      finishAnimations();
      const rootRect = document.querySelector('.compact-root').getBoundingClientRect();
      const rect = document.querySelector('#compact-font-menu').getBoundingClientRect();
      check(
        rect.top >= rootRect.top && rect.left >= rootRect.left && rect.right <= rootRect.right && rect.bottom <= rootRect.bottom,
        'Open font menu fits completely inside 480x160 compact window: ' + JSON.stringify({ rect: rect.toJSON(), root: rootRect.toJSON() }),
      );
    `,
  });
});
