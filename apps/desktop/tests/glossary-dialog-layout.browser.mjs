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
  "/usr/bin/google-chrome",
  "/usr/bin/chromium",
  "/usr/bin/chromium-browser",
  ...[process.env.PROGRAMFILES, process.env["PROGRAMFILES(X86)"], process.env.LOCALAPPDATA]
    .filter(Boolean)
    .flatMap((root) => [
      join(root, "Google/Chrome/Application/chrome.exe"),
      join(root, "Microsoft/Edge/Application/msedge.exe"),
    ]),
].find(existsSync);

const VIEWPORTS = [
  { name: "standard", width: 1200, height: 900, expectedTableMinHeight: 180 },
  { name: "compact", width: 640, height: 600, expectedTableMinHeight: 120 },
];

for (const viewport of VIEWPORTS) {
  test(`LocalGlossaryDialog and SubscriptionPreviewDialog keep banners intrinsic and content reachable at ${viewport.width}x${viewport.height}`, {
    timeout: 45000,
    skip: !browser && "No installed Chrome or Edge executable was found.",
  }, async () => {
    const bundle = await build({
      stdin: {
        resolveDir: join(testDirectory, ".."),
        loader: "tsx",
        contents: `
          import React, { useRef, useState } from 'react';
          import { createRoot } from 'react-dom/client';
          import i18next from 'i18next';
          import { initReactI18next } from 'react-i18next';
          import en from './src/i18n/locales/en-US.json';
          import { LocalGlossaryDialog, SubscriptionPreviewDialog } from './src/settings/glossary/GlossaryDialogs';
          import { glossaryEntryDraft } from './src/settings/glossary/glossary-utils';
          import './src/styles.css';
          import './src/styles/app-shell.css';

          await i18next.use(initReactI18next).init({
            lng: 'en-US',
            resources: { 'en-US': { translation: en.translation } },
          });

          window.requestAnimationFrame = callback => window.setTimeout(() => callback(performance.now()), 16);
          window.cancelAnimationFrame = id => window.clearTimeout(id);

          const initialEntries = Array.from({ length: 12 }, (_, index) =>
            glossaryEntryDraft({
              source: 'Term ' + (index + 1),
              target: 'Translation ' + (index + 1),
              category: 'custom',
              case_sensitive: false,
            })
          );

          function LocalHarness() {
            const returnFocusRef = useRef(null);
            const [draft, setDraft] = useState({
              id: 'local-1',
              name: 'VRChat Terms',
              entries: initialEntries,
            });
            return (
              <div className="settings-surface">
                <LocalGlossaryDialog
                  open={true}
                  draft={draft}
                  targetLanguages={['zh-Hans']}
                  saving={false}
                  error="Glossary entry validation failed: duplicate source term."
                  returnFocusRef={returnFocusRef}
                  onChange={setDraft}
                  onError={() => {}}
                  onSave={() => {}}
                  onClose={() => {}}
                />
              </div>
            );
          }

          function PreviewHarness() {
            const returnFocusRef = useRef(null);
            return (
              <div className="settings-surface">
                <SubscriptionPreviewDialog
                  open={true}
                  preview={{
                    name: 'Community Glossary',
                    url: 'https://example.com/community-glossary.json',
                    entries: initialEntries.map((entry) => ({
                      source: entry.source,
                      target: entry.target,
                      category: entry.category,
                      case_sensitive: entry.case_sensitive,
                    })),
                    omitted: [{ index: 11, reason: 'limit' }],
                  }}
                  returnFocusRef={returnFocusRef}
                  onClose={() => {}}
                />
              </div>
            );
          }

          const root = createRoot(document.getElementById('root'));
          const check = (condition, message) => { if (!condition) throw new Error(message); };
          const settle = () => new Promise(resolve => setTimeout(resolve, 60));

          const verifyReachable = (scroller, element, label, { allowPartial = false } = {}) => {
            check(Boolean(element), label + ' exists');
            const initialRect = element.getBoundingClientRect();
            check(initialRect.height > 0 && initialRect.width > 0, label + ' has non-zero layout box');
            element.scrollIntoView({ block: 'nearest' });
            const scrollerRect = scroller.getBoundingClientRect();
            const rect = element.getBoundingClientRect();
            if (allowPartial && rect.height > scrollerRect.height) {
              const visibleHeight = Math.min(rect.bottom, scrollerRect.bottom) - Math.max(rect.top, scrollerRect.top);
              check(
                visibleHeight >= Math.min(${viewport.expectedTableMinHeight}, scrollerRect.height) - 2,
                label + ' is visible within dialog scroll container (visible: ' + Math.round(visibleHeight) + 'px)',
              );
              return;
            }
            check(
              rect.top >= scrollerRect.top - 2 && rect.bottom <= scrollerRect.bottom + 2,
              label + ' is reachable within dialog scroll container (element: ' + Math.round(rect.top) + '..' + Math.round(rect.bottom) + ', scroller: ' + Math.round(scrollerRect.top) + '..' + Math.round(scrollerRect.bottom) + ')',
            );
          };

          try {
            root.render(<LocalHarness />);
            await settle();
            await settle();

            const content = document.querySelector('.glossary-local-dialog .api-profile-editor-content');
            check(Boolean(content), 'LocalGlossaryDialog content container exists');
            const contentStyle = getComputedStyle(content);
            check(contentStyle.display === 'flex', 'Dialog content uses display: flex (got ' + contentStyle.display + ')');
            check(contentStyle.flexDirection === 'column', 'Dialog content uses flex-direction: column');
            check(contentStyle.overflowY === 'auto', 'Dialog content uses overflow-y: auto (got ' + contentStyle.overflowY + ')');

            // Trigger pendingImport banner via file input
            const fileInput = content.querySelector('.glossary-file-input');
            check(Boolean(fileInput), 'Glossary file input exists');
            const importPayload = JSON.stringify({
              version: 1,
              name: 'Imported Pack',
              entries: [
                { source: 'Imported Alpha', target: 'Alpha Target', category: 'world', case_sensitive: false },
                { source: 'Imported Beta', target: 'Beta Target', category: 'game', case_sensitive: false },
              ],
            });
            const dt = new DataTransfer();
            dt.items.add(new File([importPayload], 'glossary.json', { type: 'application/json' }));
            Object.defineProperty(fileInput, 'files', { value: dt.files, configurable: true });
            fileInput.dispatchEvent(new Event('change', { bubbles: true }));
            await settle();
            await settle();

            const importBar = content.querySelector('.glossary-import-mode-bar');
            check(Boolean(importBar), 'Import mode banner renders after selecting JSON file');

            // Also insert a simultaneous info InlineAlert sibling to verify both banners + error alert together
            const syntheticInfoAlert = document.createElement('div');
            syntheticInfoAlert.className = 'inline-alert is-info is-compact';
            syntheticInfoAlert.setAttribute('data-test-synthetic-notice', 'true');
            syntheticInfoAlert.textContent = 'Merged 2 glossary entries.';
            importBar.insertAdjacentElement('afterend', syntheticInfoAlert);
            await settle();

            const workspace = content.querySelector('.glossary-entry-workspace');
            const tableScroll = content.querySelector('.glossary-entry-table-scroll');
            const statusbar = content.querySelector('.glossary-entry-statusbar');
            const errorAlert = content.querySelector('.glossary-dialog-error');

            check(Boolean(workspace), 'GlossaryEntryTable workspace exists');
            check(Boolean(tableScroll), 'Glossary entry table scroll region exists');
            check(Boolean(statusbar), 'Glossary entry statusbar exists');
            check(Boolean(errorAlert), 'Glossary validation error alert exists');

            // Verify banners do not stretch vertically to fill the dialog body
            const importBarHeight = importBar.getBoundingClientRect().height;
            const infoAlertHeight = syntheticInfoAlert.getBoundingClientRect().height;
            const errorAlertHeight = errorAlert.getBoundingClientRect().height;
            check(importBarHeight > 20 && importBarHeight < 160, 'Import mode banner keeps intrinsic height (got ' + Math.round(importBarHeight) + 'px)');
            check(infoAlertHeight > 20 && infoAlertHeight < 120, 'Info notice banner keeps intrinsic height (got ' + Math.round(infoAlertHeight) + 'px)');
            check(errorAlertHeight > 20 && errorAlertHeight < 120, 'Error alert keeps intrinsic height (got ' + Math.round(errorAlertHeight) + 'px)');

            // Verify table scroll min-height and actual height
            const tableScrollMinHeight = parseFloat(getComputedStyle(tableScroll).minHeight);
            check(
              tableScrollMinHeight === ${viewport.expectedTableMinHeight},
              'Table scroll min-height matches viewport tier (expected ${viewport.expectedTableMinHeight}, got ' + tableScrollMinHeight + ')',
            );
            const tableScrollHeight = tableScroll.getBoundingClientRect().height;
            check(
              tableScrollHeight >= ${viewport.expectedTableMinHeight} - 1,
              'Table scroll region keeps at least its minimum height (got ' + Math.round(tableScrollHeight) + 'px)',
            );

            // Verify table, statusbar, and error alert are all reachable via dialog content scrolling
            verifyReachable(content, tableScroll, 'Table scroll region', { allowPartial: true });
            verifyReachable(content, statusbar, 'Statusbar');
            verifyReachable(content, errorAlert, 'Error alert');

            // Remove synthetic notice and apply import to verify real importNotice state
            syntheticInfoAlert.remove();
            importBar.querySelector('button.primary-button').click();
            await settle();
            await settle();

            const realInfoAlert = content.querySelector('.inline-alert.is-info');
            check(Boolean(realInfoAlert), 'Real import notice InlineAlert renders after applying import');
            const realInfoHeight = realInfoAlert.getBoundingClientRect().height;
            check(realInfoHeight > 20 && realInfoHeight < 120, 'Real import notice keeps intrinsic height (got ' + Math.round(realInfoHeight) + 'px)');
            verifyReachable(content, statusbar, 'Statusbar after import');
            verifyReachable(content, errorAlert, 'Error alert after import');

            // Verify SubscriptionPreviewDialog shares .glossary-local-dialog cleanly
            root.render(<PreviewHarness />);
            await settle();
            await settle();

            const previewContent = document.querySelector('.glossary-local-dialog .api-profile-editor-content');
            const previewTableScroll = previewContent?.querySelector('.glossary-preview-table-scroll');
            const previewStatusbar = previewContent?.querySelector('.glossary-entry-statusbar');
            check(Boolean(previewContent && previewTableScroll && previewStatusbar), 'SubscriptionPreviewDialog renders content, table scroll, and statusbar');
            check(previewTableScroll.getBoundingClientRect().height >= 100, 'SubscriptionPreviewDialog table scroll has visible height (got ' + Math.round(previewTableScroll.getBoundingClientRect().height) + 'px)');
            check(previewTableScroll.getBoundingClientRect().height <= 441, 'SubscriptionPreviewDialog preserves max-height: 440px (got ' + Math.round(previewTableScroll.getBoundingClientRect().height) + 'px)');
            verifyReachable(previewContent, previewStatusbar, 'SubscriptionPreviewDialog statusbar');

            root.unmount();
            document.getElementById('result').textContent = 'PASS';
          } catch (error) {
            document.getElementById('result').textContent = 'FAIL: ' + (error?.stack || error?.message || String(error));
          }
        `,
      },
      bundle: true,
      write: false,
      outfile: "glossary-dialog-layout-test.js",
      format: "esm",
      platform: "browser",
      jsx: "automatic",
      define: { "import.meta.env.VITE_VRCS_SESSION_TOKEN": '""' },
    });

    const directory = mkdtempSync(join(tmpdir(), "vrcs-glossary-dialog-layout-"));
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
        `<style>html,body{margin:0;padding:0;overflow:hidden}</style><iframe src="content.html" style="display:block;border:0;width:${viewport.width}px;height:${viewport.height}px"></iframe><pre id="result" hidden>PENDING</pre><script>window.addEventListener("message", event => { if (event.source === document.querySelector("iframe").contentWindow) document.getElementById("result").textContent = event.data; });</script>`,
      );
      const result = spawnSync(browser, [
        "--headless=new",
        "--no-sandbox",
        "--dump-dom",
        "--virtual-time-budget=10000",
        "--disable-gpu",
        "--no-first-run",
        "--disable-background-networking",
        "--disable-extensions",
        `--window-size=${viewport.width},${viewport.height}`,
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
}
