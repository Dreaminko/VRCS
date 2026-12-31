import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { dirname, join, relative } from "node:path";
import { fileURLToPath } from "node:url";
import test from "node:test";

const desktopDirectory = join(dirname(fileURLToPath(import.meta.url)), "..");
const srcDirectory = join(desktopDirectory, "src");

function collectCssFiles(directory: string, output: string[] = []): string[] {
  for (const entry of readdirSync(directory, { withFileTypes: true })) {
    const fullPath = join(directory, entry.name);
    if (entry.isDirectory()) {
      collectCssFiles(fullPath, output);
    } else if (entry.name.endsWith(".css")) {
      output.push(fullPath);
    }
  }
  return output;
}

test("no :disabled stylesheet rule applies cursor: wait without [aria-busy='true']", () => {
  const violations: string[] = [];

  for (const filePath of collectCssFiles(srcDirectory)) {
    const source = readFileSync(filePath, "utf8").replace(/\/\*[\s\S]*?\*\//g, "");
    const rulePattern = /([^{}]+)\{([^{}]+)\}/g;
    for (const match of source.matchAll(rulePattern)) {
      const selector = match[1].trim().replace(/\s+/g, " ");
      const body = match[2];
      if (!/\bcursor\s*:\s*wait\b/i.test(body)) continue;
      for (const part of selector.split(",")) {
        const trimmed = part.trim();
        if (/:disabled\b/.test(trimmed) && !/\[aria-busy=["']true["']\]/.test(trimmed)) {
          violations.push(`${relative(desktopDirectory, filePath)} :: ${trimmed}`);
        }
      }
    }
  }

  assert.deepEqual(
    violations,
    [],
    `Found :disabled rules setting cursor: wait without [aria-busy="true"]:\n${violations.join("\n")}`,
  );
});

test("global button and switch primitives use not-allowed when disabled and wait only when aria-busy", () => {
  const buttonsCss = readFileSync(join(srcDirectory, "styles", "primitives", "buttons.css"), "utf8");
  const controlsCss = readFileSync(join(srcDirectory, "styles", "settings", "controls.css"), "utf8");
  const apiCss = readFileSync(join(srcDirectory, "styles", "settings", "api.css"), "utf8");

  assert.match(buttonsCss, /\.secondary-button:disabled\s*\{[^}]*cursor:\s*not-allowed;/);
  assert.match(buttonsCss, /\.model-download-button:disabled,\s*\.model-delete-button:disabled\s*\{[^}]*opacity:\s*0\.45;\s*cursor:\s*not-allowed;/);
  assert.match(
    buttonsCss,
    /:is\(\.secondary-button,\s*\.primary-button,\s*\.anki-button,\s*\.model-download-button,\s*\.model-delete-button\):disabled\[aria-busy="true"\]\s*\{[^}]*cursor:\s*wait;/,
  );

  assert.match(controlsCss, /\.settings-switch-button:disabled\s*\{[^}]*cursor:\s*not-allowed;/);
  assert.match(controlsCss, /\.settings-switch-button:disabled\[aria-busy="true"\]\s*\{[^}]*cursor:\s*wait;/);
  assert.match(apiCss, /\.api-profile-capability-row\.required\s+\.api-profile-capability-switch:disabled\s*\{[^}]*cursor:\s*default;/);
});

test("component stylesheets default disabled controls to not-allowed and scope wait to aria-busy", () => {
  const checks: Array<[string, RegExp[]]> = [
    [
      "styles/components/global-search.css",
      [
        /\.global-search-ai-send-btn:disabled\s*\{[^}]*cursor:\s*not-allowed;/,
        /\.global-search-ai-send-btn:disabled\[aria-busy="true"\]\s*\{[^}]*cursor:\s*wait;/,
        /\.global-search-ai-trigger:disabled\s*\{[^}]*cursor:\s*not-allowed;/,
        /\.global-search-ai-trigger:disabled\[aria-busy="true"\]\s*\{[^}]*cursor:\s*wait;/,
        /\.global-search-ai-btn:disabled\s*\{[^}]*cursor:\s*not-allowed;/,
        /\.global-search-ai-btn:disabled\[aria-busy="true"\]\s*\{[^}]*cursor:\s*wait;/,
      ],
    ],
    [
      "styles/settings/dictionary-debug.css",
      [
        /\.dictionary-source-row\s*>\s*button:disabled\s*\{[^}]*cursor:\s*not-allowed;/,
        /\.dictionary-source-row\s*>\s*button:disabled\[aria-busy="true"\]\s*\{[^}]*cursor:\s*wait;/,
      ],
    ],
    [
      "styles/components/selection-tools.css",
      [
        /\.selection-ai-quick-actions\s+button:disabled\s*\{[^}]*cursor:\s*not-allowed;/,
        /\.selection-ai-quick-actions\s+button:disabled\[aria-busy="true"\]\s*\{[^}]*cursor:\s*wait;/,
      ],
    ],
    [
      "styles/components/subtitle-context-menu.css",
      [
        /\.subtitle-context-menu\s*>\s*button:disabled\s*\{[^}]*cursor:\s*not-allowed;/,
        /\.subtitle-context-menu\s*>\s*button:disabled\[aria-busy="true"\]\s*\{[^}]*cursor:\s*wait;/,
      ],
    ],
    [
      "styles/layout/live-view.css",
      [
        /\.translation-action:disabled\s*\{[^}]*cursor:\s*not-allowed;/,
        /\.translation-action:disabled\[aria-busy="true"\]\s*\{[^}]*cursor:\s*wait;/,
        /\.subtitle-anki-send:disabled\s*\{[^}]*cursor:\s*not-allowed;/,
        /\.subtitle-anki-send:disabled\[aria-busy="true"\]\s*\{[^}]*cursor:\s*wait;/,
      ],
    ],
    [
      "styles/chatbox/quick-compose.css",
      [
        /\.chatbox-quick-input\s+textarea:disabled\s*\{[^}]*cursor:\s*not-allowed;/,
        /\.chatbox-quick-input\s+textarea:disabled\[aria-busy="true"\]\s*\{[^}]*cursor:\s*wait;/,
      ],
    ],
    [
      "lan-display/lan-display.css",
      [
        /\.older-btn:disabled\s*\{[^}]*cursor:\s*not-allowed;/,
        /\.older-btn:disabled\[aria-busy="true"\]\s*\{[^}]*cursor:\s*wait;/,
        /\.meta-action-btn:disabled\s*\{[^}]*cursor:\s*not-allowed;/,
        /\.meta-action-btn:disabled\[aria-busy="true"\]\s*\{[^}]*cursor:\s*wait;/,
        /\.chatbox-quick-input\s+textarea:disabled\s*\{[^}]*cursor:\s*not-allowed;/,
        /\.chatbox-quick-input\s+textarea:disabled\[aria-busy="true"\]\s*\{[^}]*cursor:\s*wait;/,
      ],
    ],
  ];

  for (const [relativePath, patterns] of checks) {
    const css = readFileSync(join(srcDirectory, relativePath), "utf8");
    for (const pattern of patterns) {
      assert.match(css, pattern, `${relativePath} did not match ${pattern}`);
    }
  }
});
