import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { existsSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import test from "node:test";
import { build } from "esbuild";

const testDirectory = dirname(fileURLToPath(import.meta.url));
const browser = [
  "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
  "/Applications/Chromium.app/Contents/MacOS/Chromium",
  "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
  "/usr/bin/google-chrome",
  "/usr/bin/chromium",
  "/usr/bin/chromium-browser",
  ...[process.env.PROGRAMFILES, process.env["PROGRAMFILES(X86)"], process.env.LOCALAPPDATA]
    .filter(Boolean).flatMap(root => [
      join(root, "Google/Chrome/Application/chrome.exe"),
      join(root, "Microsoft/Edge/Application/msedge.exe"),
    ]),
].find(existsSync);

for (const [label, width, height] of [["desktop", 1180, 760], ["small window at 150% scale", 573, 413]]) {
  test("live subtitles follow the Chatbox and return to latest after remount: " + label, {
    timeout: 30000, skip: !browser && "Chrome or Edge is required",
  }, () => checkLiveScroll(width, height));
}

async function checkLiveScroll(width, height) {
  const bundle = await build({
    stdin: { resolveDir: join(testDirectory, ".."), loader: "tsx", contents: String.raw`
      import React, { StrictMode, useCallback, useState } from 'react';
      import { createRoot } from 'react-dom/client';
      import { flushSync } from 'react-dom';
      import i18next from 'i18next';
      import { initReactI18next } from 'react-i18next';
      import en from './src/i18n/locales/en-US.json';
      import { prefersReducedMotion, updateReducedMotionPreference } from './src/shared/app-motion';
      import { DesktopShell } from './src/app/DesktopShell';
      import { previewChatboxLocally } from './src/chatbox/chatbox';
      import { useChatboxWorkspace } from './src/chatbox/useChatboxWorkspace';
      import { useConversationWorkspace } from './src/conversations/useConversationWorkspace';
      import { publishSubtitleItems } from './src/subtitles/subtitle-store';
      import './src/styles.css';
      import './src/styles/app-shell.css';

      await i18next.use(initReactI18next).init({ lng: 'en-US', resources: { 'en-US': { translation: en.translation } } });
      const noop = () => {};
      const reportError = reason => { throw reason; };
      const conversation = { id: 'current', active: true, subtitle_count: 30,
        started_at: '2026-10-31T00:00:00Z', updated_at: '2026-10-31T00:00:00Z',
        ended_at: null, automatic_title: null, custom_title: null, icon: null };
      const pastConversation = { id: 'past', active: false, subtitle_count: 30,
        started_at: '2026-10-30T00:00:00Z', updated_at: '2026-10-30T00:00:00Z',
        ended_at: '2026-10-30T01:00:00Z', automatic_title: null, custom_title: null, icon: null };
      window.fetch = async (url, init) => Response.json(String(url).endsWith('/api/chatbox/preview')
        ? previewChatboxLocally(JSON.parse(init.body)) : { conversations: [conversation, pastConversation] });
      const subtitle = (id, conversationId = 'current') => ({ id, conversation_id: conversationId, text: 'Message ' + id,
        source: 'speaker', language: 'en', created_at: conversationId === 'past' ? pastConversation.started_at : conversation.started_at,
        started_at: null, ended_at: null, translations: [] });
      const settings = { asr: { backend: 'test' }, audio: { output: { mode: 'system' } }, osc: { enabled: true } };
      let showDesktop, appendSubtitle, editDraft, selectConversation;
      function Fixture() {
        // The workspace survives while onboarding or compact mode replaces the desktop.
        const [shown, setShown] = useState(false);
        const [openedId, setOpenedId] = useState('current');
        const chatbox = useChatboxWorkspace(settings);
        editDraft = changes => flushSync(() => chatbox.setDraft({ ...chatbox.draft, ...changes }));
        const [rowsByConversation, setRowsByConversation] = useState(() => {
          const initial = {
            current: Array.from({ length: 30 }, (_, i) => subtitle(30 - i, 'current')),
            past: Array.from({ length: 30 }, (_, i) => subtitle(1030 - i, 'past')),
          };
          publishSubtitleItems(initial.current);
          return initial;
        });
        showDesktop = value => flushSync(() => setShown(value));
        appendSubtitle = () => flushSync(() => setRowsByConversation(current => {
          const nextCurrent = [subtitle(current.current.length + 1, 'current'), ...current.current];
          if (openedId === 'current') publishSubtitleItems(nextCurrent);
          return { ...current, current: nextCurrent };
        }));
        const openConversation = useCallback(async id => {
          const nextId = id ?? 'current';
          publishSubtitleItems(rowsByConversation[nextId] ?? []);
          setOpenedId(nextId);
        }, [rowsByConversation]);
        const conversations = useConversationWorkspace({ coreReady: true, page: 'live',
          openedConversationId: openedId, conversationCatalogEvent: null,
          openConversation, openConversationAt: noop, hasOlderSubtitles: false,
          reportError, clearErrorFrom: noop });
        selectConversation = id => conversations.selectConversation(id);
        return shown ? <DesktopShell page="live" settingsInitialCategory="system"
          setPage={noop} setSettingsInitialCategory={noop} workspace={{
            conversations, locale: 'en-US', runtime: { ready: true, connection: 'connected', health: null, capabilities: {} },
            capture: { playerAudioStart: {} }, compact: {}, settings: { value: settings },
            subtitles: { openedConversationId: openedId, loadingConversation: false, focusedSubtitleId: null, loadOlder: noop },
            learning: { workspace: {}, actions: {} }, selection: { clear: noop, selectText: noop },
            providers: { catalog: { profiles: [], providerDefinitions: [] }, translationLanguageCodes: ['ja'] }, chatbox,
            integrations: { updater: { downloadedBytes: 0, totalBytes: null, noticeVisible: false } },
            dictionary: {}, onboarding: {}, playerDisplay: { defaultLanguages: [],
              preferences: { hiddenTracks: [], hiddenSourceLanguages: null },
              hiddenTracks: [], hiddenSourceLanguages: [], update: noop },
          }} /> : <p>Desktop hidden</p>;
      }
      const wait = async predicate => {
        for (let i = 0; i < 100; i++) {
          if (predicate()) return;
          await new Promise(resolve => setTimeout(resolve, 20));
        }
        throw new Error('Timed out: ' + predicate);
      };
      const check = (condition, message) => { if (!condition) throw new Error(message); };
      const settle = () => new Promise(resolve => setTimeout(resolve, 100));
      const region = () => document.querySelector('.app-scroll-region');
      const button = () => document.querySelector('.live-scroll-to-bottom');
      const atBottom = () => Math.abs(region().scrollHeight - region().clientHeight - region().scrollTop) <= 1;
      const toggleChatbox = () => flushSync(() => document.querySelector('.bottom-dock button[aria-expanded]').click());
      const composer = () => document.querySelector('.chatbox-composer');
      const latestBubble = () => Array.from(document.querySelectorAll('.conversation .bubble')).at(-1);
      const latestBottom = () => latestBubble().getBoundingClientRect().bottom;
      const toggleSendSettings = async () => {
        await wait(() => {
          const slot = composer().parentElement;
          const recorded = parseFloat(getComputedStyle(document.querySelector('.workspace-frame'))
            .getPropertyValue('--chatbox-composer-height'));
          return Math.abs(recorded - slot.offsetHeight) <= 1;
        });
        await Promise.all(region().firstElementChild.getAnimations().map(animation => animation.finished));
        const scroll = region();
        const height = scroll.clientHeight;
        const top = scroll.scrollTop;
        const bubbleBottom = latestBottom();
        const panel = composer().querySelector('.chatbox-details-reveal');
        flushSync(() => composer().querySelector('.chatbox-expand-button').click());
        do {
          await new Promise(requestAnimationFrame);
          check(scroll.clientHeight === height && Math.abs(scroll.scrollTop - top) <= 1 && Math.abs(latestBottom() - bubbleBottom) <= 1,
            'Opening and closing send settings keeps the subtitle viewport and bubble position fixed');
        } while (panel.getAnimations().length);
        return panel;
      };
      const checkFloatingHitTest = messagePrefix => {
        const regionBounds = region().getBoundingClientRect();
        const composerBounds = composer().getBoundingClientRect();
        const scrim = document.querySelector('.sidebar-scrim');
        const checkPoint = (x, y, label) => {
          const hit = document.elementFromPoint(x, y);
          check(hit && !composer().parentElement.contains(hit),
            messagePrefix + label + ' does not hit the floating Chatbox slot');
          if (!scrim) {
            check(region().contains(hit),
              messagePrefix + label + ' reaches the conversation');
          }
        };
        if (composerBounds.left - regionBounds.left >= 8) {
          const sideX = Math.max(regionBounds.left + 4, composerBounds.left - 4);
          const midY = composerBounds.top + composerBounds.height / 2;
          checkPoint(sideX, midY, 'pointer input beside the floating Chatbox');
        }
        const belowY = composerBounds.bottom + 8;
        const centerX = composerBounds.left + composerBounds.width / 2;
        checkPoint(centerX, belowY, 'pointer input below the floating Chatbox');
      };
      const dock = () => document.querySelector('.bottom-dock');
      const toolbar = () => document.querySelector('.live-toolbar');
      const checkChatboxLayout = async () => {
        const baseline = latestBottom();
        const fullHeight = region().parentElement.clientHeight;
        check(region().clientHeight === fullHeight, 'The closed Chatbox leaves the full scroll area available');
        check(getComputedStyle(toolbar()).backgroundColor === 'rgba(0, 0, 0, 0)'
          && getComputedStyle(toolbar()).pointerEvents === 'none',
          'The top status bar floats over the conversation without a background row');
        check(baseline < dock().getBoundingClientRect().top,
          'The latest bubble clears the floating bottom dock');
        const positions = new Set();
        let frame;
        const sample = () => { positions.add(Math.round(latestBottom())); frame = requestAnimationFrame(sample); };
        sample();
        try {
          toggleChatbox();
          await wait(() => composer() && latestBottom() <= baseline - composer().offsetHeight + 1 && atBottom());
        } finally { cancelAnimationFrame(frame); }
        if (prefersReducedMotion()) {
          check(parseFloat(getComputedStyle(region().firstElementChild).transitionDuration) < 0.001,
            'Reduced motion skips the layout transition');
        } else {
          check(positions.size > 2, 'The latest bubble moves through intermediate positions');
        }
        check(region().clientHeight === fullHeight, 'The open Chatbox floats without shrinking the scroll area');
        check(getComputedStyle(composer().parentElement).backgroundColor === 'rgba(0, 0, 0, 0)',
          'The floating Chatbox slot has no background placeholder');
        check(getComputedStyle(composer().parentElement).pointerEvents === 'none',
          'The floating Chatbox slot passes pointer events outside the composer');
        checkFloatingHitTest('');
        const clearOfPanel = () => latestBottom() < composer().getBoundingClientRect().top;
        check(clearOfPanel(), 'The latest bubble clears the Chatbox input');
        const collapsedHeight = composer().offsetHeight;
        editDraft({ original: 'First line\nSecond line\nThird line' });
        await wait(() => composer().offsetHeight > collapsedHeight && clearOfPanel() && atBottom());
        const panel = await toggleSendSettings();
        const bounds = panel.getBoundingClientRect();
        check(bounds.height > 0 && bounds.top >= region().getBoundingClientRect().top && bounds.bottom <= composer().getBoundingClientRect().top + 1,
          'Send settings open above the input bar within the workspace');
        check(panel.contains(document.elementFromPoint(bounds.left + bounds.width / 2, bounds.top + bounds.height / 2)),
          'The floating settings receive pointer input');
        const details = composer().querySelector('.chatbox-details');
        check(details.offsetWidth === details.clientWidth,
          'Send settings hide their scrollbar to avoid layout reflow');
        details.scrollTop = details.scrollHeight;
        check(details.clientHeight >= 30 && details.lastElementChild.getBoundingClientRect().bottom <= details.getBoundingClientRect().bottom + 1,
          'All send settings are reachable');
        check(composer().querySelector('.chatbox-send-button').getBoundingClientRect().bottom <= composer().getBoundingClientRect().bottom,
          'The send button stays visible');
        const previousMessage = latestBubble();
        appendSubtitle(); await wait(() => latestBubble() !== previousMessage && atBottom() && clearOfPanel());
        await toggleSendSettings();
        check(panel.inert && panel.getAttribute('aria-hidden') === 'true', 'Collapsed send settings do not intercept input');
        editDraft({ original: 'x'.repeat(145), translation: 'Translated' });
        const warning = () => composer().querySelector('.chatbox-inline-message.error');
        await wait(() => warning() && clearOfPanel() && atBottom());
        await toggleSendSettings();
        check(warning(), 'The over-limit warning stays with the input bar while settings are open');
        toggleChatbox();
        await wait(() => !composer() && atBottom() && Math.abs(latestBottom() - baseline) <= 1);
        editDraft({ original: '', translation: null });
      };
      try {
        flushSync(() => createRoot(document.getElementById('root')).render(<StrictMode><Fixture /></StrictMode>));
        await settle();
        for (const phase of ['startup', 'desktop remount']) {
          showDesktop(true);
          await wait(() => region()?.scrollHeight - region()?.clientHeight > 1000);
          const scroll = region();
          scroll.scrollTop = scroll.scrollHeight;
          await settle();
          scroll.dispatchEvent(new WheelEvent('wheel', { deltaY: -240, bubbles: true }));
          scroll.scrollTop -= 240;
          await settle();
          check(button(), phase + ': scrolling up reveals the return button');
          check(button().getBoundingClientRect().height > 0, phase + ': the button is visible');
          const top = scroll.scrollTop;
          toggleChatbox(); await wait(composer);
          check(scroll.clientHeight === scroll.parentElement.clientHeight,
            phase + ': open Chatbox keeps full scroll height while reading history');
          checkFloatingHitTest(phase + ': ');
          await wait(() => button() && button().getBoundingClientRect().bottom <= composer().parentElement.getBoundingClientRect().top + 1);
          check(button() && !button().classList.contains('closing'),
            phase + ': return-to-bottom button remains visible above .live-chatbox-slot when Chatbox is open');
          await toggleSendSettings();
          await toggleSendSettings();
          toggleChatbox(); await wait(() => !composer());
          check(Math.abs(scroll.scrollTop - top) <= 1, phase + ': toggling Chatbox preserves the reading position');
          appendSubtitle();
          await settle();
          check(Math.abs(scroll.scrollTop - top) <= 1, phase + ': new messages preserve history position');
          flushSync(() => button().click());
          await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
          check(!atBottom(), phase + ': returning to latest animates instead of jumping');
          await wait(() => scroll.scrollTop > top);
          appendSubtitle();
          await wait(() => !button() && atBottom());
          appendSubtitle();
          await wait(atBottom);
          updateReducedMotionPreference(phase === 'desktop remount');
          await checkChatboxLayout();
          selectConversation('past');
          await wait(() => latestBubble()?.textContent === 'Message 1030' && atBottom());
          await settle();
          const pastBaseline = latestBottom();
          const pastFullHeight = scroll.parentElement.clientHeight;
          toggleChatbox();
          await wait(() => composer()
            && latestBottom() <= pastBaseline - composer().offsetHeight + 1
            && latestBottom() < composer().getBoundingClientRect().top
            && atBottom());
          check(scroll.clientHeight === pastFullHeight,
            phase + ': past conversation open Chatbox keeps full scroll height');
          toggleChatbox();
          await wait(() => !composer() && atBottom() && Math.abs(latestBottom() - pastBaseline) <= 1);
          scroll.dispatchEvent(new WheelEvent('wheel', { deltaY: -240, bubbles: true }));
          scroll.scrollTop -= 240;
          await settle();
          check(button(), phase + ': past conversation scrolling up reveals the return button');
          const pastTop = scroll.scrollTop;
          toggleChatbox(); await wait(composer);
          toggleChatbox(); await wait(() => !composer());
          check(Math.abs(scroll.scrollTop - pastTop) <= 1,
            phase + ': past conversation toggling Chatbox preserves reading position');
          selectConversation('current');
          await wait(() => latestBubble()?.textContent !== 'Message 1030' && atBottom());
          showDesktop(false);
          await settle();
        }
        document.getElementById('result').textContent = 'PASS';
      } catch (error) {
        document.getElementById('result').textContent = error.stack;
      }
    ` },
    plugins: [{ name: "locale-catalog-fixture", setup(build) {
      build.onResolve({ filter: /(?:i18n\/catalog|^\.\/catalog)$/ }, () => ({ path: "locale-catalog", namespace: "fixture" }));
      build.onLoad({ filter: /.*/, namespace: "fixture" }, () => ({
        resolveDir: join(testDirectory, ".."),
        contents: 'import en from "./src/i18n/locales/en-US.json"; export const localeCatalog = [en]; export const supportedUiLocales = ["en-US"]; export const localeResources = { "en-US": { translation: en.translation } };',
      }));
    } }],
    bundle: true, write: false, outfile: "test.js", format: "esm", platform: "browser", jsx: "automatic",
    loader: { ".md": "text" },
    define: { "import.meta.env.VITE_VRCS_SESSION_TOKEN": '""' },
  });
  const directory = mkdtempSync(join(testDirectory, ".live-scroll-lifecycle-browser-"));
  let browserProcess, socket;
  try {
    const javascript = bundle.outputFiles.find(file => file.path.endsWith(".js")).text;
    const stylesheet = bundle.outputFiles.find(file => file.path.endsWith(".css")).text;
    const html = join(directory, "test.html");
    writeFileSync(html, '<!doctype html><style>' + stylesheet + '</style><div id="root"></div><pre id="result">PENDING</pre>'
      + '<script>window.addEventListener("error", e => document.getElementById("result").textContent = e.error?.stack ?? e.message)</script><script type="module">'
      + javascript.replace(/<\/script/gi, "<\\/script") + '</script>');
    browserProcess = spawn(browser, [
      "--headless=new", "--disable-gpu", "--no-first-run", "--disable-background-networking", "--disable-extensions",
      "--window-size=1180,760", "--remote-debugging-port=0",
      "--user-data-dir=" + join(directory, "profile"), "about:blank",
    ], { timeout: 20000, windowsHide: true });
    const endpoint = await new Promise((resolve, reject) => {
      let stderr = "";
      browserProcess.once("error", reject);
      browserProcess.once("exit", code => reject(new Error("Browser exited: " + code + " " + stderr)));
      browserProcess.stderr.on("data", chunk => {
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
    socket.addEventListener("message", event => {
      const response = JSON.parse(event.data);
      const request = pending.get(response.id);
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
    const page = targetInfos.find(target => target.type === "page");
    const { sessionId } = await send("Target.attachToTarget", { targetId: page.targetId, flatten: true });
    await send("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 1, mobile: false }, sessionId);
    await send("Page.navigate", { url: pathToFileURL(html).href }, sessionId);
    let outcome;
    const deadline = Date.now() + 15000;
    while (Date.now() < deadline) {
      const response = await send("Runtime.evaluate", {
        expression: "document.getElementById('result')?.textContent", returnByValue: true,
      }, sessionId);
      outcome = response.result?.value;
      if (outcome && outcome !== "PENDING") break;
      await new Promise(resolve => setTimeout(resolve, 40));
    }
    assert.equal(outcome, "PASS");
    await send("Browser.close");
  } finally {
    socket?.close();
    if (browserProcess?.pid && browserProcess.exitCode === null) {
      browserProcess.kill();
      await new Promise(resolve => browserProcess.exitCode !== null ? resolve() : browserProcess.once("exit", resolve));
    }
    rmSync(directory, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
  }
}
