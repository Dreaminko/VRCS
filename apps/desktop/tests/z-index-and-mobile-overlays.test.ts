import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import test from "node:test";
import { build } from "esbuild";

const desktopDirectory = join(dirname(fileURLToPath(import.meta.url)), "..");

function parseZIndexTokens(baseCss: string): Record<string, number> {
  const tokens: Record<string, number> = {};
  for (const match of baseCss.matchAll(/(--z-[a-z0-9-]+)\s*:\s*(\d+)\s*;/gi)) {
    tokens[match[1]] = Number.parseInt(match[2], 10);
  }
  return tokens;
}

test("base.css orders shared z-index tokens for tooltips, notices, mobile drawer, and modals", () => {
  const baseCss = readFileSync(
    join(desktopDirectory, "src", "styles", "base.css"),
    "utf8",
  );
  const tokens = parseZIndexTokens(baseCss);

  // Requirement 1: --z-tooltip above --z-modal, --z-modal-menu, and undo-toast (modal-menu + 10), below --z-drag-ghost
  assert.ok(tokens["--z-tooltip"] > tokens["--z-modal"], "--z-tooltip must be above --z-modal");
  assert.ok(tokens["--z-tooltip"] > tokens["--z-modal-menu"], "--z-tooltip must be above --z-modal-menu");
  assert.ok(
    tokens["--z-tooltip"] > tokens["--z-modal-menu"] + 10,
    "--z-tooltip must be above .undo-toast-viewport (calc(--z-modal-menu + 10))",
  );
  assert.ok(tokens["--z-tooltip"] < tokens["--z-drag-ghost"], "--z-tooltip must stay below --z-drag-ghost");

  // Requirement 2: --z-notice above --z-panel-raised and below --z-popover
  assert.ok(tokens["--z-notice"] > tokens["--z-panel-raised"], "--z-notice must be above --z-panel-raised");
  assert.ok(tokens["--z-notice"] < tokens["--z-popover"], "--z-notice must be below --z-popover");

  // Requirement 4: mobile drawer tokens above --z-popover and below --z-floating-menu
  assert.ok(tokens["--z-drawer-scrim"] > tokens["--z-popover"], "--z-drawer-scrim must be above --z-popover");
  assert.ok(tokens["--z-drawer"] > tokens["--z-drawer-scrim"], "--z-drawer must be above --z-drawer-scrim");
  assert.ok(tokens["--z-drawer"] < tokens["--z-floating-menu"], "--z-drawer must be below --z-floating-menu");

  // Guardrails: desktop sidebar remains below --z-chrome and --z-panel
  assert.ok(tokens["--z-sidebar"] < tokens["--z-chrome"], "--z-sidebar must stay below --z-chrome");
  assert.ok(tokens["--z-sidebar"] < tokens["--z-panel"], "--z-sidebar must stay below --z-panel");
});

test("overlay stylesheets bind .desktop-notice-stack, mobile drawer, global search, and toasts to expected tokens", () => {
  const updateNoticeCss = readFileSync(
    join(desktopDirectory, "src", "styles", "layout", "update-notice.css"),
    "utf8",
  );
  const mobileLayoutCss = readFileSync(
    join(desktopDirectory, "src", "styles", "responsive", "mobile-layout.css"),
    "utf8",
  );
  const globalSearchCss = readFileSync(
    join(desktopDirectory, "src", "styles", "components", "global-search.css"),
    "utf8",
  );
  const conversationSidebarCss = readFileSync(
    join(desktopDirectory, "src", "styles", "layout", "conversation-sidebar.css"),
    "utf8",
  );
  const liveViewCss = readFileSync(
    join(desktopDirectory, "src", "styles", "layout", "live-view.css"),
    "utf8",
  );

  assert.match(updateNoticeCss, /\.desktop-notice-stack\s*\{[^}]*z-index:\s*var\(--z-notice\);/);
  assert.match(globalSearchCss, /\.global-search-popover-anchor\s*\{[^}]*z-index:\s*var\(--z-popover\);/);
  assert.match(
    mobileLayoutCss,
    /@media\s*\(max-width:\s*680px\)\s*\{[\s\S]*?\.conversation-sidebar:not\(\.conversation-sidebar-collapsed\)\s*\{[^}]*z-index:\s*var\(--z-drawer\);/,
  );
  assert.match(
    mobileLayoutCss,
    /@media\s*\(max-width:\s*680px\)\s*\{[\s\S]*?\.sidebar-scrim\s*\{[^}]*z-index:\s*var\(--z-drawer-scrim\);/,
  );
  assert.match(conversationSidebarCss, /\.conversation-sidebar\s*\{[^}]*z-index:\s*var\(--z-sidebar\);/);
  assert.match(conversationSidebarCss, /\.conversation-actions-popover\s*\{[^}]*z-index:\s*var\(--z-floating-menu\);/);
  assert.match(liveViewCss, /\.subtitle-copy-toast\s*\{[^}]*z-index:\s*var\(--z-toast\);/);
});

test("toggleConversationSidebar closes chatbox only when opening the sidebar at viewport width <= 680px", async () => {
  const bundle = await build({
    entryPoints: [join(desktopDirectory, "src", "app", "useDesktopShellActions.ts")],
    bundle: true,
    write: false,
    format: "esm",
    platform: "node",
    plugins: [
      {
        name: "stub-react-and-deps",
        setup(pluginBuild) {
          pluginBuild.onResolve({ filter: /^react$/ }, () => ({ path: "react", namespace: "stub" }));
          pluginBuild.onResolve({ filter: /\.\.\/(learning|vision|subtitles)\// }, (args) => ({
            path: args.path,
            namespace: "stub",
          }));
          pluginBuild.onLoad({ filter: /^react$/, namespace: "stub" }, () => ({
            contents: `
              export const useCallback = (fn) => fn;
              export const useRef = (value) => ({ current: value });
              export const useState = (initial) => [typeof initial === "function" ? initial() : initial, () => {}];
              export const useSyncExternalStore = (_sub, getSnapshot) => getSnapshot();
            `,
            loader: "js",
          }));
          pluginBuild.onLoad({ filter: /.*/, namespace: "stub" }, () => ({
            contents: `
              export const learningApi = {};
              export const openDesktopVision = async () => {};
              export const applyPlayerProximity = (s) => s;
              export const applyPlayerSourceAction = (s) => s;
              export const applyPlayerSourceMode = (s) => s;
              export const applyPlayerViewPriority = (s) => s;
            `,
            loader: "js",
          }));
        },
      },
    ],
  });

  const dataUrl = `data:text/javascript;base64,${Buffer.from(bundle.outputFiles[0].text).toString("base64")}`;
  const { useDesktopShellActions } = await import(dataUrl);

  const originalWindow = globalThis.window;
  try {
    function runToggle(initialSidebarOpen: boolean, innerWidth: number) {
      let sidebarOpen = initialSidebarOpen;
      let chatboxCloseCalls = 0;

      Object.defineProperty(globalThis, "window", {
        value: { innerWidth },
        configurable: true,
        writable: true,
      });

      const actions = useDesktopShellActions({
        page: "live",
        workspace: {
          runtime: { clearErrorFrom: () => {}, health: null },
          compact: { enter: () => {} },
          conversations: {
            sidebarOpen,
            setSidebarOpen: (next: boolean | ((current: boolean) => boolean)) => {
              sidebarOpen = typeof next === "function" ? next(sidebarOpen) : next;
            },
            selectConversation: () => {},
            selectConversationAt: () => {},
            createConversation: async () => false,
          },
          learning: { actions: { openLearningItem: () => {}, collectDictionaryEntry: async () => {} } },
          selection: { clear: () => {} },
          settings: { update: () => {} },
          chatbox: {
            show: () => {},
            close: () => {
              chatboxCloseCalls += 1;
            },
          },
          onboarding: { restart: () => {} },
        },
        setPage: () => {},
        setSettingsInitialCategory: () => {},
        setSettingsNavigation: () => {},
        openGlobalSearchRef: { current: null },
        chatboxButtonRef: { current: null },
      });

      actions.toggleConversationSidebar();
      return { sidebarOpen, chatboxCloseCalls };
    }

    // Opening at 680px closes chatbox
    assert.deepEqual(runToggle(false, 680), { sidebarOpen: true, chatboxCloseCalls: 1 });
    // Opening at 480px closes chatbox
    assert.deepEqual(runToggle(false, 480), { sidebarOpen: true, chatboxCloseCalls: 1 });
    // Closing at 680px does NOT close chatbox
    assert.deepEqual(runToggle(true, 680), { sidebarOpen: false, chatboxCloseCalls: 0 });
    // Opening at 681px (desktop) does NOT close chatbox
    assert.deepEqual(runToggle(false, 681), { sidebarOpen: true, chatboxCloseCalls: 0 });
  } finally {
    if (originalWindow === undefined) {
      delete (globalThis as Record<string, unknown>).window;
    } else {
      Object.defineProperty(globalThis, "window", {
        value: originalWindow,
        configurable: true,
        writable: true,
      });
    }
  }
});
