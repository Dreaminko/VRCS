import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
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

for (const width of [1200, 380]) {
  test(`managed Qwen keep-loaded toggle occupies its own right-aligned row at ${width}px`, {
    timeout: 45000, skip: !browser && "No installed Chrome or Edge executable was found.",
  }, async () => {
    const bundle = await build({
      stdin: { resolveDir: join(testDirectory, ".."), loader: "tsx", contents: `
        import React from 'react';
        import { createRoot } from 'react-dom/client';
        import i18next from 'i18next';
        import { initReactI18next } from 'react-i18next';
        import en from './src/i18n/locales/en-US.json';
        import { ManagedQwenSettings } from './src/settings/recognition/ManagedQwenSettings';
        import { WindowsCapabilities } from './tests/fixtures/platform-capabilities';
        import './src/styles.css';
        import './src/styles/app-shell.css';
        await i18next.use(initReactI18next).init({ lng: 'en-US', resources: { 'en-US': { translation: en.translation } } });

        window.requestAnimationFrame = callback => window.setTimeout(() => callback(performance.now()), 16);
        window.cancelAnimationFrame = id => window.clearTimeout(id);
        const noop = () => {};
        window.fetch = async url => String(url).endsWith('/local-models/gpus')
          ? new Response(JSON.stringify({ vulkan: [], directml: [] }))
          : new Response(JSON.stringify({}), { status: 404 });

        const root = createRoot(document.getElementById('root'));
        root.render(<WindowsCapabilities><div className="settings-section settings-section-active recognition-section">
          <div id="qwen-auto" className="recognition-config"><ManagedQwenSettings
            draft={{
              asr: { managed_qwen: { package_id: 'qwen3-asr-0.6b-q8_0', device: 'auto', gpu_device: null, keep_loaded: false } },
              local_inference: { gpu_preference: 'auto' },
            }}
            models={[]} ready={true} runtime={null} disabled={false} onUpdateQwen={noop} /></div>
          <div id="qwen-cpu" className="recognition-config"><ManagedQwenSettings
            draft={{
              asr: { managed_qwen: { package_id: 'qwen3-asr-0.6b-q8_0', device: 'cpu', gpu_device: null, keep_loaded: true } },
              local_inference: { gpu_preference: 'auto' },
            }}
            models={[]} ready={true} runtime={null} disabled={false} onUpdateQwen={noop} /></div>
        </div></WindowsCapabilities>);

        const check = (condition, message) => { if (!condition) throw new Error(message); };
        const settle = () => new Promise(resolve => setTimeout(resolve, 20));
        const wait = async predicate => {
          for (let attempt = 0; attempt < 200; attempt++) {
            if (predicate()) return;
            await settle();
          }
          throw new Error('Timed out waiting for: ' + predicate.toString());
        };
        const rect = element => element.getBoundingClientRect();
        try {
          await wait(() => document.querySelector('#qwen-auto .qwen-keep-loaded-setting [role=switch]') && document.querySelector('#qwen-cpu .qwen-keep-loaded-setting [role=switch]'));
          await settle();
          check(innerWidth === ${width}, 'Expected viewport width ${width}, received ' + innerWidth);
          for (const selector of ['#qwen-auto', '#qwen-cpu']) {
            const setting = document.querySelector(selector + ' .qwen-keep-loaded-setting');
            const fields = setting.parentElement;
            const fieldRects = [...fields.querySelectorAll(':scope > .field')].map(rect);
            const copy = setting.querySelector('.settings-toggle-copy');
            const toggle = setting.querySelector('[role=switch]');
            check(Math.abs(rect(setting).left - rect(fields).left) <= 1 && Math.abs(rect(setting).right - rect(fields).right) <= 1,
              selector + ': Qwen keep-loaded setting spans the full field grid');
            check(rect(setting).top >= Math.max(...fieldRects.map(item => item.bottom)) - 1,
              selector + ': Qwen keep-loaded setting sits on its own row below device controls');
            check(rect(toggle).left >= rect(copy).right && Math.abs(rect(toggle).right - rect(fields).right) <= 1,
              selector + ': Qwen keep-loaded switch aligns to the right edge of its row');
          }
          check(document.documentElement.scrollWidth <= innerWidth + 1, 'Settings do not overflow horizontally');
          root.unmount();
          document.getElementById('result').textContent = 'PASS';
        } catch (error) { document.getElementById('result').textContent = 'FAIL: ' + error.message; }
      ` },
      plugins: [{ name: 'locale-catalog-fixture', setup(build) {
        build.onResolve({ filter: /i18n\/catalog$/ }, () => ({ path: 'locale-catalog', namespace: 'locale-fixture' }));
        build.onLoad({ filter: /.*/, namespace: 'locale-fixture' }, () => ({
          resolveDir: join(testDirectory, '..'),
          contents: 'import en from "./src/i18n/locales/en-US.json"; export const localeCatalog = [en]; export const supportedUiLocales = ["en-US"]; export const localeResources = { "en-US": { translation: en.translation } };',
        }));
      } }],
      bundle: true, write: false, outfile: 'managed-qwen-layout-test.js', format: 'esm', platform: 'browser', jsx: 'automatic',
      define: { 'import.meta.env.VITE_VRCS_SESSION_TOKEN': '""' },
    });
    const directory = mkdtempSync(join(testDirectory, '.managed-qwen-layout-browser-'));
    try {
      const html = join(directory, 'test.html');
      const content = join(directory, 'content.html');
      const javascript = bundle.outputFiles.find(file => file.path.endsWith('.js')).text;
      const stylesheet = bundle.outputFiles.find(file => file.path.endsWith('.css')).text;
      const errorCapture = '<script>const result = document.getElementById("result"); const reportError = message => { result.textContent = "FAIL: " + message; }; window.addEventListener("error", event => reportError(event.message)); window.addEventListener("unhandledrejection", event => reportError(String(event.reason))); new MutationObserver(() => parent.postMessage(result.textContent, "*")).observe(result, { childList: true });</script>';
      writeFileSync(content, '<style>' + stylesheet + '</style><div id="root" class="settings-surface"></div><pre id="result">PENDING</pre>'
        + errorCapture + '<script type="module">' + javascript.replace(/<\/script/gi, '<\\/script') + '</script>');
      writeFileSync(html, '<iframe src="content.html" style="display:block;border:0;width:' + width + 'px;height:900px"></iframe><pre id="result">PENDING</pre>'
        + '<script>window.addEventListener("message", event => { if (event.source === document.querySelector("iframe").contentWindow) document.getElementById("result").textContent = event.data; });</script>');
      const result = spawnSync(browser, [
        '--headless=new', '--dump-dom', '--virtual-time-budget=10000', '--disable-gpu', '--no-first-run',
        '--disable-background-networking', '--disable-extensions', '--window-size=' + width + ',900',
        '--user-data-dir=' + join(directory, 'profile'), pathToFileURL(html).href,
      ], { encoding: 'utf8', timeout: 30000, maxBuffer: 8 * 1024 * 1024 });
      assert.ifError(result.error);
      assert.equal(result.status, 0, result.stderr);
      const report = result.stdout.match(/<pre id="result">([^<]*)<\/pre>/)?.[1];
      assert.equal(report, 'PASS', report || result.stderr);
    } finally {
      rmSync(directory, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
    }
  });
}
