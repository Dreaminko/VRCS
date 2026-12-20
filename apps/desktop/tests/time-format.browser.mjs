import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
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

const localeCases = [
  {
    locale: "en-US",
    followSystem: "Follow system",
    label12h: "12-hour",
    label24h: "24-hour",
    pattern12h: /0?9:30\s*PM/i,
  },
  {
    locale: "ja-JP",
    followSystem: "システム設定に従う",
    label12h: "12時間制",
    label24h: "24時間制",
    pattern12h: /午後\s*0?9:30/,
  },
];

for (const width of [1200, 380]) {
  for (const localeCase of localeCases) {
    test(`time format selector switches live timestamps and fits viewport in ${localeCase.locale} at ${width}px`, {
      timeout: 45000, skip: !browser && "No installed Chrome or Edge executable was found.",
    }, async () => {
      const bundle = await build({
        stdin: {
          resolveDir: join(testDirectory, ".."),
          loader: "tsx",
          contents: `
            import React, { memo } from 'react';
            import { createRoot } from 'react-dom/client';
            import { flushSync } from 'react-dom';
            import i18next from 'i18next';
            import { I18nextProvider, initReactI18next } from 'react-i18next';
            import en from './src/i18n/locales/en-US.json';
            import ja from './src/i18n/locales/ja-JP.json';
            import { SystemSettingsSection } from './src/settings/sections/SystemSettingsSection';
            import { conversationTime, timestamp } from './src/shared/app-utils';
            import { useTimeFormat } from './src/shared/useTimeFormat';
            import './src/styles.css';
            import './src/styles/app-shell.css';

            document.documentElement.dataset.reducedMotion = 'true';
            localStorage.clear();

            const freeze = document.createElement('style');
            freeze.textContent = '* { transition: none !important; }';
            document.head.appendChild(freeze);

            const i18n = i18next.createInstance();
            await i18n.use(initReactI18next).init({
              lng: ${JSON.stringify(localeCase.locale)},
              resources: {
                'en-US': { translation: en.translation },
                'ja-JP': { translation: ja.translation },
              },
              interpolation: { escapeValue: false },
            });

            const afternoon = new Date(2026, 11, 4, 21, 30, 0);
            const midnight = new Date(2026, 11, 4, 0, 5, 0);
            const older = new Date(2025, 0, 15, 21, 30, 0);
            const afternoonIso = afternoon.toISOString();
            const midnightIso = midnight.toISOString();
            const olderIso = older.toISOString();
            const lastCheckedAt = afternoon.getTime();

            const MemoTimestampConsumer = memo(function MemoTimestampConsumer({ locale }) {
              const { timeFormatPreference } = useTimeFormat();
              return (
                <div id="time-probes">
                  <time id="probe-afternoon">{timestamp(afternoonIso, locale, timeFormatPreference)}</time>
                  <time id="probe-midnight">{timestamp(midnightIso, locale, timeFormatPreference)}</time>
                  <time id="probe-older">{conversationTime(olderIso, locale, 'Today', 'Yesterday', timeFormatPreference)}</time>
                </div>
              );
            });

            const noop = () => {};
            const draft = {
              schema_version: 37,
              features: {},
              conversation_titles: { auto_generate: false, profile_id: null, model: '', output_language: 'auto' },
              storage: {
                database_path: 'data',
                model_directory: 'models',
                subtitle_history_max_bytes: 10485760,
                model_download_source: 'auto',
              },
            };

            function Harness() {
              return (
                <I18nextProvider i18n={i18n}>
                  <div className="settings-surface">
                    <MemoTimestampConsumer locale={${JSON.stringify(localeCase.locale)}} />
                    <SystemSettingsSection
                      desktopPreferences={{ launchAtStartup: false, runAsAdministrator: false, minimizeToTray: false }}
                      desktopPreferencesReady={true}
                      uiLanguageSaving={false}
                      desktopMessage=""
                      uiLanguagePreference={${JSON.stringify(localeCase.locale)}}
                      interfaceScale={100}
                      onUpdateDesktop={async () => {}}
                      onInterfaceScaleChange={noop}
                      onUpdateUiLanguage={async () => {}}
                      onboardingDisabled={false}
                      onStartOnboarding={noop}
                      locale={${JSON.stringify(localeCase.locale)}}
                      draft={draft}
                      profiles={[]}
                      debugRows={[]}
                      applySettings={noop}
                      updater={{ phase: 'idle', automaticChecks: false, lastCheckedAt }}
                    />
                  </div>
                </I18nextProvider>
              );
            }

            const reactRoot = createRoot(document.getElementById('root'));
            const check = (condition, message) => { if (!condition) throw new Error(message); };
            const settle = () => new Promise((resolve) => setTimeout(resolve, 20));
            const click = (element) => { check(element, 'Missing element for click'); flushSync(() => element.click()); };

            let stage = 'initial mount';
            try {
              flushSync(() => reactRoot.render(<Harness />));
              await settle();

              const setting = document.querySelector('.system-time-format-setting');
              const themeSetting = document.querySelector('.system-theme-setting');
              check(Boolean(setting && themeSetting), 'time format and theme settings are rendered');
              check(
                Boolean(themeSetting.compareDocumentPosition(setting) & Node.DOCUMENT_POSITION_FOLLOWING),
                'time format setting appears after theme setting',
              );

              const group = setting.querySelector('.time-format-toggle-group');
              const buttons = [...group.querySelectorAll('button')];
              check(buttons.length === 3, 'renders 3 time format buttons');
              const byLabel = (label) => buttons.find((button) => button.textContent?.trim() === label);
              const followButton = byLabel(${JSON.stringify(localeCase.followSystem)});
              const h12Button = byLabel(${JSON.stringify(localeCase.label12h)});
              const h24Button = byLabel(${JSON.stringify(localeCase.label24h)});
              check(Boolean(followButton && h12Button && h24Button), 'all three localized button labels are rendered');

              check(followButton.getAttribute('aria-pressed') === 'true' && followButton.classList.contains('active'), 'Follow system is active by default');
              check(localStorage.getItem('vrcs.timeFormat') === null, 'mounting does not overwrite stored timeFormat');

              const labelRect = setting.querySelector('strong').getBoundingClientRect();
              const groupRect = group.getBoundingClientRect();
              check(groupRect.width > 0 && groupRect.left >= 0 && groupRect.right <= innerWidth + 1, 'time format toggle group fits viewport');
              if (${width} >= 700) {
                check(groupRect.left >= labelRect.right, 'toggle group does not overlap label');
              }
              for (const button of buttons) {
                const rect = button.getBoundingClientRect();
                check(rect.width > 0 && rect.left >= 0 && rect.right <= innerWidth + 1, 'button fits viewport: ' + button.textContent);
              }
              check(document.documentElement.scrollWidth <= innerWidth + 1, 'no horizontal overflow: ' + document.documentElement.scrollWidth + ' > ' + innerWidth);

              const afternoonEl = () => document.getElementById('probe-afternoon');
              const midnightEl = () => document.getElementById('probe-midnight');
              const olderEl = () => document.getElementById('probe-older');
              const lastCheckedEl = () => document.querySelector('.software-update-summary small');
              const pattern12h = ${localeCase.pattern12h.toString()};

              stage = 'select 12h';
              click(h12Button);
              await settle();
              check(h12Button.getAttribute('aria-pressed') === 'true' && h12Button.classList.contains('active'), '12h button becomes active');
              check(followButton.getAttribute('aria-pressed') === 'false', 'Follow system is deselected');
              check(localStorage.getItem('vrcs.timeFormat') === '12h', '12h preference is persisted');
              check(pattern12h.test(afternoonEl().textContent), 'memoized afternoon timestamp updates to 12h: ' + afternoonEl().textContent);
              check(pattern12h.test(olderEl().textContent), 'memoized conversationTime updates to 12h: ' + olderEl().textContent);
              check(pattern12h.test(lastCheckedEl().textContent), 'SoftwareUpdateSettings lastChecked updates to 12h: ' + lastCheckedEl().textContent);

              stage = 'select 24h';
              click(h24Button);
              await settle();
              check(h24Button.getAttribute('aria-pressed') === 'true' && h24Button.classList.contains('active'), '24h button becomes active');
              check(localStorage.getItem('vrcs.timeFormat') === '24h', '24h preference is persisted');
              check(afternoonEl().textContent.includes('21:30'), 'memoized afternoon timestamp updates to 24h: ' + afternoonEl().textContent);
              check(midnightEl().textContent.includes('00:05'), 'memoized midnight timestamp uses 00:05 in 24h: ' + midnightEl().textContent);
              check(olderEl().textContent.includes('21:30'), 'memoized conversationTime updates to 24h: ' + olderEl().textContent);
              check(lastCheckedEl().textContent.includes('21:30'), 'SoftwareUpdateSettings lastChecked updates to 24h: ' + lastCheckedEl().textContent);

              stage = 'select Follow system';
              click(followButton);
              await settle();
              check(followButton.getAttribute('aria-pressed') === 'true' && followButton.classList.contains('active'), 'Follow system becomes active again');
              check(localStorage.getItem('vrcs.timeFormat') === 'system', 'system preference is persisted');

              document.getElementById('result').textContent = 'PASS';
            } catch (error) {
              document.getElementById('result').textContent = 'FAIL (' + stage + '): ' + (error?.stack || error?.message || String(error));
            }
            parent.postMessage(document.getElementById('result').textContent, '*');
          `,
        },
        plugins: [{
          name: "browser-fixtures",
          setup(build) {
            build.onLoad({ filter: /[\\/]i18n[\\/]catalog\.ts$/ }, () => ({
              contents: 'import en from "./src/i18n/locales/en-US.json"; import ja from "./src/i18n/locales/ja-JP.json"; export const localeCatalog = [en, ja]; export const supportedUiLocales = ["en-US", "ja-JP"]; export const localeResources = { "en-US": { translation: en.translation }, "ja-JP": { translation: ja.translation } };',
              resolveDir: join(testDirectory, ".."),
              loader: "ts",
            }));
            build.onResolve({ filter: /\?raw$/ }, (args) => ({
              path: join(dirname(args.importer), args.path.replace(/\?raw$/, "")),
              namespace: "raw-text",
            }));
            build.onLoad({ filter: /.*/, namespace: "raw-text" }, (args) => ({
              contents: `export default ${JSON.stringify(readFileSync(args.path, "utf8"))};`,
              loader: "js",
            }));
          },
        }],
        define: { "import.meta.env": "{}" },
        bundle: true,
        write: false,
        outfile: "time-format-browser-test.js",
        format: "esm",
        platform: "browser",
        jsx: "automatic",
      });

      const directory = mkdtempSync(join(testDirectory, `.time-format-browser-${localeCase.locale}-${width}-`));
      try {
        const javascript = bundle.outputFiles.find((file) => file.path.endsWith(".js")).text;
        const stylesheet = bundle.outputFiles.find((file) => file.path.endsWith(".css")).text;
        const html = join(directory, "test.html");
        writeFileSync(
          join(directory, "content.html"),
          `<!doctype html><meta charset="utf-8"><style>${stylesheet}</style><div id="root"></div><pre id="result" hidden>PENDING</pre>`
          + `<script>const fail = message => { document.getElementById("result").textContent = "FAIL: " + message; parent.postMessage("FAIL: " + message, "*"); }; window.addEventListener("error", event => fail(event.message)); window.addEventListener("unhandledrejection", event => fail(String(event.reason)));</script>`
          + `<script type="module">${javascript.replace(/<\/script/gi, "<\\/script")}</script>`,
        );
        writeFileSync(
          html,
          `<!doctype html><meta charset="utf-8"><body style="margin:0"><iframe src="content.html" style="display:block;border:0;width:${width}px;height:900px"></iframe><pre id="result">PENDING</pre><script>window.addEventListener("message", event => { if (event.source === document.querySelector("iframe").contentWindow) document.getElementById("result").textContent = event.data; });</script></body>`,
        );
        const result = spawnSync(browser, [
          "--headless=new",
          "--dump-dom",
          "--virtual-time-budget=15000",
          "--disable-gpu",
          "--no-first-run",
          "--disable-background-networking",
          "--disable-extensions",
          "--window-size=" + Math.max(500, width) + ",1000",
          "--user-data-dir=" + join(directory, "profile"),
          pathToFileURL(html).href,
        ], { encoding: "utf8", timeout: 30000, maxBuffer: 8 * 1024 * 1024 });
        assert.ifError(result.error);
        assert.equal(result.status, 0, result.stderr);
        const report = result.stdout.match(/<pre id="result">([^<]*)<\/pre>/)?.[1];
        assert.equal(report, "PASS", report || result.stderr);
      } finally {
        rmSync(directory, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
      }
    });
  }
}
