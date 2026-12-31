import assert from "node:assert/strict";
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import test from "node:test";

import {
  ACTIVE_SEGMENTED_BUTTON_SELECTOR,
  createSegmentedToggleSliderState,
  syncSegmentedToggleSlider,
  type SegmentedButtonLike,
  type SegmentedGroupLike,
} from "../src/shared/ui/segmented-toggle-slider.ts";
import { updateReducedMotionPreference } from "../src/shared/app-motion.ts";

const desktopDirectory = join(dirname(fileURLToPath(import.meta.url)), "..");
const srcDirectory = join(desktopDirectory, "src");

function createMockGroup(initialActive: SegmentedButtonLike | null, connected = true) {
  const classes = new Set<string>();
  const styleProps = new Map<string, string>();
  let activeButton = initialActive;
  let isConnected = connected;
  const queriedSelectors: string[] = [];

  const group: SegmentedGroupLike = {
    get isConnected() {
      return isConnected;
    },
    classList: {
      add(...tokens: string[]) {
        for (const token of tokens) classes.add(token);
      },
      remove(...tokens: string[]) {
        for (const token of tokens) classes.delete(token);
      },
    },
    style: {
      setProperty(property: string, value: string) {
        styleProps.set(property, value);
      },
    },
    querySelector<T extends SegmentedButtonLike = HTMLButtonElement>(selector: string): T | null {
      queriedSelectors.push(selector);
      return activeButton as T | null;
    },
  };

  return {
    group,
    classes,
    styleProps,
    queriedSelectors,
    setActive(next: SegmentedButtonLike | null) {
      activeButton = next;
    },
    setConnected(next: boolean) {
      isConnected = next;
    },
  };
}

function collectFiles(dir: string, extension: string, output: string[] = []): string[] {
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const fullPath = join(dir, entry.name);
    if (entry.isDirectory()) {
      collectFiles(fullPath, extension, output);
    } else if (entry.name.endsWith(extension)) {
      output.push(fullPath);
    }
  }
  return output;
}

test("ACTIVE_SEGMENTED_BUTTON_SELECTOR matches .active, aria-selected, and aria-pressed buttons", () => {
  assert.match(ACTIVE_SEGMENTED_BUTTON_SELECTOR, /:scope > button\.active/);
  assert.match(ACTIVE_SEGMENTED_BUTTON_SELECTOR, /:scope > button\[aria-selected='true'\]/);
  assert.match(ACTIVE_SEGMENTED_BUTTON_SELECTOR, /:scope > button\[aria-pressed='true'\]/);
});

test("syncSegmentedToggleSlider measures initial active button without sliding, then slides when motion is enabled", () => {
  const buttonA: SegmentedButtonLike = { offsetLeft: 3, offsetTop: 3, offsetWidth: 64, offsetHeight: 36 };
  const buttonB: SegmentedButtonLike = { offsetLeft: 69, offsetTop: 3, offsetWidth: 72, offsetHeight: 36 };
  const mock = createMockGroup(buttonA);
  const state = createSegmentedToggleSliderState();

  // Initial mount: measures and enables slider without sliding animation.
  syncSegmentedToggleSlider(mock.group, state, true, () => false);
  assert.equal(mock.classes.has("has-slider"), true);
  assert.equal(mock.classes.has("is-sliding"), false);
  assert.equal(mock.styleProps.get("--seg-x"), "3px");
  assert.equal(mock.styleProps.get("--seg-y"), "3px");
  assert.equal(mock.styleProps.get("--seg-w"), "64px");
  assert.equal(mock.styleProps.get("--seg-h"), "36px");

  // Switching to button B with motion enabled slides smoothly.
  mock.setActive(buttonB);
  syncSegmentedToggleSlider(mock.group, state, true, () => false);
  assert.equal(mock.classes.has("has-slider"), true);
  assert.equal(mock.classes.has("is-sliding"), true);
  assert.equal(mock.styleProps.get("--seg-x"), "69px");
  assert.equal(mock.styleProps.get("--seg-w"), "72px");

  // Resize or fonts.ready (allowSlide = false) repositions without sliding.
  const resizedB: SegmentedButtonLike = { offsetLeft: 71, offsetTop: 3, offsetWidth: 80, offsetHeight: 36 };
  mock.setActive(resizedB);
  syncSegmentedToggleSlider(mock.group, state, false, () => false);
  assert.equal(mock.classes.has("has-slider"), true);
  assert.equal(mock.classes.has("is-sliding"), false);
  assert.equal(mock.styleProps.get("--seg-x"), "71px");
  assert.equal(mock.styleProps.get("--seg-w"), "80px");
});

test("syncSegmentedToggleSlider snaps without transition when reduced motion is active", () => {
  const buttonA: SegmentedButtonLike = { offsetLeft: 3, offsetTop: 3, offsetWidth: 64, offsetHeight: 36 };
  const buttonB: SegmentedButtonLike = { offsetLeft: 69, offsetTop: 3, offsetWidth: 72, offsetHeight: 36 };
  const buttonC: SegmentedButtonLike = { offsetLeft: 143, offsetTop: 3, offsetWidth: 68, offsetHeight: 36 };
  const mock = createMockGroup(buttonA);
  const state = createSegmentedToggleSliderState();

  // Mount and slide once with motion enabled.
  syncSegmentedToggleSlider(mock.group, state, true, () => false);
  mock.setActive(buttonB);
  syncSegmentedToggleSlider(mock.group, state, true, () => false);
  assert.equal(mock.classes.has("is-sliding"), true);

  // Switch again with reduced motion enabled: must remove is-sliding and snap immediately.
  mock.setActive(buttonC);
  syncSegmentedToggleSlider(mock.group, state, true, () => true);
  assert.equal(mock.classes.has("has-slider"), true);
  assert.equal(mock.classes.has("is-sliding"), false);
  assert.equal(mock.styleProps.get("--seg-x"), "143px");
  assert.equal(mock.styleProps.get("--seg-w"), "68px");
});

test("syncSegmentedToggleSlider respects app-level reduced-motion preference by default", () => {
  const buttonA: SegmentedButtonLike = { offsetLeft: 3, offsetTop: 3, offsetWidth: 50, offsetHeight: 30 };
  const buttonB: SegmentedButtonLike = { offsetLeft: 55, offsetTop: 3, offsetWidth: 60, offsetHeight: 30 };
  const mock = createMockGroup(buttonA);
  const state = createSegmentedToggleSliderState();

  try {
    updateReducedMotionPreference(true);
    syncSegmentedToggleSlider(mock.group, state, true);
    mock.setActive(buttonB);
    syncSegmentedToggleSlider(mock.group, state, true);
    assert.equal(mock.classes.has("has-slider"), true);
    assert.equal(mock.classes.has("is-sliding"), false);
    assert.equal(mock.styleProps.get("--seg-x"), "55px");
  } finally {
    updateReducedMotionPreference(false);
  }
});

test("syncSegmentedToggleSlider clears slider classes when hidden or detached", () => {
  const buttonA: SegmentedButtonLike = { offsetLeft: 3, offsetTop: 3, offsetWidth: 64, offsetHeight: 36 };
  const hiddenButton: SegmentedButtonLike = { offsetLeft: 0, offsetTop: 0, offsetWidth: 0, offsetHeight: 0 };
  const mock = createMockGroup(buttonA);
  const state = createSegmentedToggleSliderState();

  syncSegmentedToggleSlider(mock.group, state, true, () => false);
  assert.equal(mock.classes.has("has-slider"), true);

  mock.setActive(hiddenButton);
  syncSegmentedToggleSlider(mock.group, state, true, () => false);
  assert.equal(mock.classes.has("has-slider"), false);
  assert.equal(mock.classes.has("is-sliding"), false);
  assert.equal(state.measured, false);
});

test("main.tsx does not install global MutationObserver toggle or auto-hide scrollbar engines", () => {
  const mainSource = readFileSync(join(srcDirectory, "main.tsx"), "utf8");
  assert.doesNotMatch(mainSource, /installSegmentedToggleMotion/);
  assert.doesNotMatch(mainSource, /installAutoHideScrollbars/);
  assert.doesNotMatch(mainSource, /segmented-toggle-motion/);
  assert.doesNotMatch(mainSource, /auto-hide-scrollbars/);
  assert.doesNotMatch(mainSource, /MutationObserver/);

  assert.equal(existsSync(join(srcDirectory, "shared", "segmented-toggle-motion.ts")), false);
  assert.equal(existsSync(join(srcDirectory, "shared", "auto-hide-scrollbars.ts")), false);
});

test("all segmented toggle groups across apps/desktop/src use SegmentedToggleGroup", () => {
  const tsxFiles = collectFiles(srcDirectory, ".tsx");
  let usageCount = 0;

  for (const filePath of tsxFiles) {
    if (filePath.endsWith("SegmentedToggleGroup.tsx")) continue;
    const source = readFileSync(filePath, "utf8");
    assert.doesNotMatch(
      source,
      /<div\b[^>]*className=[^>]*\b(?:theme-toggle-group|time-format-toggle-group)\b/,
      `Unexpected raw toggle group <div> in ${filePath}`,
    );
    const matches = source.match(/<SegmentedToggleGroup\b/g);
    if (matches) usageCount += matches.length;
  }

  assert.ok(usageCount >= 18, `Expected at least 18 SegmentedToggleGroup usages, found ${usageCount}`);
});

test("stylesheets use pure CSS scrollbar rules with zero --scrollbar-visibility references", () => {
  const stylesDir = join(srcDirectory, "styles");
  const cssFiles = collectFiles(stylesDir, ".css");
  for (const filePath of cssFiles) {
    const source = readFileSync(filePath, "utf8");
    assert.doesNotMatch(
      source,
      /--scrollbar-visibility/,
      `Unexpected --scrollbar-visibility in ${filePath}`,
    );
  }

  const baseCss = readFileSync(join(stylesDir, "base.css"), "utf8");
  assert.match(baseCss, /@property\s+--scrollbar-thumb-color\s*\{[^}]*syntax:\s*"<color>";[^}]*inherits:\s*true;/);
  assert.match(baseCss, /@property\s+--scrollbar-thumb-inset\s*\{[^}]*syntax:\s*"<length>";[^}]*inherits:\s*true;/);
  assert.match(baseCss, /--scrollbar-thumb-rest:/);
  assert.match(baseCss, /--scrollbar-thumb-color:\s*var\(--scrollbar-thumb-rest\);/);
  assert.match(baseCss, /--scrollbar-thumb-inset:\s*4px;/);
  assert.match(baseCss, /--scrollbar-transition-duration:/);
  assert.match(baseCss, /--scrollbar-thumb-transition:[^;]*--scrollbar-thumb-color[^;]*--scrollbar-thumb-inset/);
  // Universal selectors must NOT declare scrollbar custom properties or transitions.
  assert.doesNotMatch(baseCss, /\*\s*\{[^}]*(?:--scrollbar-thumb-|transition\s*:)/);
  assert.doesNotMatch(baseCss, /\*:hover\s*\{/);
  // Targeted scrollable container selector block drives smooth hover transitions.
  assert.match(baseCss, /:where\([^)]*\.app-scroll-region[^)]*\)\s*\{[^}]*--scrollbar-thumb-color:\s*var\(--scrollbar-thumb-rest\);[^}]*--scrollbar-thumb-inset:\s*4px;[^}]*transition:\s*var\(--scrollbar-thumb-transition\);/);
  assert.match(baseCss, /:where\([^)]*\.app-scroll-region[^)]*\):hover\s*\{[^}]*--scrollbar-thumb-color:\s*var\(--scrollbar-thumb\);[^}]*--scrollbar-thumb-inset:\s*3px;/);
  assert.match(baseCss, /\*::-webkit-scrollbar\s*\{\s*width:\s*12px;\s*height:\s*12px;\s*\}/);
  assert.match(baseCss, /\*::-webkit-scrollbar-thumb\s*\{[^}]*border:\s*var\(--scrollbar-thumb-inset\)\s+solid\s+transparent;[^}]*background-color:\s*var\(--scrollbar-thumb-color\);/);
  assert.match(baseCss, /\*::-webkit-scrollbar-thumb:hover\s*\{[^}]*border-width:\s*2px;/);
  assert.match(baseCss, /\*::-webkit-scrollbar-thumb:active\s*\{[^}]*border-width:\s*2px;/);
  assert.match(baseCss, /@media\s*\(prefers-reduced-motion:\s*reduce\)\s*\{[^}]*--scrollbar-transition-duration:\s*0ms;/);

  const shellCss = readFileSync(join(stylesDir, "layout", "shell.css"), "utf8");
  assert.match(
    shellCss,
    /\.app-shell:has\(\.window-chrome-has-center\)\s+\.app-scroll-region::-webkit-scrollbar-track\s*\{[^}]*margin-top:\s*calc\(var\(--window-chrome-height,\s*54px\)\s*\+\s*6px\);/,
  );

  const compactCss = readFileSync(join(stylesDir, "compact.css"), "utf8");
  assert.match(compactCss, /\.compact-subtitle-stack:is\(\.compact-parallel,\s*\.compact-scrollable\)\s*\{[^}]*--scrollbar-thumb-inset:\s*3px;[^}]*transition:\s*var\(--scrollbar-thumb-transition\);/);
  assert.match(compactCss, /\.compact-subtitle-stack:is\(\.compact-parallel,\s*\.compact-scrollable\):hover\s*\{[^}]*--scrollbar-thumb-inset:\s*2px;/);
  assert.match(compactCss, /\.compact-subtitle-stack:is\(\.compact-parallel,\s*\.compact-scrollable\)::-webkit-scrollbar\s*\{\s*width:\s*10px;\s*height:\s*10px;\s*\}/);
  assert.match(compactCss, /\.compact-subtitle-stack:is\(\.compact-parallel,\s*\.compact-scrollable\)::-webkit-scrollbar-thumb\s*\{[^}]*border:\s*var\(--scrollbar-thumb-inset\)\s+solid\s+transparent;/);
  assert.match(compactCss, /\.compact-subtitle-stack:is\(\.compact-parallel,\s*\.compact-scrollable\)::-webkit-scrollbar-thumb:hover\s*\{[^}]*border-width:\s*1px;/);
  assert.match(compactCss, /\.compact-root-transparent\s+\.compact-subtitle-stack:is\(\.compact-parallel,\s*\.compact-scrollable\)::-webkit-scrollbar-thumb:active/);

  const dictionaryCss = readFileSync(join(stylesDir, "dictionary.css"), "utf8");
  assert.match(dictionaryCss, /\.dictionary-scroll\s*\{[^}]*--scrollbar-thumb-inset:\s*3px;[^}]*transition:\s*var\(--scrollbar-thumb-transition\);/);
  assert.match(dictionaryCss, /\.dictionary-scroll:hover\s*\{[^}]*--scrollbar-thumb-inset:\s*2px;/);
  assert.match(dictionaryCss, /@supports\s+not\s+selector\(::-webkit-scrollbar\)/);
  assert.match(dictionaryCss, /\.dictionary-scroll::-webkit-scrollbar\s*\{\s*width:\s*10px;\s*height:\s*10px;\s*\}/);
  assert.match(dictionaryCss, /\.dictionary-scroll::-webkit-scrollbar-thumb\s*\{[^}]*border:\s*var\(--scrollbar-thumb-inset\)\s+solid\s+transparent;/);
  assert.match(dictionaryCss, /\.dictionary-scroll::-webkit-scrollbar-thumb:hover\s*\{[^}]*border-width:\s*1px;/);
  assert.match(dictionaryCss, /\.dictionary-scroll::-webkit-scrollbar-thumb:active/);

  const chatboxTranslationCss = readFileSync(join(stylesDir, "chatbox", "translation.css"), "utf8");
  assert.match(chatboxTranslationCss, /\.chatbox-text-field\s+textarea\s*\{[^}]*transition:[^}]*var\(--scrollbar-thumb-transition\)/);
  const learningSettingsCss = readFileSync(join(stylesDir, "settings", "learning.css"), "utf8");
  assert.match(learningSettingsCss, /\.learning-field\s+textarea\s*\{[^}]*transition:[^}]*var\(--scrollbar-thumb-transition\)/);
});
