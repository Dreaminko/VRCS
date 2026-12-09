import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import test from "node:test";
import { build } from "esbuild";

const testDirectory = dirname(fileURLToPath(import.meta.url));
const browser = [process.env.PROGRAMFILES, process.env["PROGRAMFILES(X86)"], process.env.LOCALAPPDATA]
  .filter(Boolean).flatMap((root) => [
    join(root, "Google/Chrome/Application/chrome.exe"),
    join(root, "Microsoft/Edge/Application/msedge.exe"),
  ]).find(existsSync);

test("learning settings page is fully styled without loading LearningWorkspace", {
  timeout: 45000,
  skip: !browser && "No installed Chrome or Edge executable was found.",
}, async () => {
  const bundle = await build({
    stdin: {
      resolveDir: join(testDirectory, ".."),
      loader: "tsx",
      contents: `
        import React, { useRef } from 'react';
        import { createRoot } from 'react-dom/client';
        import i18next from 'i18next';
        import { initReactI18next } from 'react-i18next';
        import en from './src/i18n/locales/en-US.json';
        import { LearningSettingsSection } from './src/settings/sections/LearningSettingsSection';
        import './src/styles.css';
        import './src/styles/app-shell.css';

        await i18next.use(initReactI18next).init({
          lng: 'en-US',
          resources: { 'en-US': { translation: en.translation } },
        });

        window.requestAnimationFrame = callback => window.setTimeout(() => callback(performance.now()), 16);
        window.cancelAnimationFrame = id => window.clearTimeout(id);

        const settings = {
          model_assignments: {},
        };

        function Harness() {
          const fileRef = useRef(null);
          return (
            <div className="settings-surface">
              <LearningSettingsSection
                settings={settings}
                locale="en-US"
                selectionLookupEnabled={true}
                dictionaries={[]}
                dictionaryBusy={false}
                dictionaryMessage=""
                dictionaryProgress={null}
                dictionaryFileRef={fileRef}
                onSelectionLookupChange={() => {}}
                onChooseDictionary={async () => {}}
                onRemoveDictionary={async () => {}}
              />
            </div>
          );
        }

        const root = createRoot(document.getElementById('root'));
        root.render(<Harness />);

        const check = (condition, message) => { if (!condition) throw new Error(message); };
        const settle = () => new Promise(resolve => setTimeout(resolve, 40));

        try {
          await settle();
          await settle();

          const previewGrid = document.querySelector('.card-template-preview-grid');
          check(Boolean(previewGrid), 'Card template preview grid exists');
          const gridStyle = getComputedStyle(previewGrid);
          check(gridStyle.display === 'grid', 'Preview grid uses display: grid');
          check(gridStyle.gridTemplateColumns.split(' ').length === 2, 'Preview grid renders 2 columns');

          const templateCard = document.querySelector('.card-template-card');
          const cardStyle = getComputedStyle(templateCard);
          check(parseFloat(cardStyle.borderTopWidth) > 0 && parseFloat(cardStyle.paddingTop) >= 10, 'Card template card has border and padding');

          const tabButton = document.querySelector('.card-template-tabs button');
          const tabStyle = getComputedStyle(tabButton);
          check(parseFloat(tabStyle.borderTopLeftRadius) >= 100, 'Card template tab button uses pill radius');

          const routeEmpty = document.querySelector('.learning-route-empty');
          check(Boolean(routeEmpty), 'Learning route empty state exists');
          check(getComputedStyle(routeEmpty).display === 'flex', 'Learning route empty state uses flex layout');

          const newTemplateBtn = document.querySelector('.card-template-new-btn');
          newTemplateBtn.click();
          await settle();

          const customFields = document.querySelector('.card-template-custom-fields');
          check(Boolean(customFields), 'Custom template fields appear');
          check(getComputedStyle(customFields).display === 'grid', 'Custom template fields use grid layout');

          const customField = customFields.querySelector('.learning-field');
          check(getComputedStyle(customField).display === 'grid', 'Learning field uses grid layout');

          const newBlockBtn = document.querySelector('.card-template-new-block-btn');
          newBlockBtn.click();
          await settle();

          const blockDialog = document.querySelector('.card-template-block-dialog');
          check(Boolean(blockDialog), 'Custom block editor dialog opens');
          check(blockDialog.getBoundingClientRect().width <= 461, 'Custom block editor dialog applies max-width');
          const dialogField = blockDialog.querySelector('.learning-field');
          check(getComputedStyle(dialogField).display === 'grid', 'Dialog learning field uses grid layout');

          check(document.documentElement.scrollWidth <= innerWidth + 1, 'Learning settings do not overflow horizontally');

          root.unmount();
          document.getElementById('result').textContent = 'PASS';
        } catch (error) {
          document.getElementById('result').textContent = 'FAIL: ' + error.message;
        }
      `,
    },
    bundle: true,
    write: false,
    outfile: "learning-settings-styles-test.js",
    format: "esm",
    platform: "browser",
    jsx: "automatic",
    define: { "import.meta.env.VITE_VRCS_SESSION_TOKEN": '""' },
  });

  const directory = mkdtempSync(join(testDirectory, ".learning-settings-styles-browser-"));
  try {
    const html = join(directory, "test.html");
    const content = join(directory, "content.html");
    const javascript = bundle.outputFiles.find((file) => file.path.endsWith(".js")).text;
    const stylesheet = bundle.outputFiles.find((file) => file.path.endsWith(".css")).text;
    const errorCapture = '<script>const result = document.getElementById("result"); const reportError = message => { result.textContent = "FAIL: " + message; }; window.addEventListener("error", event => reportError(event.message)); window.addEventListener("unhandledrejection", event => reportError(String(event.reason))); new MutationObserver(() => parent.postMessage(result.textContent, "*")).observe(result, { childList: true });</script>';
    writeFileSync(
      content,
      `<style>${stylesheet}</style><div id="root"></div><pre id="result" hidden>PENDING</pre>${errorCapture}<script type="module">${javascript.replace(/<\/script/gi, "<\\/script")}</script>`,
    );
    writeFileSync(
      html,
      `<iframe src="content.html" style="display:block;border:0;width:1200px;height:900px"></iframe><pre id="result" hidden>PENDING</pre><script>window.addEventListener("message", event => { if (event.source === document.querySelector("iframe").contentWindow) document.getElementById("result").textContent = event.data; });</script>`,
    );
    const result = spawnSync(browser, [
      "--headless=new",
      "--dump-dom",
      "--virtual-time-budget=10000",
      "--disable-gpu",
      "--no-first-run",
      "--disable-background-networking",
      "--disable-extensions",
      "--window-size=1200,900",
      `--user-data-dir=${join(directory, "profile")}`,
      pathToFileURL(html).href,
    ], { encoding: "utf8", timeout: 30000, maxBuffer: 8 * 1024 * 1024 });
    assert.ifError(result.error);
    assert.equal(result.status, 0, result.stderr);
    const report = result.stdout.match(/<pre id="result" hidden="">([^<]*)<\/pre>/)?.[1];
    assert.equal(report, "PASS", report || result.stderr);
  } finally {
    rmSync(directory, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
  }
});
