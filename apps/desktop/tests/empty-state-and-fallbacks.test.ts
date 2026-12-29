import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { build } from "esbuild";

const testDirectory = dirname(fileURLToPath(import.meta.url));
const desktopSrc = join(testDirectory, "..", "src");

interface VNode {
  type: unknown;
  props: Record<string, unknown>;
}

function collectNodes(node: unknown, predicate: (vnode: VNode) => boolean, out: VNode[] = []): VNode[] {
  if (!node || typeof node !== "object") return out;
  if (Array.isArray(node)) {
    for (const child of node) collectNodes(child, predicate, out);
    return out;
  }
  const vnode = node as VNode;
  if ("type" in vnode && "props" in vnode && vnode.props && typeof vnode.props === "object") {
    if (predicate(vnode)) out.push(vnode);
    collectNodes(vnode.props.children, predicate, out);
  }
  return out;
}

function createHooks() {
  const slots: unknown[] = [];
  let index = 0;
  return {
    reset() {
      index = 0;
    },
    hooks: {
      memo<T>(component: T) { return component; },
      useState(initial: unknown) {
        const slot = index++;
        if (!(slot in slots)) slots[slot] = typeof initial === "function" ? initial() : initial;
        return [slots[slot], (value: unknown) => {
          slots[slot] = typeof value === "function" ? value(slots[slot]) : value;
        }];
      },
      useDeferredValue<T>(value: T) { return value; },
      useReducer(reducer: (state: unknown, action: unknown) => unknown, initial: unknown) {
        const slot = index++;
        if (!(slot in slots)) slots[slot] = initial;
        return [slots[slot], (action: unknown) => {
          slots[slot] = reducer(slots[slot], action);
        }];
      },
      useRef(initial: unknown) {
        const slot = index++;
        if (!(slot in slots)) slots[slot] = { current: initial };
        return slots[slot];
      },
      useMemo<T>(callback: () => T, deps: unknown[]) {
        const slot = index++;
        const previous = slots[slot] as { deps: unknown[]; value: T } | undefined;
        if (!previous || deps.some((dep, i) => !Object.is(dep, previous.deps[i]))) {
          slots[slot] = { deps, value: callback() };
        }
        return (slots[slot] as { value: T }).value;
      },
      useCallback<T>(callback: T, deps: unknown[]) {
        const slot = index++;
        const previous = slots[slot] as { deps: unknown[]; value: T } | undefined;
        if (!previous || deps.some((dep, i) => !Object.is(dep, previous.deps[i]))) {
          slots[slot] = { deps, value: callback };
        }
        return (slots[slot] as { value: T }).value;
      },
      useEffect() {},
      useLayoutEffect() {},
      useSyncExternalStore<T>(_subscribe: () => () => void, getSnapshot: () => T) {
        return getSnapshot();
      },
    },
  };
}

test("EmptyState renders variants with accessible roles and fires primary/secondary action handlers", async () => {
  const key = `emptyStateTest${Math.random().toString(36).slice(2)}`;
  Object.assign(globalThis, {
    [key]: {
      jsx(type: unknown, props: Record<string, unknown>) {
        return { type, props };
      },
    },
  });

  const bundle = await build({
    entryPoints: [fileURLToPath(new URL("../src/shared/ui/EmptyState.tsx", import.meta.url))],
    bundle: true,
    write: false,
    format: "esm",
    platform: "node",
    jsx: "automatic",
    plugins: [{
      name: "empty-state-stubs",
      setup(builder) {
        builder.onResolve({ filter: /^(react\/jsx-runtime|lucide-react)$/ }, (args) => ({ path: args.path, namespace: "test" }));
        builder.onLoad({ filter: /.*/, namespace: "test" }, (args) => {
          if (args.path === "react/jsx-runtime") {
            return { contents: `export const jsx = globalThis.${key}.jsx; export const jsxs = globalThis.${key}.jsx; export const Fragment = Symbol("Fragment");` };
          }
          return { contents: "export const LoaderCircle = () => null; export const SlidersHorizontal = () => null; export const TriangleAlert = () => null;" };
        });
      },
    }],
  });

  const { EmptyState } = await import(
    `data:text/javascript;base64,${Buffer.from(bundle.outputFiles[0].text).toString("base64")}`
  ) as typeof import("../src/shared/ui/EmptyState.tsx");
  Reflect.deleteProperty(globalThis, key);

  const loadingTree = EmptyState({ variant: "loading", message: "Loading…" }) as unknown as VNode;
  assert.equal(loadingTree.props.role, "status");
  assert.equal(loadingTree.props.className, "empty-state");
  assert.equal(loadingTree.props["data-variant"], "loading");

  let retried = 0;
  let returned = 0;
  const errorTree = EmptyState({
    variant: "error",
    surface: "learning",
    message: "Failed",
    primaryAction: { label: "Retry", onClick: () => { retried += 1; } },
    secondaryAction: { label: "Back", onClick: () => { returned += 1; } },
  }) as unknown as VNode;
  assert.equal(errorTree.props.role, "alert");
  assert.equal(errorTree.props.className, "learning-empty");
  const buttons = collectNodes(errorTree, (node) => node.type === "button");
  assert.equal(buttons.length, 2);
  assert.equal(buttons[0].props.className, "primary-button");
  assert.equal(buttons[1].props.className, "secondary-button");
  (buttons[0].props.onClick as () => void)();
  (buttons[1].props.onClick as () => void)();
  assert.equal(retried, 1);
  assert.equal(returned, 1);

  const filteredTree = EmptyState({
    variant: "filtered",
    message: "No matches",
    secondaryAction: { label: "Clear filters", onClick: () => {} },
  }) as unknown as VNode;
  assert.equal(filteredTree.props.role, undefined);
  assert.equal(filteredTree.props["data-variant"], "filtered");
});

test("LearningInbox distinguishes filtered-empty reset from unfiltered empty materials CTA", async () => {
  const hookState = createHooks();
  const capturedEmptyStates: Record<string, unknown>[] = [];
  const EmptyStateStub = (props: Record<string, unknown>) => {
    capturedEmptyStates.push(props);
    return null;
  };
  const key = `learningInboxEmptyTest${Math.random().toString(36).slice(2)}`;
  Object.assign(globalThis, {
    [key]: {
      hooks: hookState.hooks,
      EmptyStateStub,
      jsx(type: unknown, props: Record<string, unknown>) {
        if (type === EmptyStateStub) capturedEmptyStates.push(props);
        return { type, props };
      },
    },
  });

  const bundle = await build({
    entryPoints: [fileURLToPath(new URL("../src/learning/components/LearningInbox.tsx", import.meta.url))],
    bundle: true,
    write: false,
    format: "esm",
    platform: "node",
    jsx: "automatic",
    plugins: [{
      name: "inbox-empty-stubs",
      setup(builder) {
        builder.onResolve({
          filter: /^(react|react-dom|react\/jsx-runtime|react-i18next|lucide-react)$|\/DropdownField$|\/EmptyState$|\/InlineAlert$|\/LearningItemDetail$|\/LearningSettingsDialog$|\/useTimeFormat$|\/app-utils$/,
        }, (args) => ({ path: args.path, namespace: "test" }));
        builder.onLoad({ filter: /.*/, namespace: "test" }, (args) => {
          if (args.path === "react") {
            return { contents: `export const {memo, useState, useReducer, useRef, useMemo, useCallback, useEffect, useLayoutEffect} = globalThis.${key}.hooks;` };
          }
          if (args.path === "react-dom") {
            return { contents: "export const flushSync = (fn) => fn();" };
          }
          if (args.path === "react/jsx-runtime") {
            return { contents: `export const jsx = globalThis.${key}.jsx; export const jsxs = globalThis.${key}.jsx; export const Fragment = Symbol("Fragment");` };
          }
          if (args.path === "react-i18next") {
            return { contents: "const t = key => key; export const useTranslation = () => ({ t });" };
          }
          if (args.path === "lucide-react") {
            return { contents: "export const BookOpenText = () => null; export const RefreshCw = () => null; export const Search = () => null; export const Settings = () => null; export const X = () => null;" };
          }
          if (args.path.endsWith("EmptyState")) {
            return { contents: `export const EmptyState = globalThis.${key}.EmptyStateStub;` };
          }
          return {
            contents: [
              "export const DropdownField = () => null;",
              "export const InlineAlert = () => null;",
              "export const LearningItemDetail = () => null;",
              "export const LearningSettingsDialog = () => null;",
              'export const useTimeFormat = () => ({ timeFormatPreference: "24h" });',
              'export const timestamp = () => "";',
            ].join("\n"),
          };
        });
      },
    }],
  });

  const { LearningInbox } = await import(
    `data:text/javascript;base64,${Buffer.from(bundle.outputFiles[0].text).toString("base64")}`
  ) as typeof import("../src/learning/components/LearningInbox.tsx");
  Reflect.deleteProperty(globalThis, key);

  let statusFilter = "archived";
  let kindFilter = "word";
  let searchQuery = "kanji";
  let materialsOpened = 0;

  const renderInbox = () => {
    hookState.reset();
    capturedEmptyStates.length = 0;
    LearningInbox({
      workspace: {
        items: [],
        selectedId: null,
        selectedItem: null,
        setSelectedId: () => {},
        statusFilter,
        setStatusFilter: (next: string) => { statusFilter = next; },
        kindFilter,
        setKindFilter: (next: string) => { kindFilter = next; },
        searchQuery,
        setSearchQuery: (next: string) => { searchQuery = next; },
        loading: false,
        loadingMore: false,
        hasMore: false,
        loadMore: async () => {},
        error: "",
        clearError: () => {},
        detailError: "",
        retrySelectedItem: () => {},
        itemEdits: {},
        locale: "en-US",
      } as never,
      ankiEnabled: false,
      ankiAvailable: false,
      onOpenAiSettings: () => {},
      detailOpen: false,
      onDetailOpen: () => {},
      visible: true,
      onOpenMaterials: () => { materialsOpened += 1; },
    });
  };

  // Filtered-empty state resets all three filters on click.
  renderInbox();
  const filteredEmpty = capturedEmptyStates.find((entry) => entry.variant === "filtered");
  assert.ok(filteredEmpty, "expected filtered EmptyState when filters are active");
  assert.equal(filteredEmpty.message, "learning.inbox.filteredEmpty");
  const clearAction = filteredEmpty.secondaryAction as { label: string; onClick: () => void };
  assert.equal(clearAction.label, "common.clearFilters");
  clearAction.onClick();
  assert.equal(searchQuery, "");
  assert.equal(kindFilter, "all");
  assert.equal(statusFilter, "all");

  // Unfiltered empty state offers primary CTA to open Materials.
  renderInbox();
  const trulyEmpty = capturedEmptyStates.find((entry) => entry.variant === "empty");
  assert.ok(trulyEmpty, "expected empty EmptyState when no filters are active");
  assert.equal(trulyEmpty.message, "learning.inbox.emptyNoItems");
  const openMaterialsAction = trulyEmpty.primaryAction as { label: string; onClick: () => void };
  assert.equal(openMaterialsAction.label, "learning.materials.title");
  openMaterialsAction.onClick();
  assert.equal(materialsOpened, 1);
});

test("LearningSourceBrowser clears all four filters in filtered-empty state and offers Back to inbox when unfiltered", async () => {
  const hookState = createHooks();
  const capturedEmptyStates: Record<string, unknown>[] = [];
  const EmptyStateStub = (props: Record<string, unknown>) => {
    capturedEmptyStates.push(props);
    return null;
  };
  const key = `learningSourceBrowserEmptyTest${Math.random().toString(36).slice(2)}`;
  Object.assign(globalThis, {
    [key]: {
      hooks: hookState.hooks,
      EmptyStateStub,
      jsx(type: unknown, props: Record<string, unknown>) {
        if (type === EmptyStateStub) capturedEmptyStates.push(props);
        return { type, props };
      },
    },
  });

  const bundle = await build({
    entryPoints: [fileURLToPath(new URL("../src/learning/components/LearningSourceBrowser.tsx", import.meta.url))],
    bundle: true,
    write: false,
    format: "esm",
    platform: "node",
    jsx: "automatic",
    plugins: [{
      name: "source-browser-empty-stubs",
      setup(builder) {
        builder.onResolve({
          filter: /^(react|react\/jsx-runtime|react-i18next|lucide-react)$|\/DropdownField$|\/EmptyState$|\/useTimeFormat$|\/app-utils$|\/useConversationTransition$|\/realtime-state$|\/use-virtual-list$/,
        }, (args) => ({ path: args.path, namespace: "test" }));
        builder.onLoad({ filter: /.*/, namespace: "test" }, (args) => {
          if (args.path === "react") {
            return { contents: `export const {memo, useState, useDeferredValue, useRef, useMemo, useCallback, useEffect, useLayoutEffect} = globalThis.${key}.hooks;` };
          }
          if (args.path === "react/jsx-runtime") {
            return { contents: `export const jsx = globalThis.${key}.jsx; export const jsxs = globalThis.${key}.jsx; export const Fragment = Symbol("Fragment");` };
          }
          if (args.path === "react-i18next") {
            return { contents: 'const t = key => key; export const useTranslation = () => ({ t, i18n: { resolvedLanguage: "en-US" } });' };
          }
          if (args.path === "lucide-react") {
            return {
              contents: [
                "ArrowLeft", "AudioLines", "BookOpenText", "CalendarDays", "Check",
                "CheckCheck", "Headphones", "Languages", "MessageSquare", "Mic",
                "PlusCircle", "RotateCcw", "Search", "X",
              ].map((name) => `export const ${name} = () => null;`).join("\n"),
            };
          }
          if (args.path.endsWith("EmptyState")) {
            return { contents: `export const EmptyState = globalThis.${key}.EmptyStateStub;` };
          }
          if (args.path.endsWith("useConversationTransition")) {
            return { contents: 'export const useConversationTransition = ({ data }) => ({ phase: "idle", direction: "none", displayedData: data });' };
          }
          if (args.path.endsWith("use-virtual-list")) {
            return { contents: "export const useVirtualList = () => ({ virtualized: false, segments: [], startIndex: 0, endIndex: -1, topSpacerHeight: 0, bottomSpacerHeight: 0, totalHeight: 0, measureElement: () => {}, scrollToIndex: () => {}, syncScroll: () => {} });" };
          }
          return {
            contents: [
              "export const DropdownField = () => null;",
              'export const useTimeFormat = () => ({ timeFormatPreference: "24h" });',
              'export const conversationTime = () => "";',
              'export const timestamp = () => "";',
              "export const useTranslationPartials = () => [];",
            ].join("\n"),
          };
        });
      },
    }],
  });

  const { LearningSourceBrowser } = await import(
    `data:text/javascript;base64,${Buffer.from(bundle.outputFiles[0].text).toString("base64")}`
  ) as typeof import("../src/learning/components/LearningSourceBrowser.tsx");
  Reflect.deleteProperty(globalThis, key);

  let backClicked = 0;
  const baseProps = {
    conversation: { id: "c1", title: "Session 1", startedAt: "2026-01-01T00:00:00Z", updatedAt: "2026-01-01T00:00:00Z", subtitleCount: 0 },
    subtitles: [],
    workspace: {
      isCollecting: () => false,
      isCaptured: () => false,
      collectSubtitle: async () => null,
      collectSubtitles: async () => null,
    } as never,
    onSelect: async () => {},
    hasOlder: false,
    loading: false,
    loadingOlder: false,
    onLoadOlder: async () => {},
    onBackToInbox: () => { backClicked += 1; },
    onCollected: () => {},
  };

  // Unfiltered empty conversation offers Back to inbox.
  hookState.reset();
  capturedEmptyStates.length = 0;
  const firstTree = LearningSourceBrowser(baseProps as never) as unknown as VNode;
  const emptyState = capturedEmptyStates.find((entry) => entry.variant === "empty");
  assert.ok(emptyState, "expected empty EmptyState when no filters are active");
  assert.equal(emptyState.message, "learning.materials.emptyConversation");
  const backAction = emptyState.secondaryAction as { label: string; onClick: () => void };
  assert.equal(backAction.label, "learning.inbox.back");
  backAction.onClick();
  assert.equal(backClicked, 1);

  // Trigger a search filter and verify Clear filters resets back to unfiltered state.
  const searchInput = collectNodes(firstTree, (node) => node.type === "input" && node.props.type === "search")[0];
  assert.ok(searchInput, "expected search input");
  (searchInput.props.onChange as (event: { target: { value: string } }) => void)({ target: { value: "unmatched" } });

  hookState.reset();
  capturedEmptyStates.length = 0;
  LearningSourceBrowser(baseProps as never);
  const filteredEmpty = capturedEmptyStates.find((entry) => entry.variant === "filtered");
  assert.ok(filteredEmpty, "expected filtered EmptyState when search query is active");
  assert.equal(filteredEmpty.message, "learning.empty");
  const clearAction = filteredEmpty.secondaryAction as { label: string; onClick: () => void };
  assert.equal(clearAction.label, "common.clearFilters");
  clearAction.onClick();

  hookState.reset();
  capturedEmptyStates.length = 0;
  LearningSourceBrowser(baseProps as never);
  assert.ok(
    capturedEmptyStates.some((entry) => entry.variant === "empty"),
    "clicking Clear filters should restore unfiltered empty state",
  );
});

test("LiveView renders filtered EmptyState with Clear filters button when subtitles are hidden", async () => {
  const hookState = createHooks();
  const capturedEmptyStates: Record<string, unknown>[] = [];
  const EmptyStateStub = (props: Record<string, unknown>) => {
    capturedEmptyStates.push(props);
    return null;
  };
  const key = `liveViewEmptyTest${Math.random().toString(36).slice(2)}`;
  Object.assign(globalThis, {
    [key]: {
      hooks: hookState.hooks,
      EmptyStateStub,
      jsx(type: unknown, props: Record<string, unknown>) {
        if (type === EmptyStateStub) capturedEmptyStates.push(props);
        return { type, props };
      },
    },
  });

  const bundle = await build({
    entryPoints: [fileURLToPath(new URL("../src/subtitles/components/SubtitleViews.tsx", import.meta.url))],
    bundle: true,
    write: false,
    format: "esm",
    platform: "node",
    jsx: "automatic",
    plugins: [{
      name: "live-view-stubs",
      setup(builder) {
        builder.onResolve({
          filter: /^(react|react\/jsx-runtime|react-dom|react-i18next|lucide-react)$|\/EmptyState$|\/usePrependScrollAnchor$|\/useSubtitleBoxSelection$|\/use-virtual-list$|\/ConversationSkeleton$|\/LivePartials$|\/SubtitleBubble$|\/TopStatus$/,
        }, (args) => ({ path: args.path, namespace: "test" }));
        builder.onLoad({ filter: /.*/, namespace: "test" }, (args) => {
          if (args.path === "react") {
            return { contents: `export const {memo, useState, useRef, useMemo, useCallback, useEffect, useLayoutEffect} = globalThis.${key}.hooks;` };
          }
          if (args.path === "react/jsx-runtime") {
            return { contents: `export const jsx = globalThis.${key}.jsx; export const jsxs = globalThis.${key}.jsx; export const Fragment = Symbol("Fragment");` };
          }
          if (args.path === "react-dom") {
            return { contents: "export const createPortal = (node) => node;" };
          }
          if (args.path === "react-i18next") {
            return { contents: "const t = key => key; export const useTranslation = () => ({ t });" };
          }
          if (args.path === "lucide-react") {
            return { contents: "export const Globe2 = () => null; export const LoaderCircle = () => null; export const SlidersHorizontal = () => null; export const TriangleAlert = () => null;" };
          }
          if (args.path.endsWith("EmptyState")) {
            return { contents: `export const EmptyState = globalThis.${key}.EmptyStateStub;` };
          }
          if (args.path.endsWith("useSubtitleBoxSelection")) {
            return {
              contents: "export const useSubtitleBoxSelection = () => ({ containerRef: { current: null }, selectedIds: new Set(), dragRect: null, selecting: false, clearSelection: () => {}, pointerHandlers: {} });",
            };
          }
          if (args.path.endsWith("use-virtual-list")) {
            return { contents: "export const useVirtualList = () => ({ virtualized: false, segments: [], startIndex: 0, endIndex: -1, topSpacerHeight: 0, bottomSpacerHeight: 0, totalHeight: 0, measureElement: () => {}, scrollToIndex: () => {}, syncScroll: () => {} });" };
          }
          if (args.path.endsWith("usePrependScrollAnchor")) {
            return { contents: "export const usePrependScrollAnchor = () => async (fn) => fn();" };
          }
          return {
            contents: [
              "export const ConversationSkeleton = () => null;",
              "export const EmptyLiveView = () => null;",
              "export const LivePartials = () => null;",
              "export const SubtitleBubble = () => null;",
              "export const TopStatus = () => null;",
            ].join("\n"),
          };
        });
      },
    }],
  });

  const { LiveView } = await import(
    `data:text/javascript;base64,${Buffer.from(bundle.outputFiles[0].text).toString("base64")}`
  ) as typeof import("../src/subtitles/components/SubtitleViews.tsx");
  Reflect.deleteProperty(globalThis, key);

  let cleared = 0;
  hookState.reset();
  capturedEmptyStates.length = 0;
  LiveView({
    subtitles: [{
      id: 1,
      text: "Hello",
      language: "en",
      source: "speaker",
      speaker: { id: "vrc:alice", index: 0, display_name: "Alice" },
      translations: [],
      created_at: "2026-01-01T00:00:00Z",
    }] as never,
    hiddenTracks: ["vrc:alice"],
    hiddenSourceLanguages: [],
    onClearFilters: () => { cleared += 1; },
    scrollContainerRef: { current: null },
    running: false,
    hasOlder: false,
    loading: false,
    loadingOlder: false,
    onLoadOlder: async () => {},
    onSelect: async () => {},
  });

  const filteredEmpty = capturedEmptyStates.find((entry) => entry.variant === "filtered");
  assert.ok(filteredEmpty, "expected filtered EmptyState when subtitles are hidden by filters");
  assert.equal(filteredEmpty.message, "live.players.filteredEmpty");
  const clearAction = filteredEmpty.secondaryAction as { label: string; onClick: () => void };
  assert.equal(clearAction.label, "common.clearFilters");
  clearAction.onClick();
  assert.equal(cleared, 1);
});

test("DesktopShell renders loading and retryable error EmptyStates on Learning and Settings when settings.value is null", async () => {
  const hookState = createHooks();
  const capturedEmptyStates: Record<string, unknown>[] = [];
  const EmptyStateStub = (props: Record<string, unknown>) => {
    capturedEmptyStates.push(props);
    return null;
  };
  const key = `desktopShellNullSettingsTest${Math.random().toString(36).slice(2)}`;
  Object.assign(globalThis, {
    [key]: {
      hooks: hookState.hooks,
      EmptyStateStub,
      jsx(type: unknown, props: Record<string, unknown>) {
        if (type === EmptyStateStub) capturedEmptyStates.push(props);
        return { type, props };
      },
    },
  });

  const bundle = await build({
    entryPoints: [fileURLToPath(new URL("../src/app/DesktopShell.tsx", import.meta.url))],
    bundle: true,
    write: false,
    format: "esm",
    platform: "node",
    jsx: "automatic",
    plugins: [{
      name: "desktop-shell-stubs",
      setup(builder) {
        builder.onResolve({
          filter: /^(react|react\/jsx-runtime|react-i18next)$|\/EmptyState$|\/AppErrorBoundary$|\/AlibabaQuotaHelp$|\/use-animated-presence$|\/use-confirm-action$|\/ErrorBanner$|\/LiveConversationStage$|\/WorkspaceFrame$|\/ConversationSidebar$|\/useConversationTransition$|\/useLiveConversationScroll$|\/translation-readiness$|\/BottomDock$|\/WindowChrome$|\/GlobalSearch$|\/SubtitleViews$|\/RuntimeUpdateNotice$|\/UpdateNotice$|\/LanPairPinNotice$|\/SelectionToolOverlays$|\/PlayerHistoryControls$|\/player-controls$|\/desktop-shell-pages$|\/LazyFallbacks$|\/useDesktopShellActions$/,
        }, (args) => ({ path: args.path, namespace: "test" }));
        builder.onLoad({ filter: /.*/, namespace: "test" }, (args) => {
          if (args.path === "react") {
            return { contents: `export const {useState, useRef, useMemo, useCallback, useEffect, useSyncExternalStore} = globalThis.${key}.hooks; export const Suspense = ({ children }) => children;` };
          }
          if (args.path === "react/jsx-runtime") {
            return { contents: `export const jsx = globalThis.${key}.jsx; export const jsxs = globalThis.${key}.jsx; export const Fragment = Symbol("Fragment");` };
          }
          if (args.path === "react-i18next") {
            return { contents: "const t = key => key; export const useTranslation = () => ({ t });" };
          }
          if (args.path.endsWith("EmptyState")) {
            return { contents: `export const EmptyState = globalThis.${key}.EmptyStateStub;` };
          }
          if (args.path.endsWith("use-animated-presence")) {
            return { contents: "export const useAnimatedPresence = () => ({ mounted: false, closing: false });" };
          }
          if (args.path.endsWith("use-confirm-action")) {
            return { contents: "export const useConfirmAction = () => ({ open: false, busy: false, confirm: () => {}, close: () => {}, dialog: null });" };
          }
          if (args.path.endsWith("useConversationTransition")) {
            return { contents: 'export const useConversationTransition = ({ data }) => ({ phase: "idle", direction: "none", displayedKey: null, displayedData: data });' };
          }
          if (args.path.endsWith("useLiveConversationScroll")) {
            return { contents: "export const useLiveConversationScroll = () => ({ liveScrollRef: { current: null }, onLiveScroll: () => {}, followingLiveSubtitles: true, scrollLiveViewToBottom: () => {} });" };
          }
          if (args.path.endsWith("useDesktopShellActions")) {
            return { contents: "export const useDesktopShellActions = () => ({ visionOpenError: false, setVisionOpenError: () => {}, openVision: () => {}, openModelAssignments: () => {}, openApiProfiles: () => {}, openRecognition: () => {}, openLocalModels: () => {}, openTitleSettings: () => {}, closeChatbox: () => {}, openChatbox: () => {}, handleClearSettingsError: () => {}, handleStartOnboarding: () => {}, toggleConversationSidebar: () => {}, createConversation: () => {}, selectConversation: () => {}, handleSelectHoverPlayer: () => {}, handleGlobalOpenConversation: () => {}, handleGlobalOpenSubtitle: () => {}, handleGlobalOpenLearning: () => {}, handleGlobalOpenSettings: () => {}, handleGlobalQuickAction: () => {}, handleCollectDictionaryEntry: () => {}, handlePlayerSource: () => {}, handlePlayerSourceMode: () => {}, handleProximityChange: () => {}, handleViewPriorityChange: () => {} });" };
          }
          return {
            contents: [
              'export const ALIBABA_FREE_TIER_ERROR = "alibaba_free_tier";',
              "export const AlibabaQuotaHelp = () => null;",
              "export const SectionErrorBoundary = ({ children }) => children;",
              "export const ErrorBanner = () => null;",
              "export const LiveConversationStage = () => null;",
              "export const LiveScrollToBottomButton = () => null;",
              "export const WorkspaceFrame = ({ children }) => children;",
              "export const ConversationSidebar = () => null;",
              "export const errorRequiresApiProfileSettings = () => false;",
              "export const errorRequiresTranslationModelSettings = () => false;",
              "export const BottomDock = () => null;",
              "export const WindowChrome = () => null;",
              "export const GlobalSearch = () => null;",
              "export const TopStatus = () => null;",
              "export const RuntimeUpdateNotice = () => null;",
              "export const UpdateNotice = () => null;",
              "export const LanPairPinNotice = () => null;",
              "export const SelectionToolOverlays = () => null;",
              "export const PlayerHistoryControls = () => null;",
              'export const sourceMode = () => "everyone";',
              "export const ChatboxComposer = () => null;",
              "export const ChatboxLoadingFallback = () => null;",
              "export const DialogLoadingFallback = () => null;",
              "export const AutomationWorkspace = () => null;",
              "export const LiveLearningWorkspace = () => null;",
              "export const LiveSettingsPanel = () => null;",
              "export const PageLoading = () => null;",
              "export const preloadPage = () => {};",
              "export const UpdateDetailsDialog = () => null;",
            ].join("\n"),
          };
        });
      },
    }],
  });

  const { DesktopShell } = await import(
    `data:text/javascript;base64,${Buffer.from(bundle.outputFiles[0].text).toString("base64")}`
  ) as typeof import("../src/app/DesktopShell.tsx");
  Reflect.deleteProperty(globalThis, key);

  let retried = 0;
  const pagesSet: string[] = [];
  const makeWorkspace = (startupFailed: boolean) => ({
    runtime: {
      ready: false,
      startupFailed,
      connection: "connecting",
      health: null,
      capabilities: { core: null, desktop: null },
      error: startupFailed ? "Core failed to start" : "",
      errorCode: null,
      errorDetail: null,
      retry: async () => { retried += 1; },
      dismissError: () => {},
    },
    capture: { pending: false, available: false, networkCaptureVisible: false, networkPending: false, networkAvailable: false, toggleCapture: async () => {}, toggleNetworkCapture: async () => {}, playerAudioStart: {}, startMicrophoneTest: () => {}, stopMicrophoneTest: () => {} },
    compact: { enterCompact: async () => {} },
    conversations: { conversations: [], sidebarOpen: false, sidebarWidth: 260, setSidebarWidth: () => {}, setSidebarOpen: () => {}, selectedConversation: null, displayedConversation: null, activeConversation: null, selectedLoading: false, selectedConversationHasOlder: false, selectConversation: () => {}, renameConversation: () => {}, setConversationIcon: () => {}, resetConversationCustomization: () => {}, deleteConversation: () => {}, generateTitle: () => {}, generateSummary: () => {} },
    subtitles: { openedConversationId: null, focusedSubtitleId: null, loadingOlder: false, loadOlder: async () => {}, openConversation: async () => {}, translationHandler: () => {} },
    learning: { workspace: {}, actions: {} },
    selection: { clear: () => {}, selectText: async () => {} },
    settings: { value: null, refresh: async () => {}, interfaceScale: 1, setInterfaceScale: () => {}, save: async () => {}, testOsc: async () => {}, devices: { items: [], ready: false, error: "", refresh: async () => {} }, asr: { refresh: async () => {} } },
    providers: { catalog: { profiles: [], providerDefinitions: [] }, translationLanguageCodes: [], allowCustomTranslationLanguage: false },
    chatbox: { open: false, draft: {}, preferredTarget: "en", preview: {}, busy: null, feedback: null, translationStale: false, setDraft: () => {}, translate: async () => {}, send: async () => false },
    integrations: { updater: { noticeVisible: false, update: null, detailsOpen: false, hasUnreadUpdate: false } },
    dictionary: { sources: [], importFile: async () => {}, deleteById: async () => {} },
    onboarding: { status: "complete" },
    locale: "en-US",
    playerDisplay: { defaultLanguages: [], preferences: { hiddenTracks: [], hiddenSourceLanguages: [] }, hiddenTracks: [], hiddenSourceLanguages: [], update: () => {} },
  });

  for (const page of ["learning", "settings"] as const) {
    // Bootstrapping state (settings.value === null, startupFailed === false)
    hookState.reset();
    capturedEmptyStates.length = 0;
    DesktopShell({
      page,
      settingsInitialCategory: "system",
      settingsNavigation: null,
      setSettingsNavigation: () => {},
      openGlobalSearchRef: { current: null },
      pendingSearchRef: { current: null },
      setPage: (next) => { pagesSet.push(next); },
      setSettingsInitialCategory: () => {},
      workspace: makeWorkspace(false) as never,
    });
    assert.ok(
      capturedEmptyStates.some((entry) => entry.variant === "loading" && entry.message === "common.loading"),
      `expected loading EmptyState on ${page} while settings bootstrap`,
    );

    // Startup failed state (settings.value === null, startupFailed === true)
    hookState.reset();
    capturedEmptyStates.length = 0;
    DesktopShell({
      page,
      settingsInitialCategory: "system",
      settingsNavigation: null,
      setSettingsNavigation: () => {},
      openGlobalSearchRef: { current: null },
      pendingSearchRef: { current: null },
      setPage: (next) => { pagesSet.push(next); },
      setSettingsInitialCategory: () => {},
      workspace: makeWorkspace(true) as never,
    });
    const errorState = capturedEmptyStates.find((entry) => entry.variant === "error");
    assert.ok(errorState, `expected error EmptyState on ${page} when startup fails`);
    const retryAction = errorState.primaryAction as { label: string; onClick: () => void };
    const backAction = errorState.secondaryAction as { label: string; onClick: () => void };
    assert.equal(retryAction.label, "common.retry");
    assert.equal(backAction.label, "common.backToLive");
    retryAction.onClick();
    backAction.onClick();
  }

  assert.equal(retried, 2);
  assert.deepEqual(pagesSet, ["live", "live"]);
});

test("Visible lazy boundaries use scoped loading fallbacks while headless VR bridges stay DOM-free inside SectionErrorBoundary", () => {
  const appSource = readFileSync(join(desktopSrc, "app/App.tsx"), "utf8");
  const shellSource = readFileSync(join(desktopSrc, "app/DesktopShell.tsx"), "utf8");

  // Visible lazy surfaces must not use Suspense fallback={null}.
  assert.doesNotMatch(shellSource, /<Suspense\s+fallback=\{null\}>/);
  assert.match(shellSource, /<Suspense\s+fallback=\{<ChatboxLoadingFallback\s*\/>\}>/);
  assert.match(shellSource, /<Suspense\s+fallback=\{<DialogLoadingFallback\s*\/>\}>/);
  assert.match(appSource, /<Suspense\s+fallback=\{<CompactLoadingFallback\s*\/>\}>/);

  // Headless VR bridge hosts keep fallback={null} and are isolated in SectionErrorBoundary with fallback={null}.
  assert.match(appSource, /<SectionErrorBoundary\s+section="vr_bridges"\s+fallback=\{null\}>\s*<Suspense\s+fallback=\{null\}>/);
  assert.match(appSource, /<SectionErrorBoundary\s+section="vr_player_display_bridge"\s+fallback=\{null\}>\s*<Suspense\s+fallback=\{null\}>/);
});
