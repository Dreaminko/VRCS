// Run with an installed Chrome or Edge: node --test tests/control-tooltip.browser.mjs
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

test("compact controls use themed tooltips instead of native titles", {
  timeout: 60000, skip: !browser && "Chrome or Edge is required",
}, async () => {
  const bundle = await build({
    stdin: { resolveDir: join(testDirectory, ".."), loader: "tsx", contents: `
      import React, {useState} from 'react';
      import {createRoot} from 'react-dom/client';
      import i18next from 'i18next';
      import {initReactI18next} from 'react-i18next';
      import locale from './src/i18n/locales/zh-CN.json';
      import {CompactView} from './src/shell/CompactView';
      import {COMPACT_LAYOUT,compactFontMetrics} from './src/shell/compact-layout';
      import {WindowChrome} from './src/shell/WindowChrome';
      import {ControlTooltip} from './src/shared/ui/ControlTooltip';
      import {applyInterfaceScale, INTERFACE_LAYOUT_CHANGE_EVENT} from './src/shared/interface-scale';
      import './src/styles.css';
      import './src/styles/compact.css';
      await i18next.use(initReactI18next).init({lng:'zh-CN',resources:{'zh-CN':{translation:locale.translation}}});
      const preset=compactFontMetrics(19);
      const layoutVariables={...Object.fromEntries(Object.entries(COMPACT_LAYOUT).map(([name,value])=>[
        '--compact-'+name.replace(/[A-Z]/g,letter=>'-'+letter.toLowerCase()),value+'px'])),
        '--compact-original-size':preset.original+'px','--compact-original-line':preset.originalLine+'px',
        '--compact-translation-size':preset.translation+'px','--compact-translation-line':preset.translationLine+'px'};
      let setTransparent, setRunning, setMounted, setPerPlayer, setAlwaysOnTopDisabled, setLocked;
      function Fixture(){
        const [transparent,updateTransparent]=useState(false), [running,updateRunning]=useState(false), [mounted,updateMounted]=useState(true), [perPlayer,updatePerPlayer]=useState(false), [displayMode,setDisplayMode]=useState('fixed'), [alwaysOnTop,setAlwaysOnTop]=useState(true), [alwaysOnTopDisabled,updateAlwaysOnTopDisabled]=useState(false);
        const [fontSize,setFontSize]=useState(19), [locked,updateLocked]=useState(false);
        setTransparent=updateTransparent;setRunning=updateRunning;setMounted=updateMounted;setPerPlayer=updatePerPlayer;setAlwaysOnTopDisabled=updateAlwaysOnTopDisabled;
        setLocked=updateLocked;
        return <><div className={'compact-root'+(transparent?' compact-root-transparent':'')} style={layoutVariables}>
        {mounted && <CompactView transparentBackground={transparent} onToggleBackground={()=>updateTransparent(value=>!value)} backgroundOpacity={75}
          onBackgroundOpacityChange={()=>{}} fontSize={fontSize} onFontSizeChange={setFontSize}
          locked={locked} lockShortcut="Ctrl+Alt+L" onToggleLock={()=>updateLocked(value=>!value)}
          alwaysOnTop={alwaysOnTop} alwaysOnTopDisabled={alwaysOnTopDisabled} onToggleAlwaysOnTop={()=>setAlwaysOnTop(value=>!value)}
          playerLimit={perPlayer?4:undefined} displayMode={perPlayer?displayMode:undefined} onToggleDisplayMode={perPlayer?()=>setDisplayMode(mode=>mode==='fixed'?'scroll':'fixed'):undefined}
          subtitles={[]} subtitleHistory={[]} selectionTarget={null} running={running} vrchatMuted={false}
          captureDisabled={false} onSelect={async()=>{}} onCapture={()=>updateRunning(value=>!value)} onRestore={()=>{}} onClose={()=>{}} onResize={()=>{}} />}
        </div><div hidden><WindowChrome /></div><ControlTooltip />
        <div className="bottom-dock" hidden><button className="dock-button" data-tooltip="Existing dock hint">Dock</button></div></>;
      }
      createRoot(document.getElementById('root')).render(<Fixture />);
      const check=(condition,message)=>{if(!condition)throw new Error(message)};
      const wait=async predicate=>{for(let i=0;i<100;i++){if(predicate())return;await new Promise(resolve=>setTimeout(resolve,20))}throw new Error('Timed out')};
      const tick=()=>new Promise(resolve=>setTimeout(resolve,30));
      const tooltip=()=>document.querySelector('.control-tooltip');
      const over=(element,pointerType='mouse')=>element.dispatchEvent(new PointerEvent('pointerover',{bubbles:true,pointerType}));
      const leave=element=>element.dispatchEvent(new PointerEvent('pointerout',{bubbles:true,pointerType:'mouse'}));
      const bounds=()=>{const element=tooltip(),rect=element.getBoundingClientRect();check(rect.left>=4&&rect.right<=innerWidth-4&&rect.top>=4&&rect.bottom<=innerHeight-4,'Tooltip stays within the small viewport: '+JSON.stringify({rect:rect.toJSON(),viewport:[innerWidth,innerHeight],offset:[element.offsetWidth,element.offsetHeight],style:element.style.cssText,width:getComputedStyle(element).width,font:getComputedStyle(element).font}))};
      const hover=async element=>{over(element);await wait(()=>tooltip()?.textContent===element.dataset.tooltip);bounds()};
      try {
        await wait(()=>document.querySelector('.compact-window-actions button'));
        await tick();
        check(!document.querySelector('#root [title]'),'Compact and window controls must not expose native title tooltips');
        const controls=[...document.querySelectorAll('.compact-root [data-tooltip]')];
        check(controls.length===10,'All compact controls, status and resize grip have custom hints');
        for(const element of controls){
          over(element);await tick();check(!tooltip(),'Pointer tooltips wait before showing');
          await wait(()=>tooltip()?.textContent===element.dataset.tooltip);bounds();
          check(tooltip().parentElement===document.body,'Tooltips escape compact overflow clipping');
          check(element.getAttribute('aria-describedby')?.includes(tooltip().id),'Visible hint describes its control');
          leave(element);await wait(()=>!tooltip());
          check(!element.hasAttribute('aria-describedby'),'Closing removes the temporary description');
        }
        const restore=document.querySelector('.compact-window-actions > button:not(.compact-close-button)');
        restore.setAttribute('aria-describedby','existing-description');
        await hover(restore);leave(restore);await wait(()=>!tooltip());
        check(restore.getAttribute('aria-describedby')==='existing-description','Existing accessible descriptions survive');
        over(restore,'touch');await new Promise(resolve=>setTimeout(resolve,220));
        check(!tooltip(),'Touch does not open a hover hint');
        restore.focus();await wait(()=>tooltip());
        check(tooltip().classList.contains('keyboard'),'Keyboard focus shows a hint immediately');
        document.dispatchEvent(new KeyboardEvent('keydown',{key:'Escape',bubbles:true}));
        await wait(()=>!tooltip());restore.blur();
        await hover(restore);restore.click();await wait(()=>!tooltip());
        restore.disabled=true;
        await hover(restore);leave(restore);await wait(()=>!tooltip());
        restore.disabled=false;restore.setAttribute('aria-expanded','true');
        await hover(restore);leave(restore);await wait(()=>!tooltip());
        restore.removeAttribute('aria-expanded');
        const font=document.querySelector('.compact-font-button');
        await hover(font);font.click();await wait(()=>document.querySelector('.compact-font-menu'));
        for(const animation of document.getAnimations()) animation.finish();
        over(font);await new Promise(resolve=>setTimeout(resolve,220));
        check(!tooltip(),'Open menus suppress their trigger hints');
        const fontInput=document.querySelector('#compact-font-size');
        check(document.activeElement===fontInput,'Opening the font control focuses its numeric field');
        const setFontInput=Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,'value').set;
        setFontInput.call(fontInput,'60');fontInput.dispatchEvent(new Event('input',{bubbles:true}));
        check(!fontInput.validity.valid,'Font values outside the supported range are rejected');
        setFontInput.call(fontInput,'27');fontInput.dispatchEvent(new Event('input',{bubbles:true}));
        await wait(()=>font.getAttribute('aria-label').includes('27 px'));
        fontInput.dispatchEvent(new KeyboardEvent('keydown',{key:'Enter',bubbles:true}));
        await wait(()=>{for(const animation of document.getAnimations())animation.finish();return !document.querySelector('.compact-font-menu');});font.blur();
        const lock=document.querySelector('.compact-lock-toggle');
        check(lock instanceof HTMLButtonElement && !lock.hasAttribute('title'),'Compact lock control is a button without a native title');
        check(lock.getAttribute('aria-pressed')==='false','Compact window shows an open lock by default');
        await hover(lock);
        check(tooltip()?.textContent===locale.translation.window.compactUnlocked.replace('{{shortcut}}','Ctrl+Alt+L'),'Lock toggle shows clickable lock hint initially');
        lock.focus();
        lock.click();await wait(()=>!tooltip());
        await wait(()=>lock.getAttribute('aria-pressed')==='true');
        check(document.activeElement!==lock,'Locking blurs the lock toggle button');
        check(font.disabled && document.querySelector('.compact-resize-grip').hidden,'Locked mode disables compact editing controls');
        setLocked(false);
        await wait(()=>lock.getAttribute('aria-pressed')==='false');
        const capture=document.querySelector('.compact-capture-button');
        await hover(capture);const oldLabel=tooltip().textContent;setRunning(true);
        await wait(()=>tooltip()?.textContent===capture.dataset.tooltip&&tooltip().textContent!==oldLabel);
        leave(capture);await wait(()=>!tooltip());
        document.documentElement.dataset.theme='dark';setTransparent(true);
        await wait(()=>!document.querySelector('.compact-opacity-control'));
        setLocked(true);
        await wait(()=>lock.getAttribute('aria-pressed')==='true');
        check(getComputedStyle(lock).backgroundColor==='rgba(0, 0, 0, 0)','Transparent mode keeps locked toggle background transparent');
        setLocked(false);
        await wait(()=>lock.getAttribute('aria-pressed')==='false');
        for(const scale of [75,150]){
          await applyInterfaceScale(scale);
          const close=document.querySelector('.compact-close-button');
          await hover(close);
          check(getComputedStyle(tooltip()).backgroundColor==='rgb(47, 52, 62)','Hints use the current dark theme');
          leave(close);await wait(()=>!tooltip());
          await hover(document.querySelector('.compact-resize-grip'));
          check(tooltip().dataset.side==='top','Bottom-edge hints flip above the control');
          leave(document.querySelector('.compact-resize-grip'));await wait(()=>!tooltip());
        }
        const dock=document.querySelector('.dock-button');over(dock);
        await new Promise(resolve=>setTimeout(resolve,220));check(!tooltip(),'Existing dock hints are not duplicated');
        await hover(restore);window.dispatchEvent(new Event(INTERFACE_LAYOUT_CHANGE_EVENT));await wait(()=>!tooltip());
        await hover(restore);document.dispatchEvent(new Event('scroll'));await wait(()=>!tooltip());
        await hover(restore);window.dispatchEvent(new Event('blur'));await wait(()=>!tooltip());
        await hover(restore);setMounted(false);await wait(()=>!tooltip());
        setMounted(true);await wait(()=>document.querySelector('.compact-font-button'));
        await applyInterfaceScale(100);await hover(document.querySelector('.compact-font-button'));
        for(const animation of tooltip().getAnimations()) animation.finish();
        check(getComputedStyle(tooltip()).opacity==='1'&&getComputedStyle(tooltip()).visibility==='visible','Hints are visible after the reveal animation');
        leave(document.querySelector('.compact-font-button'));await wait(()=>!tooltip());
        setTransparent(false);await wait(()=>document.querySelector('.compact-opacity-control'));
        setPerPlayer(true);await wait(()=>document.querySelector('.compact-display-mode-toggle'));
        check(document.querySelectorAll('.compact-root [data-tooltip]').length===controls.length+1,'Per-player mode adds the display mode toggle hint');
        const modeToggle=document.querySelector('.compact-display-mode-toggle');
        check(!modeToggle.hasAttribute('title'),'Display mode toggle has no native title');
        await hover(modeToggle);
        check(tooltip()?.textContent===locale.translation.window.compactModeScroll,'Mode toggle shows scroll mode hint initially');
        modeToggle.click();await wait(()=>!tooltip());
        await hover(modeToggle);
        check(tooltip()?.textContent===locale.translation.window.compactModeFixed,'Mode toggle updates hint to fixed mode after click');
        leave(modeToggle);await wait(()=>!tooltip());
        const pinToggle=document.querySelector('.compact-always-on-top-toggle');
        check(pinToggle && !pinToggle.hasAttribute('title'),'Always-on-top toggle exists without a native title');
        check(pinToggle.getAttribute('aria-pressed')==='true','Always-on-top starts pinned');
        await hover(pinToggle);
        check(tooltip()?.textContent===locale.translation.window.alwaysOnTopDisable,'Always-on-top toggle shows disable hint while pinned');
        pinToggle.click();await wait(()=>!tooltip());
        check(pinToggle.getAttribute('aria-pressed')==='false','Clicking always-on-top unpins');
        await hover(pinToggle);
        check(tooltip()?.textContent===locale.translation.window.alwaysOnTopEnable,'Always-on-top toggle updates hint to enable after unpinning');
        leave(pinToggle);await wait(()=>!tooltip());
        setAlwaysOnTopDisabled(true);
        await wait(()=>pinToggle.disabled);
        check(pinToggle.getAttribute('aria-pressed')==='false','Disabled always-on-top reports unpinned');
        check(pinToggle.dataset.tooltip===locale.translation.platform.window_stacking_unavailable,'Disabled always-on-top explains platform limitation');
        document.getElementById('result').textContent='PASS';
      } catch(error) {document.getElementById('result').textContent='FAIL: '+error.message}
    ` },
    bundle: true, write: false, outfile: "control-tooltip-test.js", format: "esm", platform: "browser", jsx: "automatic",
    define: { "import.meta.env.VITE_VRCS_SESSION_TOKEN": '""' },
  });
  const directory = mkdtempSync(join(tmpdir(), "vrcs-control-tooltip-"));
  try {
    const html = join(directory, "index.html");
    const javascript = bundle.outputFiles.find(file => file.path.endsWith(".js")).text;
    const stylesheet = bundle.outputFiles.find(file => file.path.endsWith(".css"))?.text ?? "";
    writeFileSync(html, '<style>' + stylesheet + '</style><div id="root"></div><pre id="result" hidden>PENDING</pre>'
      + '<script type="module">' + javascript.replace(/<\/script/gi, "<\\/script") + '</script>');
    const result = spawnSync(browser, [
      "--headless=new", "--dump-dom", "--virtual-time-budget=12000", "--disable-gpu", "--no-first-run",
      "--disable-background-networking", "--disable-extensions", "--disable-software-rasterizer", "--no-sandbox",
      ...(process.env.VRCS_TOOLTIP_SCREENSHOT ? ["--screenshot=" + process.env.VRCS_TOOLTIP_SCREENSHOT] : []),
      "--window-size=500,300", "--user-data-dir=" + join(directory, "profile"), pathToFileURL(html).href,
    ], { encoding: "utf8", timeout: 30000, maxBuffer: 8 * 1024 * 1024 });
    assert.ifError(result.error);
    assert.equal(result.status, 0, result.stderr);
    const report = result.stdout.match(/<pre id="result"[^>]*>([^<]*)<\/pre>/)?.[1];
    assert.equal(report, "PASS", `${report || "No result"}\n${result.stderr}\n${result.stdout.slice(-2000)}`);
  } finally {
    rmSync(directory, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
  }
});

test("VRChat room context help trigger displays prose tooltip on hover", {
  timeout: 60000, skip: !browser && "Chrome or Edge is required",
}, async () => {
  const bundle = await build({
    stdin: { resolveDir: join(testDirectory, ".."), loader: "tsx", contents: `
      import React from 'react';
      import {createRoot} from 'react-dom/client';
      import i18next from 'i18next';
      import {initReactI18next} from 'react-i18next';
      import locale from './src/i18n/locales/zh-CN.json';
      import {VrchatRoomContextSettings} from './src/settings/sections/VrchatRoomContextSettings';
      import {ControlTooltip} from './src/shared/ui/ControlTooltip';
      import './src/styles.css';
      import './src/styles/settings.css';
      await i18next.use(initReactI18next).init({lng:'zh-CN',resources:{'zh-CN':{translation:locale.translation}}});
      const draft={vrchat_context:{include_in_asr_context:false,include_in_translation_context:false,include_world_name:true}};
      createRoot(document.getElementById('root')).render(
        <div className="settings-surface audio-section" style={{padding:'16px'}}>
          <VrchatRoomContextSettings draft={draft} applySettings={()=>{}} />
          <ControlTooltip />
        </div>
      );
      const check=(condition,message)=>{if(!condition)throw new Error(message)};
      const wait=async predicate=>{for(let i=0;i<100;i++){if(predicate())return;await new Promise(resolve=>setTimeout(resolve,20))}throw new Error('Timed out')};
      const tooltip=()=>document.querySelector('.control-tooltip');
      const description=locale.translation.settings.capture.roomContext.description;
      try {
        await wait(()=>document.querySelector('#vrchat-room-context-title'));
        const section=document.querySelector('[aria-labelledby="vrchat-room-context-title"]');
        const titleBox=section.querySelector('.device-group-title');
        const firstToggle=section.querySelector('.device-group-content .settings-toggle-row');
        const heading=document.getElementById('vrchat-room-context-title');
        const trigger=section.querySelector('.settings-help-trigger');
        check(section && !section.textContent.includes(description),'Room context description is not shown inline');
        check(!section.querySelector('[role="status"]'),'Room context status indicator is removed');
        check(trigger && !trigger.hasAttribute('title'),'Help trigger exists without a native title attribute');
        const titleBoxRect=titleBox.getBoundingClientRect();
        const firstToggleRect=firstToggle.getBoundingClientRect();
        check(firstToggleRect.left>=titleBoxRect.right,'Room context toggles sit to the right of the title on desktop');
        check(Math.abs(firstToggleRect.top-titleBoxRect.top)<2,'Room context toggles align flush at the top with the title');
        check(heading.textContent===locale.translation.settings.capture.roomContext.title,'Heading text stays exact');
        const tailRect=heading.querySelector('.device-group-title-tail-text').getBoundingClientRect();
        const triggerRect=trigger.getBoundingClientRect();
        check(triggerRect.left>=tailRect.right && triggerRect.left-tailRect.right<=8,'Help trigger sits tightly to the right of the heading');
        check(Math.abs((triggerRect.top+triggerRect.bottom)/2-(tailRect.top+tailRect.bottom)/2)<3,'Help trigger aligns vertically on the same row as the heading');
        trigger.dispatchEvent(new PointerEvent('pointerover',{bubbles:true,pointerType:'mouse'}));
        await wait(()=>tooltip()?.classList.contains('prose'));
        const tip=tooltip();
        check(tip.getAttribute('role')==='tooltip' && tip.textContent===description,'Hovering help trigger shows the exact room context description');
        const rect=tip.getBoundingClientRect();
        check(rect.left>=4 && rect.right<=innerWidth-4 && rect.top>=4 && rect.bottom<=innerHeight-4,'Prose tooltip stays within viewport bounds');
        trigger.dispatchEvent(new PointerEvent('pointerout',{bubbles:true,pointerType:'mouse',relatedTarget:document.body}));
        await wait(()=>!tooltip());
        document.getElementById('result').textContent='PASS';
      } catch(error) {document.getElementById('result').textContent='FAIL: '+error.message}
    ` },
    bundle: true, write: false, outfile: "room-context-tooltip-test.js", format: "esm", platform: "browser", jsx: "automatic",
    define: { "import.meta.env.VITE_VRCS_SESSION_TOKEN": '""' },
  });
  const directory = mkdtempSync(join(tmpdir(), "vrcs-room-context-tooltip-"));
  try {
    const html = join(directory, "index.html");
    const javascript = bundle.outputFiles.find(file => file.path.endsWith(".js")).text;
    const stylesheet = bundle.outputFiles.find(file => file.path.endsWith(".css"))?.text ?? "";
    writeFileSync(html, '<style>' + stylesheet + '</style><div id="root"></div><pre id="result" hidden>PENDING</pre>'
      + '<script type="module">' + javascript.replace(/<\/script/gi, "<\\/script") + '</script>');
    const result = spawnSync(browser, [
      "--headless=new", "--dump-dom", "--virtual-time-budget=12000", "--disable-gpu", "--no-first-run",
      "--disable-background-networking", "--disable-extensions", "--disable-software-rasterizer", "--no-sandbox",
      "--window-size=960,420", "--user-data-dir=" + join(directory, "profile"), pathToFileURL(html).href,
    ], { encoding: "utf8", timeout: 30000, maxBuffer: 8 * 1024 * 1024 });
    assert.ifError(result.error);
    assert.equal(result.status, 0, result.stderr);
    const report = result.stdout.match(/<pre id="result"[^>]*>([^<]*)<\/pre>/)?.[1];
    assert.equal(report, "PASS", `${report || "No result"}\n${result.stderr}\n${result.stdout.slice(-2000)}`);
  } finally {
    rmSync(directory, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
  }
});
