import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { existsSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { readFile } from "node:fs/promises";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import test from "node:test";
import { build } from "esbuild";

const testDirectory = dirname(fileURLToPath(import.meta.url));
const desktopDir = join(testDirectory, "..");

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

test("live subtitle and translation events isolate renders to active consumers and call upsertSubtitleHistory once", {
  timeout: 45000,
  skip: !browser && "Chrome or Edge is required",
}, async () => {
  const instrumentPlugin = {
    name: "instrument-subtitle-isolation",
    setup(b) {
      b.onResolve({ filter: /\?raw$/ }, (args) => ({
        path: join(args.resolveDir, args.path.replace(/\?raw$/, "")),
        namespace: "raw-file",
      }));
      b.onLoad({ filter: /.*/, namespace: "raw-file" }, async (args) => ({
        contents: await readFile(args.path, "utf8"),
        loader: "text",
      }));
      b.onLoad({ filter: /i18n\/catalog\.ts$/ }, async (args) => {
        let source = await readFile(args.path, "utf8");
        source = source.replace(/import\.meta\.glob\([^)]*\)/g, "({})");
        return { contents: source, loader: "ts" };
      });
      b.onLoad({ filter: /subtitle-stream\.ts$/ }, async (args) => {
        let source = await readFile(args.path, "utf8");
        source = source.replace(
          "export function upsertSubtitleHistory(\n  current: Subtitle[],\n  subtitle: Subtitle,\n): Subtitle[] {",
          "export function upsertSubtitleHistory(\n  current: Subtitle[],\n  subtitle: Subtitle,\n): Subtitle[] {\n  (globalThis as any).__counts.upsert += 1;",
        );
        return { contents: source, loader: "ts" };
      });
      b.onLoad({ filter: /DesktopShell\.tsx$/ }, async (args) => {
        let source = await readFile(args.path, "utf8");
        source = source.replace(
          "export function DesktopShell({",
          "export function DesktopShell(props: any) {\n  (globalThis as any).__counts.desktopShell += 1;\n  return DesktopShellInner(props);\n}\nfunction DesktopShellInner({",
        );
        return { contents: source, loader: "tsx" };
      });
      b.onLoad({ filter: /GlobalSearch\.tsx$/ }, async (args) => {
        let source = await readFile(args.path, "utf8");
        source = source.replace(
          "export function GlobalSearch(",
          "export function GlobalSearch(props: any) {\n  (globalThis as any).__counts.globalSearch += 1;\n  return GlobalSearchInner(props);\n}\nfunction GlobalSearchInner(",
        );
        return { contents: source, loader: "tsx" };
      });
      b.onLoad({ filter: /BottomDock\.tsx$/ }, async (args) => {
        let source = await readFile(args.path, "utf8");
        source = source.replace(
          "export function BottomDock({",
          "export function BottomDock(props: any) {\n  (globalThis as any).__counts.bottomDock += 1;\n  return BottomDockInner(props);\n}\nfunction BottomDockInner({",
        );
        return { contents: source, loader: "tsx" };
      });
      b.onLoad({ filter: /PlayerHistoryControls\.tsx$/ }, async (args) => {
        let source = await readFile(args.path, "utf8");
        source = source.replace(
          "export function PlayerHistoryControls({",
          "export function PlayerHistoryControls(props: any) {\n  (globalThis as any).__counts.playerHistoryControls += 1;\n  return PlayerHistoryControlsInner(props);\n}\nfunction PlayerHistoryControlsInner({",
        );
        return { contents: source, loader: "tsx" };
      });
      b.onLoad({ filter: /CompactEntry\.tsx$/ }, async (args) => {
        let source = await readFile(args.path, "utf8");
        source = source.replace(
          "export function CompactEntry({",
          "export function CompactEntry(props: any) {\n  (globalThis as any).__counts.compactEntry += 1;\n  return CompactEntryInner(props);\n}\nfunction CompactEntryInner({",
        );
        return { contents: source, loader: "tsx" };
      });
      b.onLoad({ filter: /useVrPlayerDisplayBridge\.ts$/ }, async (args) => {
        let source = await readFile(args.path, "utf8");
        source = source.replace(
          "export function useVrPlayerDisplayBridge(epoch: number, workspace: AppWorkspace) {",
          "export function useVrPlayerDisplayBridge(epoch: number, workspace: AppWorkspace) {\n  (globalThis as any).__counts.vrPlayerDisplayBridge += 1;",
        );
        return { contents: source, loader: "ts" };
      });
      b.onLoad({ filter: /SubtitleViews\.tsx$/ }, async (args) => {
        let source = await readFile(args.path, "utf8");
        source = source.replace(
          "const { t } = useTranslation();",
          "(globalThis as any).__counts.liveView += 1;\n  const { t } = useTranslation();",
        );
        return { contents: source, loader: "tsx" };
      });
    },
  };

  const bundle = await build({
    stdin: {
      resolveDir: desktopDir,
      loader: "tsx",
      contents: `
        import React, { useMemo, useState } from 'react';
        import { createRoot } from 'react-dom/client';
        import { flushSync } from 'react-dom';
        import i18next from 'i18next';
        import { initReactI18next } from 'react-i18next';
        import en from './src/i18n/locales/en-US.json';
        import { DesktopShell } from './src/app/DesktopShell';
        import { CompactEntry } from './src/app/CompactEntry';
        import { useConversationHistory } from './src/conversations/useConversationHistory';
        import { useConversationWorkspace } from './src/conversations/useConversationWorkspace';
        import { useVrPlayerDisplayBridge } from './src/vr-controls/useVrPlayerDisplayBridge';
        import { getSubtitleItems, getTranslatingSubtitleIds } from './src/subtitles/subtitle-store';
        import './src/styles.css';
        import './src/styles/app-shell.css';

        (globalThis as any).__counts = {
          app: 0,
          desktopShell: 0,
          globalSearch: 0,
          bottomDock: 0,
          vrDashboardBridge: 0,
          liveView: 0,
          playerHistoryControls: 0,
          compactEntry: 0,
          vrPlayerDisplayBridge: 0,
          upsert: 0,
        };
        const resetCounts = () => {
          for (const key of Object.keys((globalThis as any).__counts)) {
            (globalThis as any).__counts[key] = 0;
          }
        };

        await i18next.use(initReactI18next).init({
          lng: 'en-US',
          resources: { 'en-US': { translation: en.translation } },
        });

        const conversationsList = [
          {
            id: 'conv-live',
            active: true,
            subtitle_count: 2,
            started_at: '2026-10-31T00:00:00Z',
            updated_at: '2026-10-31T00:00:00Z',
            ended_at: null,
            automatic_title: 'VRChat World Session',
            custom_title: null,
            icon: null,
          },
          {
            id: 'conv-past',
            active: false,
            subtitle_count: 1,
            started_at: '2026-10-30T00:00:00Z',
            updated_at: '2026-10-30T00:00:00Z',
            ended_at: '2026-10-30T01:00:00Z',
            automatic_title: 'Past Hangout',
            custom_title: null,
            icon: null,
          },
        ];

        const initialLive = [
          {
            id: 2,
            conversation_id: 'conv-live',
            text: 'Welcome to the rooftop lounge!',
            source: 'speaker',
            speaker: { id: 'player:alice', index: 0, display_name: 'Alice', user_id: 'usr_11111111-1111-1111-1111-111111111111' },
            language: 'en',
            created_at: '2026-10-31T00:00:02Z',
            started_at: null,
            ended_at: null,
            translations: [{ text: '屋上ラウンジへようこそ！', source_language: 'en', target_language: 'ja', provider: 'local', model: null, created_at: '2026-10-31T00:00:02Z' }],
          },
          {
            id: 1,
            conversation_id: 'conv-live',
            text: 'Hey everyone, can you hear me clearly?',
            source: 'microphone',
            speaker: null,
            language: 'en',
            created_at: '2026-10-31T00:00:01Z',
            started_at: null,
            ended_at: null,
            translations: [{ text: 'みんな、はっきり聞こえる？', source_language: 'en', target_language: 'ja', provider: 'local', model: null, created_at: '2026-10-31T00:00:01Z' }],
          },
        ];

        const initialPast = [
          {
            id: 1001,
            conversation_id: 'conv-past',
            text: 'Past conversation line',
            source: 'speaker',
            speaker: null,
            language: 'en',
            created_at: '2026-10-30T00:00:01Z',
            started_at: null,
            ended_at: null,
            translations: [],
          },
        ];

        const originalFetch = window.fetch.bind(window);
        window.fetch = (input) => {
          const url = String(input);
          if (url.includes('/conv-live/subtitles')) {
            return Promise.resolve(new Response(JSON.stringify({ items: initialLive, has_more: false, next_before_id: null })));
          }
          if (url.includes('/conv-past/subtitles')) {
            return Promise.resolve(new Response(JSON.stringify({ items: initialPast, has_more: false, next_before_id: null })));
          }
          if (url.includes('/api/conversations')) {
            return Promise.resolve(new Response(JSON.stringify({ conversations: conversationsList })));
          }
          return Promise.resolve(new Response('{}'));
        };

        const noop = () => {};
        let historyApi: any = null;
        let setPageApi: any = null;
        let setCompactApi: any = null;
        let setVrDisplayApi: any = null;

        function MockVrDashboardBridge() {
          (globalThis as any).__counts.vrDashboardBridge += 1;
          return null;
        }

        function VrPlayerDisplayHost({ epoch, workspace }: { epoch: number; workspace: any }) {
          useVrPlayerDisplayBridge(epoch, workspace);
          return null;
        }

        function AppHarness() {
          (globalThis as any).__counts.app += 1;
          const [page, setPage] = useState<'live' | 'learning' | 'settings'>('live');
          const [compactActive, setCompactActive] = useState(false);
          const [vrDisplayActive, setVrDisplayActive] = useState(false);
          setPageApi = setPage;
          setCompactApi = setCompactActive;
          setVrDisplayApi = setVrDisplayActive;

          const history = useConversationHistory({
            coreConfigured: true,
            reportError: noop,
            clearErrorFrom: noop,
          });
          historyApi = history;

          const conversations = useConversationWorkspace({
            coreReady: true,
            openedConversationId: history.openedConversationId,
            openConversation: history.openConversation,
            openConversationAt: history.openConversationAt,
            hasOlderSubtitles: history.hasOlderSubtitles,
            reportError: noop,
            clearErrorFrom: noop,
          });

          const selectedLoading = Boolean(
            history.loadingConversationSubtitles
            || (conversations.selectedConversationId !== null && conversations.selectedConversationId !== history.openedConversationId),
          );

          const workspace: any = useMemo(() => ({
            conversations: { ...conversations, selectedLoading },
            locale: 'en-US',
            runtime: { ready: true, connection: 'connected', health: { capture_requested: true }, capabilities: {}, reportError: noop },
            capture: { playerAudioStart: {}, pending: false, available: true, networkCaptureVisible: false, networkPending: false, networkAvailable: false, toggleCapture: noop, toggleNetworkCapture: noop },
            compact: {
              compact: compactActive,
              height: 220,
              fontSize: 'medium',
              transparentBackground: false,
              backgroundOpacity: 85,
              locked: false,
              alwaysOnTop: true,
              alwaysOnTopAvailable: true,
              displayMode: 'player',
              selectionPanelOpen: false,
              overlayOpen: false,
              enterCompact: noop,
              exitCompact: async () => true,
              closeWindow: noop,
              startCompactResize: noop,
              resizeCompactWindow: async () => {},
              toggleCompactBackground: noop,
              setBackgroundOpacity: noop,
              setFontSize: noop,
              toggleLock: noop,
              toggleAlwaysOnTop: noop,
              toggleDisplayMode: noop,
              ensureCaptionHeight: noop,
            },
            settings: {
              value: {
                asr: { active_profile_id: 'local', backend: 'local' },
                translation: { mode: 'auto', speaker_targets: [], microphone_targets: [] },
                features: { learning: true, anki: false, vr_overlay: true },
                audio: { output: { mode: 'system' } },
                osc: { enabled: false },
                vrchat_chatbox: { enabled: false },
                anki: { enabled: false },
                vision: { enabled: false, desktop_enabled: false },
                vr_overlay: { enabled: vrDisplayActive },
              },
              getCurrent: () => null,
              getOptimistic: () => null,
              update: async () => {},
            },
            subtitles: {
              openedConversationId: history.openedConversationId,
              targetViewKey: history.targetViewKey,
              committedViewKey: history.committedViewKey,
              loadingConversation: history.loadingConversationSubtitles,
              loadingOlder: history.loadingOlderSubtitles,
              focusedSubtitleId: history.focusedSubtitleId,
              loadOlder: history.loadOlderSubtitles,
              openConversation: history.openConversation,
            },
            learning: {
              workspace: {
                items: [],
                loading: false,
                selectedId: null,
                statusFilter: 'all',
                setStatusFilter: noop,
                setSelectedId: noop,
                collectSubtitle: async () => {},
              },
              actions: {},
            },
            selection: { target: null, clear: noop, selectText: async () => {} },
            providers: { catalog: { profiles: [], providerDefinitions: [] }, translationLanguageCodes: ['ja'], allowCustomTranslationLanguage: true },
            chatbox: { open: false, draft: {}, preferredTarget: 'ja', preview: {}, busy: null, feedback: null, translationStale: false, setDraft: noop, translate: noop, send: noop, show: noop, close: noop },
            integrations: { updater: { downloadedBytes: 0, totalBytes: null, noticeVisible: false, hasUnreadUpdate: false } },
            dictionary: { sources: [] },
            onboarding: {},
            playerDisplay: {
              defaultLanguages: ['en'],
              preferences: { hiddenTracks: [], hiddenSourceLanguages: null },
              hiddenTracks: [],
              hiddenSourceLanguages: [],
              getCurrent: () => ({ hiddenTracks: [], hiddenSourceLanguages: null }),
              update: noop,
            },
          }), [conversations, selectedLoading, history, compactActive, vrDisplayActive]);

          return (
            <>
              <MockVrDashboardBridge />
              {vrDisplayActive && <VrPlayerDisplayHost epoch={1} workspace={workspace} />}
              {!compactActive && (
                <DesktopShell
                  page={page}
                  settingsInitialCategory="system"
                  settingsNavigation={null}
                  setSettingsNavigation={noop}
                  openGlobalSearchRef={{ current: null }}
                  pendingSearchRef={{ current: null }}
                  setPage={setPage}
                  setSettingsInitialCategory={noop}
                  workspace={workspace}
                />
              )}
              {compactActive && (
                <CompactEntry
                  playerDisplay={workspace.playerDisplay}
                  compact={workspace.compact}
                  runtime={workspace.runtime}
                  capture={workspace.capture}
                  settings={workspace.settings}
                  selection={workspace.selection}
                  learning={workspace.learning}
                  chatbox={workspace.chatbox}
                  providers={workspace.providers}
                />
              )}
            </>
          );
        }

        const check = (cond: boolean, msg: string) => { if (!cond) throw new Error(msg); };
        const settle = (ms = 25) => new Promise((r) => setTimeout(r, ms));
        const wait = async (pred: () => boolean, label: string) => {
          for (let i = 0; i < 150; i++) {
            if (pred()) return;
            await settle(15);
          }
          throw new Error('Timed out waiting for: ' + label);
        };

        class TestErrorBoundary extends React.Component<{ children: React.ReactNode }, { err: unknown }> {
          constructor(props: any) { super(props); this.state = { err: null }; }
          static getDerivedStateFromError(err: unknown) { return { err }; }
          componentDidCatch(err: any) {
            void originalFetch('/result', { method: 'POST', body: JSON.stringify({ ok: false, error: 'Render error: ' + (err?.stack ?? err) }) });
          }
          render() { return this.state.err ? null : this.props.children; }
        }

        try {
          const root = createRoot(document.getElementById('root')!);
          flushSync(() => root.render(<TestErrorBoundary><AppHarness /></TestErrorBoundary>));
          await wait(() => document.body.textContent?.includes('Welcome to the rooftop lounge!') ?? false, 'initial live subtitles');
          await settle(200);

          // 1. Live events on Live page: 0 renders on App, DesktopShell, GlobalSearch, BottomDock, VrDashboardBridge, closed PlayerHistoryControls, unmounted CompactEntry & VrPlayerDisplayBridge
          resetCounts();

          flushSync(() => {
            historyApi.receiveSubtitle({
              id: 3,
              conversation_id: 'conv-live',
              text: 'Live subtitle from Bob',
              source: 'speaker',
              speaker: { id: 'player:bob', index: 1, display_name: 'Bob', user_id: 'usr_22222222-2222-2222-2222-222222222222' },
              language: 'en',
              created_at: '2026-10-31T00:00:03Z',
              started_at: null,
              ended_at: null,
              translations: [],
            });
          });
          flushSync(() => historyApi.translationStarted(3));
          check(getTranslatingSubtitleIds().includes(3), 'translationStarted adds ID to store');

          flushSync(() => {
            historyApi.translationCompleted(3, {
              text: 'ボブからのライブ字幕',
              source_language: 'en',
              target_language: 'ja',
              provider: 'local',
              model: null,
              created_at: '2026-10-31T00:00:04Z',
            }, true);
          });
          flushSync(() => {
            historyApi.translationsReplaced(3, [{
              text: 'ボブからの更新字幕',
              source_language: 'en',
              target_language: 'ja',
              provider: 'local',
              model: null,
              created_at: '2026-10-31T00:00:05Z',
            }]);
          });
          flushSync(() => historyApi.translationFailed(3));

          const c1 = { ...(globalThis as any).__counts };
          check(c1.app === 0, 'App must not re-render on live events, got ' + c1.app);
          check(c1.desktopShell === 0, 'DesktopShell must not re-render on live events, got ' + c1.desktopShell);
          check(c1.globalSearch === 0, 'GlobalSearch must not re-render on live events, got ' + c1.globalSearch);
          check(c1.bottomDock === 0, 'BottomDock must not re-render on live events, got ' + c1.bottomDock);
          check(c1.vrDashboardBridge === 0, 'VrDashboardBridge must not re-render on live events, got ' + c1.vrDashboardBridge);
          check(c1.playerHistoryControls === 0, 'Closed PlayerHistoryControls must not re-render, got ' + c1.playerHistoryControls);
          check(c1.compactEntry === 0, 'Unmounted CompactEntry must not re-render, got ' + c1.compactEntry);
          check(c1.vrPlayerDisplayBridge === 0, 'Unmounted VrPlayerDisplayBridge must not re-render, got ' + c1.vrPlayerDisplayBridge);
          check(c1.upsert === 1, 'receiveSubtitle must invoke upsertSubtitleHistory once, got ' + c1.upsert);
          check(c1.liveView > 0, 'LiveView must update on live events');
          check(document.body.textContent?.includes('Live subtitle from Bob') ?? false, 'LiveView renders new subtitle');
          check(document.body.textContent?.includes('ボブからの更新字幕') ?? false, 'LiveView renders replaced translation');

          // Signal screenshot ready while LiveView has rich live subtitles + translations visible
          (globalThis as any).__screenshotReady = true;
          await settle(100);

          // 2. Open PlayerHistoryControls -> subscribes while panelMounted === true, displays Bob, then stops re-rendering when closed
          const trigger = document.querySelector<HTMLButtonElement>('.player-history-trigger')!;
          check(Boolean(trigger), 'PlayerHistoryControls trigger exists');
          flushSync(() => trigger.click());
          await wait(() => Boolean(document.querySelector('.player-history-panel')), 'PlayerHistoryControls panel mounts');
          resetCounts();
          flushSync(() => {
            historyApi.receiveSubtitle({
              id: 4,
              conversation_id: 'conv-live',
              text: 'Subtitle from Carol while panel open',
              source: 'speaker',
              speaker: { id: 'player:carol', index: 2, display_name: 'Carol', user_id: 'usr_33333333-3333-3333-3333-333333333333' },
              language: 'en',
              created_at: '2026-10-31T00:00:06Z',
              started_at: null,
              ended_at: null,
              translations: [],
            });
          });
          check((globalThis as any).__counts.playerHistoryControls > 0, 'Open PlayerHistoryControls receives live subtitle updates');
          check((globalThis as any).__counts.desktopShell === 0, 'DesktopShell still 0 renders while PlayerHistoryControls updates');
          // Close PlayerHistoryControls and wait for unmount
          flushSync(() => trigger.click());
          await wait(() => !document.querySelector('.player-history-panel'), 'PlayerHistoryControls panel unmounts');
          resetCounts();
          flushSync(() => {
            historyApi.receiveSubtitle({
              id: 5,
              conversation_id: 'conv-live',
              text: 'Subtitle after panel closed',
              source: 'speaker',
              speaker: null,
              language: 'en',
              created_at: '2026-10-31T00:00:07Z',
              started_at: null,
              ended_at: null,
              translations: [],
            });
          });
          check((globalThis as any).__counts.playerHistoryControls === 0, 'Closed PlayerHistoryControls stops re-rendering');

          // 3. CompactEntry active -> displays current subtitles and receives updates, then stops when unmounted
          flushSync(() => setCompactApi(true));
          await wait(() => Boolean(document.querySelector('.compact-root')), 'CompactEntry mounts');
          check(document.body.textContent?.includes('Subtitle after panel closed') ?? false, 'CompactEntry displays current subtitles');
          resetCounts();
          flushSync(() => {
            historyApi.receiveSubtitle({
              id: 6,
              conversation_id: 'conv-live',
              text: 'Compact mode live subtitle',
              source: 'speaker',
              speaker: null,
              language: 'en',
              created_at: '2026-10-31T00:00:08Z',
              started_at: null,
              ended_at: null,
              translations: [],
            });
          });
          check((globalThis as any).__counts.compactEntry > 0, 'Active CompactEntry updates on live subtitle');
          check((globalThis as any).__counts.app === 0, 'App stays at 0 renders while CompactEntry updates');
          check(document.body.textContent?.includes('Compact mode live subtitle') ?? false, 'CompactEntry renders live subtitle');
          flushSync(() => setCompactApi(false));
          await wait(() => !document.querySelector('.compact-root'), 'CompactEntry unmounts');

          // 4. LearningWorkspace active -> displays subtitles only while page === 'learning'
          flushSync(() => setPageApi('learning'));
          await wait(() => Boolean(document.querySelector('.learning-workspace')), 'LearningWorkspace mounts');
          resetCounts();
          flushSync(() => {
            historyApi.receiveSubtitle({
              id: 7,
              conversation_id: 'conv-live',
              text: 'Learning page live subtitle',
              source: 'speaker',
              speaker: null,
              language: 'en',
              created_at: '2026-10-31T00:00:09Z',
              started_at: null,
              ended_at: null,
              translations: [],
            });
          });
          check((globalThis as any).__counts.desktopShell === 0, 'DesktopShell stays at 0 renders on learning page subtitle tick');
          check((globalThis as any).__counts.liveView === 0, 'Unmounted LiveView stays at 0 renders while on learning page');
          check(getSubtitleItems()[0]?.id === 7, 'Store has latest subtitle #7');

          // 5. VrPlayerDisplayBridge active/unmounted
          flushSync(() => setVrDisplayApi(true));
          await settle(30);
          resetCounts();
          flushSync(() => setVrDisplayApi(false));
          await settle(30);
          resetCounts();
          flushSync(() => {
            historyApi.receiveSubtitle({
              id: 8,
              conversation_id: 'conv-live',
              text: 'After VR display disabled',
              source: 'speaker',
              speaker: null,
              language: 'en',
              created_at: '2026-10-31T00:00:10Z',
              started_at: null,
              ended_at: null,
              translations: [],
            });
          });
          check((globalThis as any).__counts.vrPlayerDisplayBridge === 0, 'Disabled VrPlayerDisplayBridge stops re-rendering');

          await originalFetch('/result', { method: 'POST', body: JSON.stringify({ ok: true }) });
        } catch (err: any) {
          await originalFetch('/result', { method: 'POST', body: JSON.stringify({ ok: false, error: String(err?.stack ?? err) }) });
        }
      `,
    },
    bundle: true,
    write: false,
    outdir: join(tmpdir(), "vrcs-isolation-out"),
    format: "esm",
    platform: "browser",
    loader: { ".svg": "dataurl", ".png": "dataurl", ".woff2": "dataurl", ".ttf": "dataurl" },
    plugins: [instrumentPlugin],
    define: { "import.meta.env.VITE_VRCS_SESSION_TOKEN": '""' },
  });

  const js = bundle.outputFiles.find((f) => f.path.endsWith(".js"))?.text ?? bundle.outputFiles[0].text;
  const css = bundle.outputFiles.find((f) => f.path.endsWith(".css"))?.text ?? "";

  let resolveResult;
  const resultPromise = new Promise((resolve) => { resolveResult = resolve; });

  const server = createServer((req, res) => {
    if (req.url === "/result" && req.method === "POST") {
      let body = "";
      req.on("data", (chunk) => { body += chunk; });
      req.on("end", () => {
        res.writeHead(200);
        res.end("ok");
        resolveResult(JSON.parse(body));
      });
      return;
    }
    if (req.url === "/app.js") {
      res.writeHead(200, { "content-type": "application/javascript; charset=utf-8" });
      res.end(js);
      return;
    }
    if (req.url === "/app.css") {
      res.writeHead(200, { "content-type": "text/css; charset=utf-8" });
      res.end(css);
      return;
    }
    res.writeHead(200, { "content-type": "text/html; charset=utf-8" });
    res.end(`<!doctype html><html><head><link rel="stylesheet" href="/app.css"><script>
      window.addEventListener('error', (e) => fetch('/result', { method: 'POST', body: JSON.stringify({ ok: false, error: 'window.error: ' + (e.error?.stack || e.message) }) }));
      window.addEventListener('unhandledrejection', (e) => fetch('/result', { method: 'POST', body: JSON.stringify({ ok: false, error: 'unhandledrejection: ' + (e.reason?.stack || e.reason) }) }));
    </script></head><body><div id="root"></div><script type="module" src="/app.js"></script></body></html>`);
  });

  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  const { port } = server.address();
  const profileDir = mkdtempSync(join(tmpdir(), "vrcs-isolation-profile-"));
  let proc;

  try {
    const args = [
      "--headless=new",
      "--no-sandbox",
      "--disable-gpu",
      `--user-data-dir=${profileDir}`,
      "--window-size=1280,800",
      "--remote-debugging-port=0",
      `http://127.0.0.1:${port}/`,
    ];
    proc = spawn(browser, args, { stdio: ["ignore", "ignore", "pipe"] });
    let stderr = "";
    let wsUrl = null;
    proc.stderr.on("data", (chunk) => {
      const text = chunk.toString();
      stderr += text;
      const m = text.match(/DevTools listening on (ws:\/\/[^\s]+)/);
      if (m && !wsUrl) wsUrl = m[1];
    });

    const screenshotPath = process.env.SCREENSHOT_PATH;
    let screenshotTaken = false;
    if (screenshotPath) {
      // Wait for DevTools websocket and take screenshot when __screenshotReady is true
      const captureLoop = (async () => {
        for (let i = 0; i < 100 && !wsUrl; i++) await new Promise((r) => setTimeout(r, 30));
        if (!wsUrl) return;
        const ws = new WebSocket(wsUrl);
        await new Promise((resolve, reject) => {
          ws.addEventListener("open", resolve, { once: true });
          ws.addEventListener("error", reject, { once: true });
        });
        let seq = 0;
        const pending = new Map();
        ws.addEventListener("message", (event) => {
          const msg = JSON.parse(event.data);
          if (msg.id && pending.has(msg.id)) {
            const { resolve, reject } = pending.get(msg.id);
            pending.delete(msg.id);
            if (msg.error) reject(new Error(msg.error.message));
            else resolve(msg.result);
          }
        });
        const send = (method, params = {}, sessionId) => new Promise((resolve, reject) => {
          const id = ++seq;
          pending.set(id, { resolve, reject });
          ws.send(JSON.stringify({ id, method, params, sessionId }));
        });
        const { targetInfos } = await send("Target.getTargets");
        const page = targetInfos.find((t) => t.type === "page");
        if (page) {
          const { sessionId } = await send("Target.attachToTarget", { targetId: page.targetId, flatten: true });
          for (let i = 0; i < 100; i++) {
            const evalRes = await send("Runtime.evaluate", { expression: "Boolean(globalThis.__screenshotReady)", returnByValue: true }, sessionId);
            if (evalRes.result?.value) {
              const shot = await send("Page.captureScreenshot", { format: "png" }, sessionId);
              writeFileSync(screenshotPath, Buffer.from(shot.data, "base64"));
              screenshotTaken = true;
              break;
            }
            await new Promise((r) => setTimeout(r, 25));
          }
        }
        ws.close();
      })().catch(() => undefined);
      await Promise.race([captureLoop, resultPromise]);
    }

    let timeoutId;
    const timeoutPromise = new Promise((_, reject) => {
      timeoutId = setTimeout(() => reject(new Error("Timed out waiting for isolation test. stderr: " + stderr)), 30000);
    });
    const result = await Promise.race([resultPromise, timeoutPromise]);
    clearTimeout(timeoutId);

    assert.equal(result.ok, true, result.error);
    if (screenshotPath) {
      assert.equal(screenshotTaken, true, "Expected screenshot to be captured");
    }
  } finally {
    if (proc) {
      proc.kill();
      await new Promise((resolve) => proc.once("close", resolve));
    }
    server.close();
    try { rmSync(profileDir, { recursive: true, force: true }); } catch {}
  }
});
