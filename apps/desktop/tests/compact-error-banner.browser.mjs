import assert from "node:assert/strict";
import { spawn } from "node:child_process";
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
    .filter(Boolean).flatMap((root) => [
      join(root, "Google/Chrome/Application/chrome.exe"),
      join(root, "Microsoft/Edge/Application/msedge.exe"),
    ]),
].filter(Boolean).find(existsSync);

test("compact error banner flows below captions, expands native height, coordinates with chatbox/overlays/max-height, and falls back when locked", {
  timeout: 60000,
  skip: !browser && "Chrome or Edge is required",
}, async () => {
  const bundle = await build({
    stdin: {
      resolveDir: join(testDirectory, ".."),
      loader: "tsx",
      contents: String.raw`
        import React, { useState } from 'react';
        import { createRoot } from 'react-dom/client';
        import { flushSync } from 'react-dom';
        import { emit } from '@tauri-apps/api/event';
        import { mockIPC, mockWindows } from '@tauri-apps/api/mocks';
        import i18next from 'i18next';
        import { initReactI18next } from 'react-i18next';
        import locale from './src/i18n/locales/en-US.json';
        import { CompactEntry } from './src/app/CompactEntry';
        import { useRuntimeErrors } from './src/core-client/useRuntimeErrors';
        import { useCompactWindow } from './src/shell/useCompactWindow';
        import { useChatboxWorkspace } from './src/chatbox/useChatboxWorkspace';
        import { publishSubtitleItems } from './src/subtitles/subtitle-store';
        import { previewChatboxLocally } from './src/chatbox/chatbox';
        import './src/styles.css';

        const check = (condition, message) => { if (!condition) throw new Error(message); };
        const wait = async (predicate, label = '') => {
          const end = Date.now() + 5000;
          while (!predicate()) {
            if (Date.now() > end) throw new Error('Timed out: ' + (label || predicate.toString()));
            await new Promise((resolve) => setTimeout(resolve, 20));
          }
        };
        const settle = () => new Promise((resolve) => setTimeout(resolve, 80));
        const noop = () => {};

        let nativeSize = { width: 1180, height: 760 };
        let constraints = null;
        let lockedNative = false;
        let resizeCalls = 0;
        let lockedResizeAttempts = 0;
        const applySize = (size) => {
          nativeSize = size;
          document.documentElement.style.setProperty('--test-width', size.width + 'px');
          document.documentElement.style.setProperty('--test-height', size.height + 'px');
          window.dispatchEvent(new Event('resize'));
        };

        mockWindows('main');
        mockIPC(async (cmd, args) => {
          if (cmd === 'plugin:window|inner_size') return nativeSize;
          if (cmd === 'plugin:window|scale_factor') return 1;
          if (cmd === 'plugin:window|outer_position') return { x: 100, y: 100 };
          if (cmd === 'plugin:window|outer_size') return nativeSize;
          if (cmd === 'plugin:window|is_maximized') return false;
          if (cmd === 'plugin:window|is_minimized') return false;
          if (cmd === 'plugin:window|set_size') {
            applySize(args.value.size);
            return;
          }
          if (cmd === 'plugin:window|set_size_constraints') { constraints = args.value; return; }
          if (cmd === 'plugin:window|set_resizable' || cmd === 'plugin:window|set_shadow') return;
          if (cmd === 'set_compact_window_topmost') return;
          if (cmd === 'configure_compact_lock') return;
          if (cmd === 'set_compact_lock') {
            lockedNative = Boolean(args.locked);
            await emit('compact-lock-changed', { locked: lockedNative });
            return;
          }
          if (cmd === 'resize_compact_window') {
            if (lockedNative) {
              lockedResizeAttempts++;
              return null;
            }
            resizeCalls++;
            const input = args.args;
            const baseHeight = input.syncUserHeight
              ? Math.min(720, Math.max(160, Math.round(input.baseHeight + nativeSize.height - input.previousNativeHeight)))
              : Math.min(720, Math.max(160, Math.round(input.baseHeight)));
            const extra = input.overlayOpen ? 0 : Math.min(560, Math.max(0, Math.ceil(input.chatboxHeight)));
            const targetHeight = input.overlayOpen ? 520 : Math.min(720, Math.max(160, Math.round(baseHeight + extra)));
            constraints = {
              minWidth: { Logical: 480 },
              minHeight: { Logical: input.overlayOpen ? 520 : 160 + extra },
              maxHeight: { Logical: input.overlayOpen ? 520 : 720 },
            };
            await new Promise((resolve) => setTimeout(resolve, 20));
            applySize({ width: nativeSize.width, height: targetHeight });
            return { width: nativeSize.width, height: targetHeight, baseHeight };
          }
        }, { shouldMockEvents: true });

        window.fetch = async (url, init) => {
          if (url.endsWith('/api/chatbox/preview')) {
            return new Response(JSON.stringify(previewChatboxLocally(JSON.parse(init.body))), {
              headers: { 'Content-Type': 'application/json' },
            });
          }
          throw new Error('Unexpected fetch: ' + url);
        };

        await i18next.use(initReactI18next).init({
          lng: 'en-US',
          resources: { 'en-US': { translation: locale.translation } },
        });

        publishSubtitleItems([
          {
            id: 1,
            text: 'Welcome to VRChat! This subtitle should remain completely readable.',
            language: 'en',
            source: 'speaker',
            started_at: null,
            ended_at: null,
            created_at: '2026-10-26T00:00:00Z',
            translations: [
              {
                text: '欢迎来到 VRChat！这条字幕应当始终清晰可读。',
                source_language: 'en',
                target_language: 'zh-Hans',
                provider: 'local',
                model: null,
                created_at: '2026-10-26T00:00:00Z',
              },
            ],
          },
        ]);

        let controller;
        let chat;
        let runtimeErrors;
        let update;
        let retryCount = 0;

        function Fixture() {
          const [state, setState] = useState({
            startupFailed: false,
            overlay: false,
            selectionOpen: false,
          });
          runtimeErrors = useRuntimeErrors();
          update = (partial) => flushSync(() => {
            if ('error' in partial) {
              if (partial.error) {
                runtimeErrors.reportMessage(partial.source ?? 'general', partial.error);
              } else {
                runtimeErrors.clearError();
              }
            }
            const rest = { ...partial };
            delete rest.error;
            delete rest.source;
            if (Object.keys(rest).length > 0) {
              setState((current) => ({ ...current, ...rest }));
            }
          });
          const settings = {
            features: { learning: true, anki: false },
            anki: { enabled: false },
            osc: { enabled: true },
            unitext: { enabled: false },
            translation: { microphone_targets: [{ target_language: 'en' }] },
            audio: { output: { mode: 'system' } },
          };
          controller = useCompactWindow({
            alwaysOnTopAvailable: true,
            desktopOs: 'windows',
            clearErrorFrom: noop,
            reportError: noop,
          });
          chat = useChatboxWorkspace(settings, null);
          const selection = state.selectionOpen
            ? {
              target: { selectedText: 'VRChat', context: 'Welcome to VRChat! This subtitle should remain completely readable.' },
              tool: 'dictionary',
              lookup: { selectedText: 'VRChat', context: 'Welcome to VRChat! This subtitle should remain completely readable.', term: 'VRChat', entries: [] },
              lookupLoading: false,
              lookupError: null,
              retryLookup: async () => {},
              openAi: async () => {},
              close: () => update({ overlay: false, selectionOpen: false }),
              clear: () => update({ overlay: false, selectionOpen: false }),
              selectText: async () => {},
            }
            : { target: null, tool: null, lookup: null, clear: noop, close: noop, selectText: async () => {} };

          return controller.compact ? (
            <CompactEntry
              compact={{ ...controller, overlayOpen: state.overlay, selectionPanelOpen: state.selectionOpen }}
              chatbox={chat}
              providers={{ translationLanguageCodes: ['en', 'ja'], allowCustomTranslationLanguage: true }}
              runtime={{
                ready: true,
                error: runtimeErrors.error,
                startupFailed: state.startupFailed,
                retry: async () => { retryCount++; },
                dismissError: runtimeErrors.dismissError,
                suppressErrorForSession: runtimeErrors.suppressErrorForSession,
                reportError: runtimeErrors.reportError,
                health: { capture_requested: true },
              }}
              capture={{ pending: false, available: true, toggleCapture: noop }}
              settings={{ value: settings }}
              selection={selection}
              learning={{ workspace: { isCaptured: () => false, collectLookup: async () => null }, actions: {} }}
              playerDisplay={{ hiddenTracks: [], hiddenSourceLanguages: [] }}
            />
          ) : null;
        }

        const root = createRoot(document.getElementById('root'));
        flushSync(() => root.render(<Fixture />));

        const rect = (selector) => document.querySelector(selector)?.getBoundingClientRect();
        const bannerHeight = () => Math.ceil(rect('.compact-error-banner')?.height ?? 0);
        const composerHeight = () => Math.ceil(rect('.compact-chatbox')?.height ?? 0);

        window.__compactErrorTest = {
          state: () => ({ nativeSize, constraints, resizeCalls, lockedResizeAttempts, locked: controller?.locked }),
          showShortError: async () => {
            update({ error: null, startupFailed: false });
            await wait(() => !document.querySelector('.compact-error-banner') && nativeSize.height === 160, 'reset before short shot');
            applySize({ width: 720, height: 160 });
            await settle();
            update({ error: 'Audio capture device disconnected. Reconnect your microphone to resume.', source: 'shot-short', startupFailed: true });
            await wait(() => bannerHeight() > 0 && nativeSize.height === 160 + bannerHeight(), 'short error expand');
            await settle();
          },
          showNarrowError: async () => {
            update({ error: null, startupFailed: false });
            await wait(() => !document.querySelector('.compact-error-banner') && nativeSize.height === 160, 'reset before narrow shot');
            applySize({ width: 480, height: 160 });
            await settle();
            update({ error: 'Audio capture device disconnected. Reconnect your microphone to resume.', source: 'shot-narrow', startupFailed: true });
            await wait(() => bannerHeight() > 0 && nativeSize.height === 160 + bannerHeight(), 'narrow error expand');
            await settle();
          },
          showLongError: async () => {
            update({ error: null, startupFailed: false });
            await wait(() => !document.querySelector('.compact-error-banner') && nativeSize.height === 160, 'reset before long shot');
            applySize({ width: 720, height: 160 });
            await settle();
            update({
              error: Array.from({ length: 12 }, (_, i) => 'Line ' + (i + 1) + ': Detailed upstream API error diagnostics with request trace id and retry guidance.').join('\n'),
              source: 'shot-long',
              startupFailed: true,
            });
            await wait(() => {
              const msg = document.querySelector('.compact-error-banner .error-banner-message');
              return msg && msg.scrollHeight > msg.clientHeight && nativeSize.height === Math.min(720, controller.height + bannerHeight());
            }, 'long error cap and scroll');
            await settle();
          },
          openChatboxWithError: async () => {
            flushSync(() => document.querySelector('.compact-chatbox-toggle').click());
            await wait(() => {
              const reveal = rect('.compact-chatbox-reveal');
              return document.querySelector('.chatbox-composer')
                && reveal && reveal.height >= composerHeight() - 1
                && nativeSize.height === Math.min(720, controller.height + composerHeight() + bannerHeight());
            }, 'chatbox + error expand');
            await settle();
          },
          showLockedFallback: async () => {
            update({ error: null, startupFailed: false });
            if (chat.open) flushSync(() => chat.close());
            await wait(() => !document.querySelector('.compact-error-banner') && !document.querySelector('.chatbox-composer') && nativeSize.height === 160, 'reset before lock');
            flushSync(() => document.querySelector('.compact-lock-toggle').click());
            await wait(() => controller.locked === true, 'locked');
            update({ error: 'Locked mode error: microphone stream interrupted while window is click-through locked. Unlock to dismiss or retry.', source: 'shot-locked' });
            await wait(() => Boolean(document.querySelector('.compact-error-banner')), 'locked error visible');
            await settle();
          },
        };

        try {
          await wait(() => controller, 'controller mounted');
          await controller.enterCompact();
          await wait(() => document.querySelector('.compact-shell') && nativeSize.height === 160, 'compact entered');
          await settle();

          // 1. Short error: flows below subtitle card & expands native window height
          update({ error: 'Audio capture device disconnected.', source: 'capture', startupFailed: true });
          await wait(() => bannerHeight() > 0 && nativeSize.height === 160 + bannerHeight(), 'short error resize');
          await settle();

          const shellRect = rect('.compact-shell');
          const contentRect = rect('.compact-content');
          const actionsRect = rect('.compact-actions');
          const bannerRect = rect('.compact-error-banner');
          const rootRect = rect('.compact-root');
          check(getComputedStyle(document.querySelector('.compact-error-banner')).position !== 'absolute', 'Error banner is no longer absolutely positioned');
          check(bannerRect.top >= shellRect.bottom - 1, 'Error banner renders below compact subtitle shell');
          check(bannerRect.top >= contentRect.bottom - 1, 'Error banner does not overlap subtitle text');
          check(bannerRect.top >= actionsRect.bottom - 1, 'Error banner does not overlap action buttons');
          check(bannerRect.bottom <= rootRect.bottom + 1, 'Error banner stays within compact window bounds');
          check(Math.abs(shellRect.height - 158) <= 1, 'Subtitle shell keeps full base height');

          // Retry, suppress-for-session, and close buttons remain clickable and inside banner bounds
          const retryBtn = document.querySelector('.compact-error-banner .error-banner-action:not(.error-banner-suppress)');
          const suppressBtn = document.querySelector('.compact-error-banner .error-banner-suppress');
          const closeBtn = document.querySelector('.compact-error-banner .error-banner-close');
          check(retryBtn && suppressBtn && closeBtn, 'Retry, suppress-for-session, and close buttons render');
          check(suppressBtn.textContent.trim() === "Don't show again in this session", 'Suppress button renders localized label');
          for (const [label, el] of [['retry', retryBtn], ['suppress', suppressBtn], ['close', closeBtn]]) {
            const btnRect = el.getBoundingClientRect();
            check(btnRect.left >= bannerRect.left && btnRect.right <= bannerRect.right + 1, label + ' button stays horizontally inside banner');
            check(btnRect.bottom <= rootRect.bottom + 1, label + ' button stays vertically inside compact window');
          }
          flushSync(() => retryBtn.click());
          check(retryCount === 1, 'Retry button remains clickable');

          // Regular close dismisses and restores height, and same error can reappear
          flushSync(() => closeBtn.click());
          await wait(() => !document.querySelector('.compact-error-banner') && nativeSize.height === 160, 'dismiss restores height');
          await settle();
          check(controller.height === 160, 'Dismissing error preserves base caption height');

          // 1b. Session suppression: clicking "Don't show again in this session" dismisses and mutes repeated error, while different error still shows
          update({ error: 'Audio capture device disconnected.', source: 'capture', startupFailed: true });
          await wait(() => bannerHeight() > 0 && nativeSize.height === 160 + bannerHeight(), 're-reported error expands');
          await settle();
          flushSync(() => document.querySelector('.compact-error-banner .error-banner-suppress').click());
          await wait(() => !document.querySelector('.compact-error-banner') && nativeSize.height === 160, 'suppress dismisses and restores height');
          await settle();

          // Re-reporting the exact same error stays suppressed
          update({ error: 'Audio capture device disconnected.', source: 'capture', startupFailed: true });
          await settle();
          check(!document.querySelector('.compact-error-banner') && nativeSize.height === 160, 'Repeated occurrence of suppressed error stays muted in session');

          // A different error still displays normally
          update({ error: 'Translation provider timed out.', source: 'translation:42', startupFailed: true });
          await wait(() => bannerHeight() > 0 && nativeSize.height === 160 + bannerHeight(), 'different error displays normally');
          await settle();
          check(document.querySelector('.compact-error-banner .error-banner-message').textContent.includes('Translation provider timed out.'), 'Unrelated error renders normally');

          // 1c. Narrow compact width (480px): buttons wrap cleanly onto action row without overflowing or clipping
          applySize({ width: 480, height: 160 + bannerHeight() });
          await settle();
          await wait(() => bannerHeight() > 0 && nativeSize.height === 160 + bannerHeight(), 'narrow width resize');
          await settle();
          const narrowRootRect = rect('.compact-root');
          const narrowBannerRect = rect('.compact-error-banner .error-banner');
          const narrowActionsRect = rect('.compact-error-banner .error-banner-actions');
          const narrowRetryRect = document.querySelector('.compact-error-banner .error-banner-action:not(.error-banner-suppress)').getBoundingClientRect();
          const narrowSuppressRect = document.querySelector('.compact-error-banner .error-banner-suppress').getBoundingClientRect();
          const narrowCloseRect = document.querySelector('.compact-error-banner .error-banner-close').getBoundingClientRect();
          check(narrowBannerRect.right <= narrowRootRect.right + 1, 'Narrow banner stays inside 480px compact window');
          check(narrowActionsRect.right <= narrowBannerRect.right + 1, 'Narrow actions container stays inside banner');
          check(Math.abs(narrowRetryRect.top - narrowSuppressRect.top) <= 2 && Math.abs(narrowSuppressRect.top - narrowCloseRect.top) <= 2, 'Action buttons stay aligned on one clean row at 480px width');
          check(narrowCloseRect.right <= narrowBannerRect.right + 1 && narrowCloseRect.bottom <= narrowRootRect.bottom + 1, 'Close button stays in bounds at 480px width');

          // Restore width to 720px and clear error before long-error test
          update({ error: null, startupFailed: false });
          await wait(() => !document.querySelector('.compact-error-banner') && nativeSize.height === 160, 'clear before long error');
          applySize({ width: 720, height: 160 });
          await settle();

          // 2. Long error message: capped height + scrollable message + controls in bounds
          const longError = Array.from({ length: 14 }, (_, i) => 'Error line ' + (i + 1) + ': Very long diagnostic payload describing connection failure and recovery steps.').join('\n');
          update({ error: longError, source: 'long-test', startupFailed: true });
          await wait(() => bannerHeight() > 0 && nativeSize.height === 160 + bannerHeight(), 'long error resize');
          await settle();

          const messageEl = document.querySelector('.compact-error-banner .error-banner-message');
          const longBannerRect = rect('.compact-error-banner');
          const longCloseRect = document.querySelector('.compact-error-banner .error-banner-close').getBoundingClientRect();
          check(longBannerRect.height <= 145, 'Long error banner height is capped (' + longBannerRect.height + 'px)');
          check(messageEl.scrollHeight > messageEl.clientHeight, 'Long error message scrolls internally');
          check(longCloseRect.bottom <= rect('.compact-root').bottom + 1, 'Controls stay in bounds for long error messages');

          // 3. Coordination with compact-chatbox & COMPACT_WINDOW_MAX_HEIGHT (720px)
          flushSync(() => document.querySelector('.compact-chatbox-toggle').click());
          await wait(() => {
            const reveal = rect('.compact-chatbox-reveal');
            return document.querySelector('.chatbox-composer')
              && reveal && reveal.height >= composerHeight() - 1
              && nativeSize.height === Math.min(720, 160 + composerHeight() + bannerHeight());
          }, 'chatbox + error expand');
          await settle();

          const chatShellRect = rect('.compact-shell');
          const chatBoxRect = rect('.compact-chatbox');
          const chatErrorRect = rect('.compact-error-banner');
          const chatRootRect = rect('.compact-root');
          check(chatBoxRect.top >= chatShellRect.bottom - 1, 'Chatbox sits below subtitle shell');
          check(chatErrorRect.top >= chatBoxRect.bottom - 1, 'Error banner sits below chatbox without overlapping');
          check(chatErrorRect.bottom <= chatRootRect.bottom + 1, 'Combined chatbox + error banner stay within window bounds');

          // Expand chatbox details and verify max-height clamping at 720px with large base height
          applySize({ width: 720, height: 600 + composerHeight() + bannerHeight() });
          await settle();
          flushSync(() => document.querySelector('.chatbox-expand-button').click());
          await wait(() => nativeSize.height === 720, 'clamped to COMPACT_WINDOW_MAX_HEIGHT');
          await settle();
          check(nativeSize.height === 720, 'Native window never exceeds COMPACT_WINDOW_MAX_HEIGHT (720px)');
          check(rect('.compact-shell').height >= 156, 'Subtitle card retains minimum readable height when capped at 720px');
          check(rect('.compact-error-banner').bottom <= rect('.compact-root').bottom + 1, 'Error banner does not overflow 720px cap');

          // Close chatbox while error remains -> shrinks to base + error only (not base alone)
          flushSync(() => chat.close());
          await wait(() => !document.querySelector('.compact-chatbox') && nativeSize.height === Math.min(720, controller.height + bannerHeight()), 'closing chatbox preserves error height');
          await settle();
          check(rect('.compact-error-banner').top >= rect('.compact-shell').bottom - 1, 'Error banner stays below shell after chatbox closes');

          // 4. Coordination with overlayOpen (520px fixed panel)
          update({ overlay: true, selectionOpen: true });
          await wait(() => nativeSize.height === 520, 'overlay resizes to 520px');
          await settle();
          const overlayShellRect = rect('.compact-shell');
          const overlayBannerRect = rect('.compact-error-banner');
          const overlayRootRect = rect('.compact-root');
          check(Math.abs(overlayShellRect.height - 160) <= 2, 'Overlay keeps 160px subtitle card');
          check(overlayBannerRect.top >= overlayShellRect.bottom - 1, 'Error banner does not overlap subtitle card during overlay');
          check(overlayBannerRect.bottom <= overlayRootRect.bottom + 1, 'Error banner stays inside 520px overlay window');

          // Close overlay and reset base height to 160
          update({ overlay: false, selectionOpen: false, error: null, startupFailed: false });
          await wait(() => !document.querySelector('.compact-error-banner') && nativeSize.height === controller.height, 'overlay and error closed');
          applySize({ width: 720, height: 160 });
          await wait(() => controller.height === 160, 'reset base height to 160');
          await settle();

          // 5. Locked / click-through mode fallback
          const resizesBeforeLock = resizeCalls;
          flushSync(() => document.querySelector('.compact-lock-toggle').click());
          await wait(() => controller.locked === true, 'entered locked mode');
          await settle();

          update({ error: 'Locked click-through error: provider quota exceeded while subtitles are locked.' });
          await wait(() => Boolean(document.querySelector('.compact-error-banner')), 'locked error rendered');
          await settle();

          check(nativeSize.height === 160, 'Locked mode does not resize native window');
          check(resizeCalls === resizesBeforeLock && lockedResizeAttempts === 0, 'Locked mode skips resize_compact_window');
          const lockedShellRect = rect('.compact-shell');
          const lockedBannerRect = rect('.compact-error-banner');
          const lockedRootRect = rect('.compact-root');
          const lockedBannerStyle = getComputedStyle(document.querySelector('.compact-error-banner'));
          const lockedActionsStyle = getComputedStyle(document.querySelector('.compact-error-banner .error-banner-actions'));
          check(lockedBannerStyle.pointerEvents === 'none', 'Locked error banner keeps click-through pointer-events: none');
          check(lockedActionsStyle.display === 'none', 'Locked error banner hides non-clickable action buttons');
          check(document.querySelector('.compact-error-banner .error-banner-suppress').getBoundingClientRect().width === 0, 'Locked error banner hides suppress-for-session button');
          check(lockedBannerRect.top >= lockedShellRect.bottom - 1, 'Locked error banner flows below subtitle shell without overlapping');
          check(lockedBannerRect.bottom <= lockedRootRect.bottom + 1, 'Locked error banner stays inside fixed 160px window');
          check(lockedShellRect.height >= 100, 'Locked subtitle shell retains readable height');

          // Unlocking while error is still visible dynamically expands the window to full unlocked layout
          await emit('compact-lock-changed', { locked: false });
          lockedNative = false;
          await wait(() => controller.locked === false && bannerHeight() > 0 && nativeSize.height === 160 + bannerHeight(), 'unlocking expands window for error');
          await settle();
          check(getComputedStyle(document.querySelector('.compact-error-banner .error-banner-actions')).display !== 'none', 'Unlocking restores error action buttons');
          check(document.querySelector('.compact-error-banner .error-banner-suppress').getBoundingClientRect().width > 0, 'Unlocking restores suppress-for-session button');
          check(rect('.compact-shell').height >= 156, 'Unlocking restores full subtitle shell height');

          document.getElementById('result').textContent = 'PASS';
        } catch (error) {
          document.getElementById('result').textContent = 'FAIL: ' + (error?.stack || error?.message || String(error))
            + '\nState: ' + JSON.stringify({ nativeSize, base: controller?.height, locked: controller?.locked, banner: bannerHeight(), composer: composerHeight(), resizeCalls, lockedResizeAttempts });
        }
      `,
    },
    bundle: true,
    write: false,
    outfile: "compact-error-banner.js",
    format: "esm",
    platform: "browser",
    jsx: "automatic",
    loader: { ".png": "dataurl" },
    define: { "import.meta.env.VITE_VRCS_SESSION_TOKEN": '""' },
  });

  const directory = mkdtempSync(join(tmpdir(), "vrcs-compact-error-banner-"));
  try {
    const html = join(directory, "test.html");
    const javascript = bundle.outputFiles.find((file) => file.path.endsWith(".js")).text;
    const stylesheet = bundle.outputFiles.find((file) => file.path.endsWith(".css"))?.text ?? "";
    writeFileSync(
      html,
      '<!doctype html><meta charset="utf-8"><style>'
      + stylesheet
      + 'body{margin:0;padding:16px;background:#eef2f7}.compact-root,.compact-root.compact-root-locked:not(.compact-root-overlay){width:var(--test-width,720px);height:var(--test-height,160px)}.compact-root:is(.compact-root-chatbox,.compact-root-error){height:auto;max-height:var(--test-height,160px)}</style>'
      + '<div id="root"></div><pre id="result" hidden>PENDING</pre>'
      + '<script>globalThis.isTauri=true;window.addEventListener("error",e=>document.getElementById("result").textContent="FAIL: "+e.message);window.addEventListener("unhandledrejection",e=>document.getElementById("result").textContent="FAIL: "+e.reason);</script>'
      + '<script type="module">' + javascript.replace(/<\/script/gi, "<\\/script") + "</script>",
    );
    const result = await runBrowserFixture(html, directory, process.env.VRCS_CAPTURE_SCREENSHOTS === "1");
    assert.equal(result, "PASS");
  } finally {
    try {
      rmSync(directory, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
    } catch {
      /* Ignore transient headless Chrome profile lock during temp dir cleanup. */
    }
  }
});

async function runBrowserFixture(html, directory, captureScreenshots) {
  const child = spawn(browser, [
    "--headless=new",
    "--remote-debugging-port=0",
    "--disable-gpu",
    "--no-first-run",
    "--no-sandbox",
    "--disable-background-networking",
    "--disable-extensions",
    "--window-size=800,820",
    "--force-device-scale-factor=1",
    "--user-data-dir=" + join(directory, "profile"),
    pathToFileURL(html).href,
  ], { windowsHide: true, timeout: 50000 });

  let socket;
  const pending = new Map();
  try {
    const endpoint = await new Promise((resolve, reject) => {
      let stderr = "";
      child.once("error", reject);
      child.once("exit", (code) => reject(new Error("Browser exited: " + code + " " + stderr)));
      child.stderr.on("data", (chunk) => {
        stderr += chunk;
        const match = stderr.match(/DevTools listening on (ws:\/\/[^\s]+)/);
        if (match) resolve(match[1]);
      });
    });
    socket = new WebSocket(endpoint);
    await new Promise((resolve, reject) => {
      socket.onopen = resolve;
      socket.onerror = reject;
    });
    let id = 0;
    const send = (method, params = {}, sessionId) => new Promise((resolve, reject) => {
      const requestId = ++id;
      pending.set(requestId, { resolve, reject });
      socket.send(JSON.stringify({ id: requestId, method, params, ...(sessionId ? { sessionId } : {}) }));
    });
    socket.onmessage = (event) => {
      const message = JSON.parse(event.data);
      const item = pending.get(message.id);
      if (!item) return;
      pending.delete(message.id);
      if (message.error) item.reject(new Error(message.error.message));
      else item.resolve(message.result);
    };
    const { targetInfos } = await send("Target.getTargets");
    const page = targetInfos.find((info) => info.type === "page");
    const { sessionId } = await send("Target.attachToTarget", { targetId: page.targetId, flatten: true });
    const evaluate = async (expression) => {
      const { result, exceptionDetails } = await send("Runtime.evaluate", {
        expression,
        awaitPromise: true,
        returnByValue: true,
      }, sessionId);
      if (exceptionDetails) throw new Error(exceptionDetails.text || "Evaluate failed");
      return result?.value;
    };

    const deadline = Date.now() + 40000;
    let status = "PENDING";
    while (status === "PENDING" && Date.now() < deadline) {
      status = await evaluate('document.getElementById("result")?.textContent ?? "PENDING"');
      if (status === "PENDING") await new Promise((resolve) => setTimeout(resolve, 100));
    }

    if (status === "PASS" && captureScreenshots) {
      const shots = [
        ["short", "window.__compactErrorTest.showShortError()"],
        ["narrow", "window.__compactErrorTest.showNarrowError()"],
        ["long", "window.__compactErrorTest.showLongError()"],
        ["chatbox", "window.__compactErrorTest.openChatboxWithError()"],
        ["locked", "window.__compactErrorTest.showLockedFallback()"],
      ];
      for (const [name, expr] of shots) {
        await evaluate(expr);
        const clip = await evaluate(`(() => {
          const r = document.querySelector('.compact-root').getBoundingClientRect();
          return { x: Math.max(0, r.left - 12), y: Math.max(0, r.top - 12), width: r.width + 24, height: r.height + 24, scale: 1 };
        })()`);
        const capture = await send("Page.captureScreenshot", { format: "png", clip }, sessionId);
        writeFileSync(`/tmp/compact-error-${name}.png`, Buffer.from(capture.data, "base64"));
      }
    }

    return status;
  } finally {
    socket?.close();
    if (child.exitCode === null && !child.killed) {
      const exited = new Promise((resolve) => child.once("exit", resolve));
      child.kill();
      await Promise.race([exited, new Promise((resolve) => setTimeout(resolve, 2000))]);
    }
  }
}
