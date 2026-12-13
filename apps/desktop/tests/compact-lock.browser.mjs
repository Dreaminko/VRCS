import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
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

test("compact lock toggle invokes set_compact_lock, syncs with events, and reports failures", {
  timeout: 60000, skip: !browser && "Chrome or Edge is required",
}, async () => {
  const bundle = await build({
    stdin: { resolveDir: join(testDirectory, ".."), loader: "tsx", contents: String.raw`
      import React from 'react';
      import {createRoot} from 'react-dom/client';
      import {flushSync} from 'react-dom';
      import {emit} from '@tauri-apps/api/event';
      import {mockIPC, mockWindows} from '@tauri-apps/api/mocks';
      import i18next from 'i18next';
      import {initReactI18next} from 'react-i18next';
      import locale from './src/i18n/locales/zh-CN.json';
      import {CompactEntry} from './src/app/CompactEntry';
      import {useCompactWindow} from './src/shell/useCompactWindow';
      import './src/styles.css';

      const check=(condition,message)=>{if(!condition)throw new Error(message);};
      const wait=async predicate=>{for(let i=0;i<150;i++){if(predicate())return;await new Promise(resolve=>setTimeout(resolve,20));}throw new Error('Timed out');};
      const noop=()=>{};
      const configuredShortcuts=[];
      const setLockCalls=[];
      const reportedErrors=[];
      let failSetLock=false;
      let nativeSize={width:1180,height:760};

      mockWindows('main');
      mockIPC(async(cmd,args)=>{
        if(cmd==='plugin:window|inner_size')return nativeSize;
        if(cmd==='plugin:window|scale_factor')return 1;
        if(cmd==='plugin:window|outer_position')return {x:100,y:100};
        if(cmd==='plugin:window|outer_size')return nativeSize;
        if(cmd==='plugin:window|is_maximized')return false;
        if(cmd==='plugin:window|is_minimized')return false;
        if(cmd==='plugin:window|set_size'){nativeSize=args.value.size;return;}
        if(cmd==='plugin:window|set_size_constraints'||cmd==='plugin:window|set_resizable'||cmd==='plugin:window|set_shadow')return;
        if(cmd==='set_compact_window_topmost')return;
        if(cmd==='resize_compact_window'){
          const height=Math.min(720,Math.max(160,Math.round(args.args.baseHeight)));
          nativeSize={width:nativeSize.width,height};
          return {width:nativeSize.width,height,baseHeight:height};
        }
        if(cmd==='configure_compact_lock'){
          configuredShortcuts.push(args.shortcut);
          return;
        }
        if(cmd==='set_compact_lock'){
          setLockCalls.push(args.locked);
          if(failSetLock)throw 'lock-failed';
          await emit('compact-lock-changed',{locked:args.locked});
          return;
        }
      },{shouldMockEvents:true});

      await i18next.use(initReactI18next).init({lng:'zh-CN',resources:{'zh-CN':{translation:locale.translation}}});

      let controller;
      function Fixture(){
        controller=useCompactWindow({
          alwaysOnTopAvailable:true,
          desktopOs:'windows',
          clearErrorFrom:source=>{
            for(let i=reportedErrors.length-1;i>=0;i--)if(reportedErrors[i].source===source)reportedErrors.splice(i,1);
          },
          reportError:(reason,fallbackKey,source)=>{
            reportedErrors.push({reason,fallbackKey,source});
          },
        });
        const settings={features:{},translation:{microphone_targets:[{target_language:'en'}]},audio:{output:{mode:'system'}}};
        return controller.compact?<CompactEntry
          compact={{...controller,selectionPanelOpen:false,overlayOpen:false,subtitles:[],subtitleHistory:[]}}
          chatbox={{open:false,draft:{},preferredTarget:'en',preview:{},busy:null,feedback:null,translationStale:false,setDraft:noop,translate:noop,send:noop,show:noop,close:noop}}
          providers={{translationLanguageCodes:['en'],allowCustomTranslationLanguage:true}}
          runtime={{ready:true,reportError:noop}}
          capture={{pending:false,toggleCapture:noop}}
          settings={{value:settings}}
          selection={{target:null,clear:noop,selectText:async()=>{}}}
          learning={{workspace:{}}}
          playerDisplay={{hiddenTracks:[],hiddenSourceLanguages:[]}}
        />:null;
      }

      createRoot(document.getElementById('root')).render(<Fixture />);
      try {
        await wait(()=>controller);
        await controller.enterCompact();
        await wait(()=>document.querySelector('.compact-lock-toggle'));
        check(configuredShortcuts[0]==='Ctrl+Alt+L','Entering compact mode registers the lock shortcut');

        const lockButton=()=>document.querySelector('.compact-lock-toggle');
        const fontButton=()=>document.querySelector('.compact-font-button');
        const resizeGrip=()=>document.querySelector('.compact-resize-grip');
        check(lockButton().getAttribute('aria-pressed')==='false','Lock button starts unlocked');

        flushSync(()=>lockButton().click());
        await wait(()=>lockButton().getAttribute('aria-pressed')==='true');
        check(setLockCalls.length===1 && setLockCalls[0]===true,'Clicking lock invokes set_compact_lock(true)');
        check(fontButton().disabled && resizeGrip().hidden,'Locking disables font controls and hides resize grip');

        await emit('compact-lock-changed',{locked:false});
        await wait(()=>lockButton().getAttribute('aria-pressed')==='false');
        check(!fontButton().disabled && !resizeGrip().hidden,'Unlock event re-enables editing controls');

        failSetLock=true;
        flushSync(()=>lockButton().click());
        await wait(()=>reportedErrors.some(item=>item.fallbackKey==='errors.window.compactLock'));
        check(lockButton().getAttribute('aria-pressed')==='false','Failed set_compact_lock leaves unlocked state intact');
        check(reportedErrors.some(item=>item.source==='compactLock' && item.fallbackKey==='errors.window.compactLock'),'Failed set_compact_lock reports errors.window.compactLock');

        await controller.exitCompact();
        await wait(()=>!controller.compact);
        check(configuredShortcuts.at(-1)===null,'Exiting compact mode clears the lock shortcut');
        document.getElementById('result').textContent='PASS';
      } catch(error) {
        document.getElementById('result').textContent='FAIL: '+(error?.stack||error?.message||String(error))+' state='+JSON.stringify({compact:controller?.compact,lockShortcut:controller?.lockShortcut,reportedErrors,configuredShortcuts,setLockCalls});
      }
    ` },
    bundle: true, write: false, outfile: "compact-lock-test.js", format: "esm", platform: "browser", jsx: "automatic",
    define: { "import.meta.env.VITE_VRCS_SESSION_TOKEN": '""' },
  });
  const directory = mkdtempSync(join(tmpdir(), "vrcs-compact-lock-"));
  try {
    const html = join(directory, "index.html");
    const javascript = bundle.outputFiles.find(file => file.path.endsWith(".js")).text;
    const stylesheet = bundle.outputFiles.find(file => file.path.endsWith(".css"))?.text ?? "";
    writeFileSync(html, '<!doctype html><style>' + stylesheet + '</style><div id="root"></div><pre id="result" hidden>PENDING</pre>'
      + '<script>globalThis.isTauri=true;</script>'
      + '<script type="module">' + javascript.replace(/<\/script/gi, "<\\/script") + '</script>');
    const result = spawnSync(browser, [
      "--headless=new", "--dump-dom", "--virtual-time-budget=12000", "--disable-gpu", "--no-first-run",
      "--disable-background-networking", "--disable-extensions", "--disable-software-rasterizer", "--no-sandbox",
      "--window-size=800,300", "--user-data-dir=" + join(directory, "profile"), pathToFileURL(html).href,
    ], { encoding: "utf8", timeout: 30000, maxBuffer: 8 * 1024 * 1024 });
    assert.ifError(result.error);
    assert.equal(result.status, 0, result.stderr);
    const report = result.stdout.match(/<pre id="result"[^>]*>([^<]*)<\/pre>/)?.[1];
    assert.equal(report, "PASS", `${report || "No result"}\n${result.stderr}\n${result.stdout.slice(-2000)}`);
  } finally {
    rmSync(directory, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
  }
});

for (const width of [1100, 380]) {
  test(`compact lock shortcut setting aligns with sibling system rows at ${width}px`, {
    timeout: 60000, skip: !browser && "Chrome or Edge is required",
  }, async () => {
    const bundle = await build({
      stdin: { resolveDir: join(testDirectory, ".."), loader: "tsx", contents: `
        import React from 'react';
        import { createRoot } from 'react-dom/client';
        import { flushSync } from 'react-dom';
        import i18next from 'i18next';
        import { I18nextProvider, initReactI18next } from 'react-i18next';
        import locale from './src/i18n/locales/zh-CN.json';
        import { SystemSettingsSection } from './src/settings/sections/SystemSettingsSection';
        import { WindowsCapabilities } from './tests/fixtures/platform-capabilities';
        import './src/styles.css';
        import './src/styles/app-shell.css';

        const i18n = i18next.createInstance();
        await i18n.use(initReactI18next).init({
          lng: 'zh-CN',
          resources: { 'zh-CN': { translation: locale.translation } },
          interpolation: { escapeValue: false },
        });
        const noop = () => {};
        const draft = {
          schema_version: 37,
          vrchat_player_id: '',
          features: {},
          conversation_titles: { auto_generate: false, profile_id: null, model: '', output_language: 'auto' },
          storage: {
            database_path: 'data',
            model_directory: 'models',
            subtitle_history_max_bytes: 10485760,
            model_download_source: 'auto',
          },
        };
        const root = createRoot(document.getElementById('root'));
        const check = (condition, message) => { if (!condition) throw new Error(message); };
        const rect = (element) => element.getBoundingClientRect();
        const closeTo = (left, right, message) => check(Math.abs(left - right) <= 1, message + ' (' + left + ' vs ' + right + ')');
        const report = (value) => {
          document.getElementById('result').textContent = value;
          parent.postMessage(value, '*');
        };
        try {
          flushSync(() => root.render(
            <I18nextProvider i18n={i18n}>
              <WindowsCapabilities>
                <div className="settings-surface">
                  <SystemSettingsSection
                    desktopPreferences={{ launchAtStartup: false, runAsAdministrator: false, minimizeToTray: false }}
                    desktopPreferencesReady={true}
                    uiLanguageSaving={false}
                    desktopMessage=""
                    uiLanguagePreference="zh-CN"
                    interfaceScale={100}
                    onUpdateDesktop={async () => {}}
                    onInterfaceScaleChange={noop}
                    onUpdateUiLanguage={async () => {}}
                    onboardingDisabled={false}
                    onStartOnboarding={noop}
                    locale="zh-CN"
                    draft={draft}
                    profiles={[]}
                    debugRows={[]}
                    applySettings={noop}
                    updater={{ phase: 'idle', automaticChecks: false, lastCheckedAt: null }}
                  />
                </div>
              </WindowsCapabilities>
            </I18nextProvider>,
          ));
          check(innerWidth === ${width}, 'Expected viewport width ${width}, got ' + innerWidth);
          const row = document.querySelector('.system-shortcut-setting');
          const label = row?.querySelector(':scope > span');
          const recorder = row?.querySelector('.shortcut-recorder');
          const scaleRow = document.querySelector('.system-scale-setting');
          const scaleLabel = scaleRow?.querySelector('strong');
          const scaleInput = document.querySelector('.system-scale-input');
          const textRow = document.querySelector('.system-text-setting');
          const textLabel = textRow?.querySelector('strong');
          const textInput = textRow?.querySelector('input');
          check(Boolean(row && label && recorder && scaleRow && scaleLabel && scaleInput && textLabel && textInput), 'System settings rows render');

          const rowRect = rect(row);
          const labelRect = rect(label);
          const recorderRect = rect(recorder);
          const scaleRowRect = rect(scaleRow);
          const scaleLabelRect = rect(scaleLabel);
          const scaleInputRect = rect(scaleInput);
          const textLabelRect = rect(textLabel);
          const textInputRect = rect(textInput);

          closeTo(labelRect.left, scaleLabelRect.left, 'Shortcut label left aligns with scale label');
          closeTo(labelRect.left, textLabelRect.left, 'Shortcut label left aligns with text label');
          if (${width} >= 1000) {
            check(labelRect.right <= recorderRect.left, 'Label and recorder share a horizontal row');
            closeTo((labelRect.top + labelRect.bottom) / 2, (recorderRect.top + recorderRect.bottom) / 2, 'Label and recorder are vertically centered');
            closeTo(recorderRect.right, scaleInputRect.right, 'Recorder right aligns with scale input');
            closeTo(recorderRect.right, textInputRect.right, 'Recorder right aligns with text input');
            closeTo(recorderRect.height, scaleInputRect.height, 'Recorder height matches system control height');
            closeTo(rowRect.height, scaleRowRect.height, 'Shortcut row height matches sibling system row height');
          } else {
            check(recorderRect.top >= labelRect.bottom, 'Shortcut control stacks below label on mobile');
            closeTo(recorderRect.left, labelRect.left, 'Recorder left aligns with label on mobile');
            closeTo(recorderRect.left, scaleInputRect.left, 'Recorder left aligns with scale input on mobile');
          }
          report('PASS');
        } catch (error) {
          report('FAIL: ' + (error?.stack || error?.message || String(error)));
        }
      ` },
      plugins: [{
        name: "browser-fixtures",
        setup(build) {
          build.onLoad({ filter: /[\\/]i18n[\\/]catalog\.ts$/ }, () => ({
            contents: 'import zh from "./src/i18n/locales/zh-CN.json"; export const localeCatalog = [zh]; export const supportedUiLocales = ["zh-CN"]; export const localeResources = { "zh-CN": { translation: zh.translation } };',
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
      bundle: true, write: false, outfile: `compact-lock-layout-${width}.js`, format: "esm", platform: "browser", jsx: "automatic",
      define: { "import.meta.env": "{}" },
    });
    const directory = mkdtempSync(join(tmpdir(), `vrcs-compact-lock-layout-${width}-`));
    try {
      const html = join(directory, "index.html");
      const javascript = bundle.outputFiles.find(file => file.path.endsWith(".js")).text;
      const stylesheet = bundle.outputFiles.find(file => file.path.endsWith(".css"))?.text ?? "";
      writeFileSync(
        join(directory, "content.html"),
        '<!doctype html><meta charset="utf-8"><style>' + stylesheet + '</style><div id="root"></div><pre id="result" hidden>PENDING</pre>'
        + '<script>const fail=message=>{document.getElementById("result").textContent="FAIL: "+message;parent.postMessage("FAIL: "+message,"*");};window.addEventListener("error",e=>fail(e.message));window.addEventListener("unhandledrejection",e=>fail(String(e.reason)));</script>'
        + '<script type="module">' + javascript.replace(/<\/script/gi, "<\\/script") + '</script>',
      );
      writeFileSync(
        html,
        `<!doctype html><meta charset="utf-8"><body style="margin:0"><iframe src="content.html" style="display:block;border:0;width:${width}px;height:900px"></iframe><pre id="result">PENDING</pre><script>window.addEventListener("message",event=>{if(event.source===document.querySelector("iframe").contentWindow)document.getElementById("result").textContent=event.data;});</script></body>`,
      );
      const result = spawnSync(browser, [
        "--headless=new", "--dump-dom", "--virtual-time-budget=12000", "--disable-gpu", "--no-first-run",
        "--disable-background-networking", "--disable-extensions", "--disable-software-rasterizer", "--no-sandbox",
        `--window-size=${Math.max(500, width)},900`, "--force-device-scale-factor=1", "--user-data-dir=" + join(directory, "profile"), pathToFileURL(html).href,
      ], { encoding: "utf8", timeout: 30000, maxBuffer: 8 * 1024 * 1024 });
      assert.ifError(result.error);
      assert.equal(result.status, 0, result.stderr);
      const report = result.stdout.match(/<pre id="result">([^<]*)<\/pre>/)?.[1];
      assert.equal(report, "PASS", `${report || "No result"}\n${result.stderr}\n${result.stdout.slice(-2000)}`);
    } finally {
      rmSync(directory, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
    }
  });
}
