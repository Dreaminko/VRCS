import assert from "node:assert/strict";
import { execFile, spawn } from "node:child_process";
import { existsSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { promisify } from "node:util";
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
    .filter(Boolean).flatMap((root) => [
      join(root, "Google/Chrome/Application/chrome.exe"),
      join(root, "Microsoft/Edge/Application/msedge.exe"),
    ]),
].filter(Boolean).find(existsSync);

const sandboxFlags = process.platform === "win32" ? [] : ["--no-sandbox"];

for (const width of [1200, 380]) {
  test(`settings tabs reorder via explicit pointer and keyboard controls at ${width}px`, {
    timeout: 45000, skip: !browser && "Chrome or Edge is required",
  }, async () => {
    const bundle = await build({
      stdin: { resolveDir: join(testDirectory, ".."), loader: "tsx", contents: `
        import React, { useState } from 'react';
        import { createRoot } from 'react-dom/client';
        import { flushSync } from 'react-dom';
        import i18next from 'i18next';
        import { initReactI18next } from 'react-i18next';
        import en from './src/i18n/locales/en-US.json';
        import { SettingsTabBar } from './src/settings/components/SettingsTabBar';
        import './src/styles.css';
        import './src/styles/app-shell.css';
        await i18next.use(initReactI18next).init({ lng: 'en-US', resources: { 'en-US': { translation: en.translation } } });
        const defaults = ['system', 'audio', 'recognition', 'translation', 'vr_overlay', 'vision', 'glossary', 'api', 'learning', 'connections', 'about'];
        localStorage.clear();
        let remount, setVisible;
        function Harness() {
          const [active, setActive] = useState('system');
          const [key, setKey] = useState(0);
          const [visible, updateVisible] = useState(defaults);
          remount = () => setKey(value => value + 1);
          setVisible = updateVisible;
          return <SettingsTabBar key={key} activeCategory={active} visibleCategories={visible} onChange={setActive} />;
        }
        const root = createRoot(document.getElementById('root'));
        flushSync(() => root.render(<Harness />));
        const check = (condition, message) => { if (!condition) throw new Error(message); };
        const tab = id => document.getElementById('settings-tab-' + id);
        const ids = () => [...document.querySelectorAll('[role=tab]')].map(element => element.dataset.settingsCategory);
        const editing = () => Boolean(document.querySelector('.settings-tabbar-reordering'));
        const active = () => document.querySelector('[role=tab][aria-selected=true]')?.dataset.settingsCategory;
        const reorderToggle = () => document.querySelector('[data-settings-tab-reorder-toggle="true"]');
        const moveBtn = dir => document.querySelector('[data-settings-tab-move="' + dir + '"]');
        const click = element => flushSync(() => element.click());
        const key = (element, value, extra = {}) => flushSync(() => element.dispatchEvent(new KeyboardEvent('keydown', { key: value, bubbles: true, cancelable: true, ...extra })));
        try {
          check(ids().join() === defaults.join(), 'Default category order is preserved');
          check(!editing(), 'Starts outside reorder mode');
          check(!moveBtn('left') && !moveBtn('right'), 'Move buttons are hidden outside reorder mode');

          // Roving tabIndex & keyboard navigation in normal mode
          click(tab('audio'));
          check(active() === 'audio' && tab('audio').tabIndex === 0 && tab('system').tabIndex === -1, 'Clicking tab updates active selection and roving tabIndex');
          key(tab('audio'), 'End');
          check(active() === 'about' && document.activeElement === tab('about'), 'End moves focus and selection to last tab');
          key(tab('about'), 'Home');
          check(active() === 'system' && document.activeElement === tab('system'), 'Home moves focus and selection to first tab');
          key(tab('system'), 'ArrowRight');
          check(active() === 'audio' && document.activeElement === tab('audio'), 'ArrowRight moves to next tab');
          key(tab('audio'), 'ArrowLeft');
          check(active() === 'system' && document.activeElement === tab('system'), 'ArrowLeft moves to previous tab');

          // Enter reorder mode via explicit toggle button
          click(reorderToggle());
          check(editing(), 'Toggle button enters reorder mode');
          check(reorderToggle().getAttribute('aria-pressed') === 'true', 'Toggle button reflects pressed state');
          check(moveBtn('left')?.disabled === true && moveBtn('right')?.disabled === false, 'First tab disables move-left and enables move-right');

          // Pointer move controls move active tab and persist to localStorage
          click(moveBtn('right'));
          click(moveBtn('right'));
          check(ids()[2] === 'system', 'Move-right button moves active tab right twice: ' + ids().join());
          check(moveBtn('left')?.disabled === false, 'Move-left enables once tab is no longer first');
          click(moveBtn('left'));
          check(ids()[1] === 'system', 'Move-left button moves active tab left: ' + ids().join());
          const pointerSaved = ids().join();
          check(JSON.parse(localStorage.getItem('vrcs.settingsTabOrder') || '[]').join() === pointerSaved, 'Pointer moves persist order to localStorage');

          // Keyboard reordering inside reorder mode preserves focus and persists
          tab('system').focus();
          key(tab('system'), 'ArrowRight');
          check(ids()[2] === 'system', 'ArrowRight in reorder mode moves focused tab right');
          check(document.activeElement === tab('system'), 'Keyboard move keeps focus on the moved tab');
          key(tab('system'), 'ArrowLeft');
          check(ids()[1] === 'system', 'ArrowLeft in reorder mode moves focused tab left');
          check(document.activeElement === tab('system'), 'Keyboard move left keeps focus on the moved tab');

          // Escape exits reorder mode
          key(tab('system'), 'Escape');
          check(!editing(), 'Escape exits reorder mode');

          // Remount restores persisted order
          flushSync(remount);
          check(ids().join() === pointerSaved, 'Remounting restores saved tab order');

          // Outside pointerdown exits reorder mode
          click(reorderToggle());
          check(editing(), 'Re-entering reorder mode works');
          flushSync(() => document.getElementById('outside').dispatchEvent(new PointerEvent('pointerdown', { bubbles: true })));
          check(!editing(), 'Clicking outside exits reorder mode');

          // Hidden categories retain their place without duplicates or missing tabs
          flushSync(() => setVisible(defaults.filter(id => id !== 'vision')));
          check(!tab('vision'), 'Disabled feature tabs stay hidden');
          click(tab('vr_overlay'));
          click(reorderToggle());
          click(moveBtn('right'));
          click(reorderToggle());
          flushSync(() => setVisible(defaults));
          const restored = ids();
          check(restored.length === defaults.length && new Set(restored).size === defaults.length, 'Hidden categories retain their place without duplicate or missing tabs');

          // Invalid / duplicate localStorage sanitization
          localStorage.setItem('vrcs.settingsTabOrder', JSON.stringify(['about', 'about', 'unknown', 42, 'audio']));
          flushSync(remount);
          check(ids()[0] === 'about' && ids()[1] === 'audio' && ids().length === defaults.length && new Set(ids()).size === defaults.length, 'Saved orders discard duplicates and unknown tabs and append missing categories');
          localStorage.setItem('vrcs.settingsTabOrder', '{invalid');
          flushSync(remount);
          check(ids().join() === defaults.join(), 'Invalid stored data falls back to the default order');

          check(document.documentElement.scrollWidth <= innerWidth + 1, 'Tab bar fits viewport without horizontal page overflow');
          document.getElementById('result').textContent = 'PASS';
        } catch (error) {
          document.getElementById('result').textContent = 'FAIL: ' + (error?.stack || error?.message || String(error));
        }
      ` },
      bundle: true, write: false, outfile: "settings-tab-order.js", format: "esm", platform: "browser", jsx: "automatic",
    });
    const directory = mkdtempSync(join(testDirectory, ".settings-tab-order-browser-"));
    try {
      const javascript = bundle.outputFiles.find((file) => file.path.endsWith(".js")).text;
      const css = bundle.outputFiles.find((file) => file.path.endsWith(".css")).text;
      writeFileSync(join(directory, "content.html"), '<!doctype html><style>body{margin:0}</style><style>' + css
        + '</style><div class="settings-surface" id="root"></div><div id="outside" style="height:200px">Outside</div><pre id="result">PENDING</pre>'
        + '<script>const report=document.getElementById("result");window.addEventListener("error",e=>report.textContent="FAIL: "+e.message);window.addEventListener("unhandledrejection",e=>report.textContent="FAIL: "+e.reason);new MutationObserver(()=>parent.postMessage(report.textContent,"*")).observe(report,{childList:true});</script>'
        + '<script type="module">' + javascript.replace(/<\/script/gi, "<\\/script") + "</script>");
      const html = join(directory, "test.html");
      writeFileSync(html, `<iframe src="content.html" style="display:block;border:0;width:${width}px;height:700px"></iframe><pre id="result">PENDING</pre>`
        + '<script>window.addEventListener("message",e=>document.getElementById("result").textContent=e.data);</script>');
      const { stdout, stderr } = await promisify(execFile)(browser, [
        "--headless=new", ...sandboxFlags, "--dump-dom", "--virtual-time-budget=12000", "--disable-gpu", "--no-first-run",
        "--disable-background-networking", "--disable-extensions", `--window-size=${width},800`,
        "--user-data-dir=" + join(directory, "profile"), pathToFileURL(html).href,
      ], { windowsHide: true, timeout: 35000, maxBuffer: 8 * 1024 * 1024 });
      const report = stdout.match(/<pre id="result">([^<]*)<\/pre>/)?.[1];
      assert.equal(report, "PASS", report || stderr);
    } finally {
      assert.equal(dirname(directory), testDirectory);
      rmSync(directory, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
    }
  });
}

test("tab reordering animates via useAnimatedList and honors reduced motion", {
  timeout: 45000, skip: !browser && "Chrome or Edge is required",
}, async () => {
  const bundle = await build({
    stdin: { resolveDir: join(testDirectory, ".."), loader: "tsx", contents: `
      import React, { useState } from 'react';
      import { createRoot } from 'react-dom/client';
      import i18next from 'i18next';
      import { initReactI18next } from 'react-i18next';
      import en from './src/i18n/locales/en-US.json';
      import { SettingsTabBar } from './src/settings/components/SettingsTabBar';
      import { initializeMotionPreference, updateReducedMotionPreference } from './src/shared/app-motion';
      import './src/styles.css';
      import './src/styles/app-shell.css';
      await i18next.use(initReactI18next).init({ lng: 'en-US', resources: { 'en-US': { translation: en.translation } } });
      initializeMotionPreference();
      function Harness() {
        const [active, setActive] = useState('audio');
        return <SettingsTabBar activeCategory={active} onChange={setActive}
          visibleCategories={['system', 'audio', 'recognition', 'translation', 'vr_overlay', 'vision', 'glossary', 'api', 'learning', 'connections', 'about']} />;
      }
      createRoot(document.getElementById('root')).render(<Harness />);
      window.fixture = {
        setReducedMotion: updateReducedMotionPreference,
        clickToggle: () => document.querySelector('[data-settings-tab-reorder-toggle="true"]').click(),
        clickMove: dir => document.querySelector('[data-settings-tab-move="' + dir + '"]').click(),
        sampleMotion: id => {
          const tab = document.getElementById('settings-tab-' + id);
          const animation = tab.getAnimations().find(animation => animation.constructor.name === 'Animation'
            && animation.effect.getKeyframes().some(frame => frame.transform));
          if (!animation) return null;
          animation.pause();
          const duration = Number(animation.effect.getTiming().duration);
          animation.currentTime = 0;
          const start = tab.getBoundingClientRect().left;
          animation.currentTime = duration / 4;
          const quarter = tab.getBoundingClientRect().left;
          animation.finish();
          const end = tab.getBoundingClientRect().left;
          return { start, quarter, end, duration };
        },
        positionAnimations: () => [...document.querySelectorAll('[role=tab]')].flatMap(tab => tab.getAnimations())
          .filter(animation => animation.constructor.name === 'Animation' && animation.effect.getKeyframes().some(frame => frame.transform)).length,
        state: () => ({
          ids: [...document.querySelectorAll('[role=tab]')].map(tab => tab.dataset.settingsCategory),
          editing: Boolean(document.querySelector('.settings-tabbar-reordering')),
          active: document.querySelector('[aria-selected=true]')?.dataset.settingsCategory,
          saved: JSON.parse(localStorage.getItem('vrcs.settingsTabOrder') ?? 'null'),
        }),
      };
    ` },
    bundle: true, write: false, outfile: "native-tabs.js", format: "esm", platform: "browser", jsx: "automatic",
  });
  const directory = mkdtempSync(join(testDirectory, ".settings-tab-order-browser-native-"));
  let browserProcess;
  let socket;
  try {
    const javascript = bundle.outputFiles.find((file) => file.path.endsWith(".js")).text;
    const css = bundle.outputFiles.find((file) => file.path.endsWith(".css")).text;
    const html = join(directory, "test.html");
    writeFileSync(html, '<!doctype html><style>body{margin:0;background:var(--bg,#f5f5f7)}</style><style>' + css + '</style><div class="settings-surface" id="root"></div>'
      + '<script type="module">' + javascript.replace(/<\/script/gi, "<\\/script") + "</script>");
    browserProcess = spawn(browser, ["--headless=new", ...sandboxFlags, "--remote-debugging-port=0", "--disable-gpu", "--no-first-run",
      "--disable-background-networking", "--disable-extensions", "--window-size=1200,800",
      "--user-data-dir=" + join(directory, "profile"), pathToFileURL(html).href,
    ], { timeout: 35000, windowsHide: true });
    const endpoint = await new Promise((resolve, reject) => {
      let stderr = "";
      browserProcess.once("error", reject);
      browserProcess.once("exit", (code) => reject(new Error("Browser exited: " + code + " " + stderr)));
      browserProcess.stderr.on("data", (chunk) => {
        stderr += chunk;
        const match = stderr.match(/DevTools listening on (ws:\/\/[^\s]+)/);
        if (match) resolve(match[1]);
      });
    });
    socket = new WebSocket(endpoint);
    await new Promise((resolve, reject) => {
      socket.addEventListener("open", resolve, { once: true });
      socket.addEventListener("error", reject, { once: true });
    });
    let id = 0;
    const pending = new Map();
    socket.addEventListener("close", () => {
      for (const request of pending.values()) request.reject(new Error("Browser connection closed"));
      pending.clear();
    });
    socket.addEventListener("message", (event) => {
      const response = JSON.parse(event.data), request = pending.get(response.id);
      if (request) {
        pending.delete(response.id);
        response.error ? request.reject(new Error(response.error.message)) : request.resolve(response.result);
      }
    });
    const send = (method, params = {}, sessionId) => new Promise((resolve, reject) => {
      const requestId = ++id;
      pending.set(requestId, { resolve, reject });
      socket.send(JSON.stringify({ id: requestId, method, params, sessionId }));
    });
    const { targetInfos } = await send("Target.getTargets");
    const page = targetInfos.find((target) => target.type === "page");
    const { sessionId } = await send("Target.attachToTarget", { targetId: page.targetId, flatten: true });
    const evaluate = async (expression) => {
      const result = await send("Runtime.evaluate", { expression, returnByValue: true, awaitPromise: true }, sessionId);
      assert.equal(result.exceptionDetails, undefined, result.exceptionDetails?.exception?.description);
      return result.result?.value;
    };
    const settle = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
    for (let attempt = 0; !await evaluate("Boolean(document.querySelector('[role=tab]'))"); attempt++) {
      assert.ok(attempt < 100, "The tab fixture must load");
      await settle(25);
    }
    const input = (method, params) => send("Input." + method, params, sessionId);
    for (const [appReduced, systemReduced] of [[false, false], [true, false], [false, true]]) {
      const reduced = appReduced || systemReduced;
      await send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-reduced-motion", value: systemReduced ? "reduce" : "no-preference" }] }, sessionId);
      await evaluate(`fixture.setReducedMotion(${appReduced})`);
      await evaluate("fixture.clickToggle()");
      assert.equal((await evaluate("fixture.state()")).editing, true, "Reorder mode opens on toggle click");
      await evaluate("fixture.clickMove('right')");
      if (!reduced) {
        const motion = await evaluate("fixture.sampleMotion('audio')");
        assert.ok(motion && Math.abs(motion.end - motion.start) > 10, "Moved tab animates via useAnimatedList: " + JSON.stringify(motion));
        const progress = (motion.quarter - motion.start) / (motion.end - motion.start);
        assert.ok(progress > 0.4 && progress < 1, "Tab FLIP animation eases out cleanly: " + JSON.stringify(motion));
      } else {
        assert.equal(await evaluate("fixture.positionAnimations()"), 0, "Reduced motion skips animated reordering");
      }
      if (process.env.VRCS_TAB_SCREENSHOT && !reduced) {
        await settle(260);
        const screenshot = await send("Page.captureScreenshot", { format: "png", clip: { x: 0, y: 0, width: 1200, height: 140, scale: 1 } }, sessionId);
        writeFileSync(process.env.VRCS_TAB_SCREENSHOT, Buffer.from(screenshot.data, "base64"));
      }
      const result = await evaluate("fixture.state()");
      assert.equal(result.ids[2], "audio", "Active tab moved right to index 2");
      assert.deepEqual(result.saved, result.ids, "Updated order is persisted to localStorage");
      await input("dispatchKeyEvent", { type: "keyDown", key: "Escape", code: "Escape", windowsVirtualKeyCode: 27 });
      await input("dispatchKeyEvent", { type: "keyUp", key: "Escape", code: "Escape", windowsVirtualKeyCode: 27 });
      assert.equal((await evaluate("fixture.state()")).editing, false, "Escape exits reorder mode");
      await evaluate("localStorage.clear(); location.reload()");
      await settle(200);
    }
    await send("Browser.close").catch(() => {});
  } finally {
    socket?.close();
    if (browserProcess && browserProcess.exitCode === null) {
      browserProcess.kill();
      await new Promise((resolve) => (browserProcess.exitCode !== null ? resolve() : browserProcess.once("exit", resolve)));
    }
    assert.equal(dirname(directory), testDirectory);
    try {
      rmSync(directory, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
    } catch {
      // Ignore residual browser profile lock races on teardown.
    }
  }
});
