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

test("workspace external stores isolate conversation, chatbox, and learning updates from root shell and VR bridges", {
  timeout: 45000,
  skip: !browser && "Chrome or Edge is required",
}, async () => {
  const instrumentPlugin = {
    name: "instrument-workspace-isolation",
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
      b.onLoad({ filter: /useCoreEventStream\.ts$/ }, async (args) => {
        let source = await readFile(args.path, "utf8");
        source = source.replace(
          "export function getLatestCatalogEventSequence(): number {",
          "(globalThis as any).__emitCatalogEvent = (event: ConversationCatalogEvent) => {\n  latestCatalogEventSequence += 1;\n  for (const listener of catalogEventListeners) listener(event);\n};\nexport function getLatestCatalogEventSequence(): number {",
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
      b.onLoad({ filter: /WindowChrome\.tsx$/ }, async (args) => {
        let source = await readFile(args.path, "utf8");
        source = source.replace(
          "export function WindowChrome({ center }: { center?: ReactNode }) {",
          "export function WindowChrome({ center }: { center?: ReactNode }) {\n  (globalThis as any).__counts.windowChrome += 1;",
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
      b.onLoad({ filter: /ChatboxComposer\.tsx$/ }, async (args) => {
        let source = await readFile(args.path, "utf8");
        source = source.replace(
          "export function ChatboxComposer({",
          "export function ChatboxComposer(props: any) {\n  (globalThis as any).__counts.chatboxComposer += 1;\n  return ChatboxComposerInner(props);\n}\nfunction ChatboxComposerInner({",
        );
        return { contents: source, loader: "tsx" };
      });
      b.onLoad({ filter: /SubtitleAnalysisPopover\.tsx$/ }, async (args) => {
        let source = await readFile(args.path, "utf8");
        source = source.replace(
          "export function SubtitleAnalysisPopover({",
          "export function SubtitleAnalysisPopover(props: any) {\n  (globalThis as any).__counts.subtitleAnalysisPopover += 1;\n  return SubtitleAnalysisPopoverInner(props);\n}\nfunction SubtitleAnalysisPopoverInner({",
        );
        return { contents: source, loader: "tsx" };
      });
      b.onLoad({ filter: /LearningItemDetail\.tsx$/ }, async (args) => {
        let source = await readFile(args.path, "utf8");
        source = source.replace(
          "export function LearningItemDetail({",
          "export function LearningItemDetail(props: any) {\n  (globalThis as any).__counts.learningItemDetail += 1;\n  return LearningItemDetailInner(props);\n}\nfunction LearningItemDetailInner({",
        );
        return { contents: source, loader: "tsx" };
      });
      b.onLoad({ filter: /LearningCardEditor\.tsx$/ }, async (args) => {
        let source = await readFile(args.path, "utf8");
        source = source.replace(
          "export function LearningCardEditor({",
          "export function LearningCardEditor(props: any) {\n  (globalThis as any).__counts.learningCardEditor += 1;\n  return LearningCardEditorInner(props);\n}\nfunction LearningCardEditorInner({",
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
        import { useChatboxWorkspace } from './src/chatbox/useChatboxWorkspace';
        import { useLearningWorkspace } from './src/learning/hooks/useLearningWorkspace';
        import {
          setStreamingLearningAnalysis,
          updateStreamingLearningAnalysisStage,
          updateStreamingLearningAnalysisPartial,
          clearStreamingLearningAnalysis,
          resetLearningStore,
        } from './src/learning/learning-store-core';
        import { useVrPlayerDisplayBridge } from './src/vr-controls/useVrPlayerDisplayBridge';
        import './src/styles.css';
        import './src/styles/app-shell.css';

        (globalThis as any).__counts = {
          app: 0,
          desktopShell: 0,
          windowChrome: 0,
          bottomDock: 0,
          compactEntry: 0,
          vrDashboardBridge: 0,
          vrPlayerDisplayBridge: 0,
          chatboxComposer: 0,
          subtitleAnalysisPopover: 0,
          learningItemDetail: 0,
          learningCardEditor: 0,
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
            automatic_title: 'Rooftop Lounge',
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

        const learningItem = {
          id: 42,
          kind: 'sentence',
          status: 'collected',
          source_text: 'Welcome to the rooftop lounge!',
          working_text: 'Welcome to the rooftop lounge!',
          selected_text: null,
          source_translation: '屋上ラウンジへようこそ！',
          source_language: 'en',
          translation_language: 'ja',
          conversation_id: 'conv-live',
          subtitle_id: 2,
          dictionary_entries: [],
          analysis: null,
          analysis_stale: false,
          draft: {
            card_type: 'sentence',
            term: 'Welcome to the rooftop lounge!',
            definition: '屋上ラウンジへようこそ！',
            context: 'Welcome to the rooftop lounge!',
            reading: '',
            language: 'en',
            dictionary: '',
          },
          draft_stale: false,
          anki_note_id: null,
          anki_sync_pending: false,
          created_at: '2026-10-31T00:00:02Z',
          updated_at: '2026-10-31T00:00:02Z',
        };

        const learningItemSummary = {
          id: 42,
          kind: 'sentence',
          status: 'collected',
          source_text: learningItem.source_text,
          working_text: learningItem.working_text,
          selected_text: null,
          source_translation: learningItem.source_translation,
          source_language: 'en',
          analysis_summary: null,
          has_draft: true,
          anki_note_id: null,
          created_at: learningItem.created_at,
          updated_at: learningItem.updated_at,
        };

        let previewRequests = 0;
        const originalFetch = window.fetch.bind(window);
        window.fetch = async (input, init) => {
          const url = String(input);
          if (url.includes('/conv-live/subtitles')) {
            return new Response(JSON.stringify({ items: initialLive, has_more: false, next_before_id: null }));
          }
          if (url.includes('/api/conversations')) {
            return new Response(JSON.stringify({ conversations: conversationsList }));
          }
          if (url.includes('/api/chatbox/preview')) {
            previewRequests += 1;
            const body = JSON.parse(String(init?.body ?? '{}'));
            const previewText = 'REMOTE PREVIEW: ' + (body.original ?? '');
            return new Response(JSON.stringify({
              text: previewText,
              char_count: [...previewText].length,
              limit: 144,
              over_limit: false,
              truncated: false,
              sendable: true,
            }));
          }
          if (url.includes('/api/learning/capture-keys')) {
            return new Response(JSON.stringify({ keys: [] }));
          }
          if (url.includes('/api/learning/items/42')) {
            return new Response(JSON.stringify(learningItem));
          }
          if (url.includes('/api/learning/items')) {
            return new Response(JSON.stringify([learningItemSummary]));
          }
          return new Response('{}');
        };

        const noop = () => {};
        const asyncNoop = async () => {};
        const stableSettings = {
          asr: { active_profile_id: 'local', backend: 'local' },
          translation: { mode: 'auto', speaker_targets: ['ja'], microphone_targets: ['ja'] },
          features: { learning: true, anki: false, vr_overlay: true },
          audio: { output: { mode: 'system' } },
          osc: {
            enabled: true,
            message_format: 'original_newline_translation',
            custom_format: null,
            overflow_policy: 'split',
          },
          unitext: { enabled: false },
          vrchat_chatbox: { enabled: false },
          anki: { enabled: false },
          vision: { enabled: false, desktop_enabled: false },
          vr_overlay: { enabled: true },
          learning: {
            profile_id: 'openai-1',
            model: 'gpt-4.1-mini',
            explanation_language: 'ja',
            default_speaking_language: 'en',
            explanation_level: 'beginner',
          },
        };

        let conversationsApi: any = null;
        let chatboxApi: any = null;
        let learningApi: any = null;
        let setPageApi: any = null;
        let setCompactApi: any = null;
        let setQuickAnalysesApi: any = null;
        let setOpenQuickAnalysisKeyApi: any = null;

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
          const [quickAnalyses, setQuickAnalyses] = useState<Record<string, any>>({});
          const [openQuickAnalysisKey, setOpenQuickAnalysisKey] = useState<string | null>(null);
          setPageApi = setPage;
          setCompactApi = setCompactActive;
          setQuickAnalysesApi = setQuickAnalyses;
          setOpenQuickAnalysisKeyApi = setOpenQuickAnalysisKey;

          const history = useConversationHistory({
            coreConfigured: true,
            reportError: noop,
            clearErrorFrom: noop,
          });

          const conversations = useConversationWorkspace({
            coreReady: true,
            openedConversationId: history.openedConversationId,
            openConversation: history.openConversation,
            openConversationAt: history.openConversationAt,
            hasOlderSubtitles: history.hasOlderSubtitles,
            reportError: noop,
            clearErrorFrom: noop,
          });
          conversationsApi = conversations;

          const chatbox = useChatboxWorkspace({
            available: true,
            settings: stableSettings as any,
            roomScopeId: conversations.activeConversationId,
          });
          chatboxApi = chatbox;

          const learningWorkspace = useLearningWorkspace(page === 'learning', true, stableSettings as any);
          learningApi = learningWorkspace;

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
              resizeCompactWindow: asyncNoop,
              toggleCompactBackground: noop,
              setBackgroundOpacity: noop,
              setFontSize: noop,
              toggleLock: noop,
              toggleAlwaysOnTop: noop,
              toggleDisplayMode: noop,
              ensureCaptionHeight: noop,
            },
            settings: {
              value: stableSettings,
              getCurrent: () => stableSettings,
              getOptimistic: () => stableSettings,
              update: asyncNoop,
              refresh: asyncNoop,
              save: asyncNoop,
              testOsc: asyncNoop,
              setInterfaceScale: noop,
              interfaceScale: 1,
              devices: { items: [], ready: true, error: null, refresh: asyncNoop },
              asr: { refresh: asyncNoop },
            },
            providers: {
              catalog: { profiles: [], providerDefinitions: [] },
              translationLanguageCodes: ['en', 'ja', 'zh-CN'],
              allowCustomTranslationLanguage: false,
            },
            chatbox,
            subtitles: {
              openedConversationId: history.openedConversationId,
              focusedSubtitleId: history.focusedSubtitleId,
              targetViewKey: history.targetViewKey,
              committedViewKey: history.committedViewKey,
              loadingOlder: history.loadingOlder,
              openConversation: history.openConversation,
              loadOlder: history.loadOlder,
              translationHandler: undefined,
            },
            learning: {
              workspace: learningWorkspace,
              actions: {
                quickAnalyses,
                openQuickAnalysisKey,
                openSubtitleLearning: asyncNoop,
                analyzeSubtitleSentence: asyncNoop,
                collectSubtitleSelection: asyncNoop,
                openSubtitleSelectionLearning: asyncNoop,
                analyzeSubtitleSelection: asyncNoop,
                reanalyzeQuickAnalysis: asyncNoop,
                cancelQuickAnalysis: noop,
                openQuickAnalysis: noop,
                closeQuickAnalysis: noop,
                dismissQuickAnalysis: noop,
                openLearningItem: noop,
                isSubtitleLearningBusy: () => false,
                isSubtitleLearningCaptured: () => false,
                isSubtitleSelectionLearningBusy: () => false,
                isSubtitleSelectionLearningCaptured: () => false,
              },
            },
            selection: { target: null, clear: noop, selectText: asyncNoop },
            integrations: { updater: { noticeVisible: false, detailsOpen: false, hasUnreadUpdate: false, update: null } },
            dictionary: { sources: [], importFile: asyncNoop, deleteById: asyncNoop },
            onboarding: { status: 'pending' },
            playerDisplay: { defaultLanguages: [], preferences: { hiddenTracks: [], hiddenSourceLanguages: [] }, hiddenTracks: [], hiddenSourceLanguages: [], update: noop },
          }), [chatbox, compactActive, conversations, history, learningWorkspace, openQuickAnalysisKey, quickAnalyses, selectedLoading]);

          const openGlobalSearchRef = useMemo(() => ({ current: null }), []);
          const pendingSearchRef = useMemo(() => ({ current: null }), []);

          return (
            <>
              <MockVrDashboardBridge />
              <VrPlayerDisplayHost epoch={1} workspace={workspace} />
              {compactActive ? (
                <CompactEntry
                  compact={workspace.compact}
                  runtime={workspace.runtime}
                  capture={workspace.capture}
                  settings={workspace.settings}
                  selection={workspace.selection}
                  learning={workspace.learning}
                  playerDisplay={workspace.playerDisplay}
                  chatbox={workspace.chatbox}
                  providers={workspace.providers}
                />
              ) : (
                <DesktopShell
                  page={page}
                  settingsInitialCategory="system"
                  settingsNavigation={null}
                  setSettingsNavigation={noop}
                  openGlobalSearchRef={openGlobalSearchRef}
                  pendingSearchRef={pendingSearchRef}
                  setPage={setPage}
                  setSettingsInitialCategory={noop}
                  workspace={workspace}
                />
              )}
            </>
          );
        }

        const check = (cond: boolean, msg: string) => { if (!cond) throw new Error(msg); };
        const settle = (ms = 25) => new Promise((r) => setTimeout(r, ms));
        const wait = async (pred: () => boolean, label: string) => {
          for (let i = 0; i < 200; i++) {
            if (pred()) return;
            await settle(15);
          }
          throw new Error('Timed out waiting for: ' + label);
        };
        const setTextareaValue = (textarea: HTMLTextAreaElement, value: string) => {
          const setter = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')!.set!;
          setter.call(textarea, value);
          textarea.dispatchEvent(new Event('input', { bubbles: true }));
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
          await wait(() => document.body.textContent?.includes('Rooftop Lounge') ?? false, 'initial conversation sidebar');
          await settle(150);

          // 1. Steady-state conversation_updated events: 0 renders on App, DesktopShell, WindowChrome, BottomDock, VR bridges
          resetCounts();
          flushSync(() => {
            (globalThis as any).__emitCatalogEvent({
              type: 'conversation_updated',
              conversation: {
                id: 'conv-live',
                active: true,
                subtitle_count: 5,
                started_at: '2026-10-31T00:00:00Z',
                updated_at: '2026-10-31T00:05:00Z',
                ended_at: null,
                automatic_title: 'Rooftop Lounge · Updated',
                custom_title: null,
                icon: null,
              },
            });
          });
          await wait(() => document.body.textContent?.includes('Rooftop Lounge · Updated') ?? false, 'updated conversation title in sidebar');
          const c1 = { ...(globalThis as any).__counts };
          check(c1.app === 0, 'App must not re-render on conversation_updated, got ' + c1.app);
          check(c1.desktopShell === 0, 'DesktopShell must not re-render on conversation_updated, got ' + c1.desktopShell);
          check(c1.windowChrome === 0, 'WindowChrome must not re-render on conversation_updated, got ' + c1.windowChrome);
          check(c1.bottomDock === 0, 'BottomDock must not re-render on conversation_updated, got ' + c1.bottomDock);
          check(c1.vrDashboardBridge === 0, 'VrDashboardBridge must not re-render on conversation_updated, got ' + c1.vrDashboardBridge);
          check(c1.vrPlayerDisplayBridge === 0, 'VrPlayerDisplayBridge must not re-render on conversation_updated, got ' + c1.vrPlayerDisplayBridge);

          // 2. Chatbox typing + 180ms preview in Desktop mode -> 0 root/shell/VR re-renders
          flushSync(() => chatboxApi.show());
          await wait(() => Boolean(document.querySelector('#chatbox-original-input')), 'desktop chatbox mounts');
          const expandBtn = document.querySelector<HTMLButtonElement>('.chatbox-expand-button');
          if (expandBtn) flushSync(() => expandBtn.click());
          const originalModeBtn = Array.from(document.querySelectorAll<HTMLButtonElement>('.chatbox-segmented button'))
            .find((btn) => btn.textContent?.trim() === en.translation.chatbox.modes.original);
          if (originalModeBtn) flushSync(() => originalModeBtn.click());
          await settle(50);

          resetCounts();
          const desktopInput = document.querySelector<HTMLTextAreaElement>('#chatbox-original-input')!;
          flushSync(() => setTextareaValue(desktopInput, 'Hello from desktop chatbox'));
          await wait(() => document.body.textContent?.includes('REMOTE PREVIEW: Hello from desktop chatbox') ?? false, 'desktop 180ms remote preview');
          const c2 = { ...(globalThis as any).__counts };
          check(c2.chatboxComposer > 0, 'Desktop ChatboxComposer must update on typing + preview');
          check(c2.app === 0, 'App must not re-render on desktop chatbox typing/preview, got ' + c2.app);
          check(c2.desktopShell === 0, 'DesktopShell must not re-render on desktop chatbox typing/preview, got ' + c2.desktopShell);
          check(c2.windowChrome === 0, 'WindowChrome must not re-render on desktop chatbox typing/preview, got ' + c2.windowChrome);
          check(c2.bottomDock === 0, 'BottomDock must not re-render on desktop chatbox typing/preview, got ' + c2.bottomDock);
          check(c2.vrDashboardBridge === 0, 'VrDashboardBridge must not re-render on desktop chatbox typing/preview, got ' + c2.vrDashboardBridge);
          check(c2.vrPlayerDisplayBridge === 0, 'VrPlayerDisplayBridge must not re-render on desktop chatbox typing/preview, got ' + c2.vrPlayerDisplayBridge);

          // 3. Learning streaming in LiveView SubtitleAnalysisPopover -> 0 root/shell/VR re-renders
          const quickKey = 'subtitle:2';
          flushSync(() => {
            setQuickAnalysesApi({
              [quickKey]: {
                key: quickKey,
                itemId: 42,
                anchorSubtitleId: 2,
                taskType: 'sentence_analysis',
                status: 'analyzing',
              },
            });
            setOpenQuickAnalysisKeyApi(quickKey);
          });
          await wait(() => Boolean(document.querySelector('.subtitle-analysis-popover')), 'quick analysis popover mounts');
          await settle(50);

          resetCounts();
          flushSync(() => {
            setStreamingLearningAnalysis(42, { stage: 'generating', partial: {} });
            updateStreamingLearningAnalysisPartial(42, {
              summary: 'Streaming explanation for rooftop lounge greeting',
            });
            updateStreamingLearningAnalysisStage(42, 'repairing');
          });
          await wait(
            () => document.querySelector('.subtitle-analysis-popover')?.textContent?.includes('Streaming explanation for rooftop lounge greeting') ?? false,
            'streaming partial rendered in SubtitleAnalysisPopover',
          );
          const c3 = { ...(globalThis as any).__counts };
          check(c3.subtitleAnalysisPopover > 0, 'SubtitleAnalysisPopover must update on streaming callbacks');
          check(c3.app === 0, 'App must not re-render on LiveView streaming analysis, got ' + c3.app);
          check(c3.desktopShell === 0, 'DesktopShell must not re-render on LiveView streaming analysis, got ' + c3.desktopShell);
          check(c3.windowChrome === 0, 'WindowChrome must not re-render on LiveView streaming analysis, got ' + c3.windowChrome);
          check(c3.bottomDock === 0, 'BottomDock must not re-render on LiveView streaming analysis, got ' + c3.bottomDock);
          check(c3.vrDashboardBridge === 0, 'VrDashboardBridge must not re-render on LiveView streaming analysis, got ' + c3.vrDashboardBridge);
          check(c3.vrPlayerDisplayBridge === 0, 'VrPlayerDisplayBridge must not re-render on LiveView streaming analysis, got ' + c3.vrPlayerDisplayBridge);

          // Signal screenshot ready while DesktopShell shows updated sidebar, expanded chatbox with remote preview, and streaming quick analysis popover
          (globalThis as any).__screenshotReady = true;
          if (${JSON.stringify(Boolean(process.env.SCREENSHOT_PATH))}) {
            await wait(() => Boolean((globalThis as any).__screenshotTaken), 'screenshot capture');
          } else {
            await settle(50);
          }

          // Close quick analysis popover before compact toggle
          flushSync(() => {
            setOpenQuickAnalysisKeyApi(null);
            clearStreamingLearningAnalysis(42);
          });

          // 4. Compact toggle preserves chatbox draft + typing/preview in CompactEntry causes 0 CompactEntry/App/VR re-renders
          flushSync(() => setCompactApi(true));
          await wait(() => Boolean(document.querySelector('.compact-root #chatbox-original-input')), 'compact chatbox mounts');
          const compactInput = document.querySelector<HTMLTextAreaElement>('.compact-root #chatbox-original-input')!;
          check(compactInput.value === 'Hello from desktop chatbox', 'Chatbox draft must persist into CompactEntry, got: ' + compactInput.value);
          await settle(300);

          resetCounts();
          const previewBeforeCompact = previewRequests;
          flushSync(() => setTextareaValue(compactInput, 'Hello from compact chatbox'));
          await wait(() => previewRequests > previewBeforeCompact, 'compact 180ms remote preview request');
          await settle(50);
          const c4 = { ...(globalThis as any).__counts };
          check(c4.chatboxComposer > 0, 'Compact ChatboxComposer must update on typing + preview');
          check(c4.compactEntry === 0, 'CompactEntry must not re-render on chatbox typing/preview, got ' + c4.compactEntry);
          check(c4.app === 0, 'App must not re-render on compact chatbox typing/preview, got ' + c4.app);
          check(c4.vrDashboardBridge === 0, 'VrDashboardBridge must not re-render on compact chatbox typing/preview, got ' + c4.vrDashboardBridge);
          check(c4.vrPlayerDisplayBridge === 0, 'VrPlayerDisplayBridge must not re-render on compact chatbox typing/preview, got ' + c4.vrPlayerDisplayBridge);

          // Return to Desktop mode and verify draft persisted back
          flushSync(() => setCompactApi(false));
          await wait(() => Boolean(document.querySelector('.app-shell #chatbox-original-input')), 'desktop chatbox remounts');
          check(
            document.querySelector<HTMLTextAreaElement>('.app-shell #chatbox-original-input')!.value === 'Hello from compact chatbox',
            'Chatbox draft must persist back to DesktopShell',
          );

          // 5. Learning page: itemEdits updates + streaming analysis -> 0 root/shell/VR re-renders
          flushSync(() => setPageApi('learning'));
          await wait(() => Boolean(document.querySelector('.learning-detail-content')), 'LearningItemDetail mounts');
          await settle(100);

          resetCounts();
          flushSync(() => {
            learningApi.editItem(42, { workingText: 'Edited rooftop lounge text' });
          });
          await wait(
            () => document.querySelector('.learning-detail-content')?.textContent?.includes('Edited rooftop lounge text') ?? false,
            'LearningItemDetail renders edited working text',
          );
          const c5 = { ...(globalThis as any).__counts };
          check(c5.learningItemDetail > 0, 'LearningItemDetail must update on editItem');
          check(c5.app === 0, 'App must not re-render on learning editItem, got ' + c5.app);
          check(c5.desktopShell === 0, 'DesktopShell must not re-render on learning editItem, got ' + c5.desktopShell);
          check(c5.windowChrome === 0, 'WindowChrome must not re-render on learning editItem, got ' + c5.windowChrome);
          check(c5.bottomDock === 0, 'BottomDock must not re-render on learning editItem, got ' + c5.bottomDock);
          check(c5.vrDashboardBridge === 0, 'VrDashboardBridge must not re-render on learning editItem, got ' + c5.vrDashboardBridge);
          check(c5.vrPlayerDisplayBridge === 0, 'VrPlayerDisplayBridge must not re-render on learning editItem, got ' + c5.vrPlayerDisplayBridge);

          resetLearningStore();
          await originalFetch('/result', { method: 'POST', body: JSON.stringify({ ok: true, c1, c2, c3, c4, c5 }) });
        } catch (err: any) {
          await originalFetch('/result', { method: 'POST', body: JSON.stringify({ ok: false, error: String(err?.stack ?? err) }) });
        }
      `,
    },
    bundle: true,
    write: false,
    outfile: "app.js",
    format: "esm",
    platform: "browser",
    define: { "import.meta.env.VITE_VRCS_SESSION_TOKEN": '""' },
    plugins: [instrumentPlugin],
  });

  const jsFile = bundle.outputFiles.find((f) => f.path.endsWith(".js") || !f.path.endsWith(".css"));
  const cssFile = bundle.outputFiles.find((f) => f.path.endsWith(".css"));
  const js = jsFile.text;
  const css = cssFile?.text ?? "";

  let resolveResult;
  const resultPromise = new Promise((r) => { resolveResult = r; });

  const server = createServer((req, res) => {
    if (req.url === "/") {
      res.writeHead(200, { "Content-Type": "text/html; charset=utf-8" });
      res.end(`<!doctype html><html data-theme="dark"><head><meta charset="utf-8"><link rel="stylesheet" href="/app.css"></head><body><div id="root"></div><script type="module" src="/app.js"></script></body></html>`);
      return;
    }
    if (req.url === "/app.js") {
      res.writeHead(200, { "Content-Type": "application/javascript; charset=utf-8" });
      res.end(js);
      return;
    }
    if (req.url === "/app.css") {
      res.writeHead(200, { "Content-Type": "text/css; charset=utf-8" });
      res.end(css);
      return;
    }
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
    res.writeHead(404);
    res.end();
  });

  await new Promise((r) => server.listen(0, "127.0.0.1", r));
  const { port } = server.address();
  const profileDir = mkdtempSync(join(tmpdir(), "vrcs-workspace-iso-"));
  const chrome = spawn(browser, [
    "--headless=new",
    "--no-sandbox",
    "--disable-gpu",
    "--window-size=1280,860",
    "--remote-debugging-port=0",
    `--user-data-dir=${profileDir}`,
    `http://127.0.0.1:${port}/`,
  ], { stdio: ["ignore", "pipe", "pipe"] });

  let wsUrl = null;
  const stderrChunks = [];
  chrome.stderr.on("data", (d) => {
    const text = d.toString();
    stderrChunks.push(text);
    const match = text.match(/DevTools listening on (ws:\/\/\S+)/);
    if (match && !wsUrl) wsUrl = match[1];
  });

  const screenshotPath = process.env.SCREENSHOT_PATH;
  let screenshotTaken = false;
  let cdpWs = null;
  let cdpId = 0;

  const captureViaCdp = async () => {
    if (!screenshotPath || screenshotTaken) return;
    for (let i = 0; i < 60 && !wsUrl; i++) await new Promise((r) => setTimeout(r, 50));
    if (!wsUrl) return;
    const versionRes = await fetch(wsUrl.replace(/^ws:/, "http:").replace(/\/devtools\/browser\/.*$/, "/json/list"));
    const targets = await versionRes.json();
    const pageTarget = targets.find((t) => t.type === "page" && t.webSocketDebuggerUrl);
    if (!pageTarget) return;
    cdpWs = new WebSocket(pageTarget.webSocketDebuggerUrl);
    await new Promise((r, rej) => {
      cdpWs.addEventListener("open", r, { once: true });
      cdpWs.addEventListener("error", rej, { once: true });
    });
    const send = (method, params = {}) => new Promise((resolve, reject) => {
      const id = ++cdpId;
      const onMsg = (ev) => {
        const msg = JSON.parse(ev.data);
        if (msg.id === id) {
          cdpWs.removeEventListener("message", onMsg);
          if (msg.error) reject(new Error(msg.error.message));
          else resolve(msg.result);
        }
      };
      cdpWs.addEventListener("message", onMsg);
      cdpWs.send(JSON.stringify({ id, method, params }));
    });
    for (let i = 0; i < 120; i++) {
      const evalRes = await send("Runtime.evaluate", {
        expression: "Boolean(globalThis.__screenshotReady)",
        returnByValue: true,
      });
      if (evalRes?.result?.value) {
        const shot = await send("Page.captureScreenshot", { format: "png" });
        writeFileSync(screenshotPath, Buffer.from(shot.data, "base64"));
        screenshotTaken = true;
        await send("Runtime.evaluate", {
          expression: "globalThis.__screenshotTaken = true;",
        });
        break;
      }
      await new Promise((r) => setTimeout(r, 50));
    }
  };

  try {
    const captureTask = screenshotPath ? captureViaCdp().catch(() => {}) : Promise.resolve();
    const result = await Promise.race([
      resultPromise,
      new Promise((_, reject) => setTimeout(() => reject(new Error(`Browser test timed out. stderr:\n${stderrChunks.join("")}`)), 35000)),
    ]);
    await captureTask;
    assert.equal(result.ok, true, result.error ?? JSON.stringify(result));
  } finally {
    if (cdpWs) {
      try { cdpWs.close(); } catch {}
    }
    chrome.kill("SIGKILL");
    await new Promise((r) => chrome.once("exit", r));
    server.close();
    try {
      rmSync(profileDir, { recursive: true, force: true, maxRetries: 5, retryDelay: 50 });
    } catch {}
  }
});
