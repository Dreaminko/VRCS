import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import test from "node:test";
import { build } from "esbuild";

const testDirectory = dirname(fileURLToPath(import.meta.url));
const browser = [process.env.PROGRAMFILES, process.env["PROGRAMFILES(X86)"], process.env.LOCALAPPDATA]
  .filter(Boolean)
  .flatMap((root) => [
    join(root, "Google/Chrome/Application/chrome.exe"),
    join(root, "Microsoft/Edge/Application/msedge.exe"),
  ])
  .find(existsSync);

for (const width of [1440, 960, 760]) {
  test(
    `automation editor and blocks keep clean geometry at ${width}px viewport`,
    {
      timeout: 45000,
      skip: !browser && "No installed Chrome or Edge executable was found.",
    },
    async () => {
    const bundle = await build({
      stdin: {
        resolveDir: join(testDirectory, ".."),
        loader: "tsx",
        contents: `
          import React from 'react';
          import { createRoot } from 'react-dom/client';
          import i18next from 'i18next';
          import { initReactI18next } from 'react-i18next';
          import en from './src/i18n/locales/en-US.json';
          import ja from './src/i18n/locales/ja-JP.json';
          import { AutomationEditor } from './src/automation/components/AutomationEditor';
          import './src/styles.css';
          import './src/styles/app-shell.css';

          await i18next.use(initReactI18next).init({
            lng: 'en-US',
            resources: {
              'en-US': { translation: en.translation },
              'ja-JP': { translation: ja.translation },
            },
          });

          window.requestAnimationFrame = (cb) => window.setTimeout(() => cb(performance.now()), 16);
          window.cancelAnimationFrame = (id) => window.clearTimeout(id);

          const rule = {
            id: 'rule_1',
            name: 'EN World Auto Translate to Chinese',
            icon: 'languages',
            color: 'blue',
            enabled: true,
            sort_order: 0,
            created_at: '2026-01-01T00:00:00Z',
            updated_at: '2026-01-01T00:00:00Z',
            definition: {
              format_version: 1,
              notify_on_success: true,
              trigger: {
                type: 'vrchat.world_entered',
                cooldown_ms: 1500,
                stop_propagation_on_match: false,
                combinator: 'all',
                conditions: [],
              },
              blocks: [],
              flows: [
                {
                  id: 'flow_1',
                  x: 40,
                  y: 40,
                  disabled: false,
                  trigger: {
                    type: 'vrchat.world_entered',
                    cooldown_ms: 1500,
                    stop_propagation_on_match: false,
                    combinator: 'all',
                    conditions: [
                      { field: 'world_name', operator: 'contains', value: 'EN', case_sensitive: false },
                      { field: 'muted', operator: 'is_false', value: false, case_sensitive: false },
                      { field: 'member_count', operator: 'gte', value: 4, case_sensitive: false },
                    ],
                  },
                  blocks: [
                    {
                      id: 'blk_override',
                      type: 'set_language_override',
                      disabled: false,
                      translation_mode: 'automatic',
                      speaker_target_language: 'zh-Hans',
                      microphone_target_language: null,
                      speaker_recognition_languages: ['ja', 'en'],
                    },
                    {
                      id: 'blk_osc_param',
                      type: 'send_osc_parameter',
                      disabled: false,
                      parameter: 'TranslatorActive',
                      value_type: 'bool',
                      value: 'true',
                    },
                    {
                      id: 'blk_glossary',
                      type: 'set_glossary_source_enabled',
                      disabled: false,
                      source_id: '',
                      enabled: true,
                    },
                    {
                      id: 'blk_if',
                      type: 'if_else',
                      disabled: false,
                      combinator: 'all',
                      conditions: [
                        { field: 'previous_world_name', operator: 'contains_any', value: ['JP', 'Japan'], case_sensitive: true },
                      ],
                      then_blocks: [
                        {
                          id: 'blk_nested_override',
                          type: 'set_language_override',
                          disabled: false,
                          translation_mode: 'manual',
                          speaker_target_language: 'en',
                          microphone_target_language: null,
                          speaker_recognition_languages: null,
                        },
                      ],
                      else_blocks: [],
                    },
                  ],
                },
                {
                  id: 'flow_2',
                  x: 508,
                  y: 40,
                  disabled: false,
                  trigger: {
                    type: 'vrchat.mute_changed',
                    cooldown_ms: 1500,
                    stop_propagation_on_match: false,
                    combinator: 'all',
                    conditions: [],
                  },
                  blocks: [],
                },
              ],
            },
          };

          const noopAsync = async () => rule;
          const noopRun = async () => ({
            id: 'run_1',
            automation_id: 'rule_1',
            trigger_type: 'vrchat.mute_changed',
            status: 'succeeded',
            dry_run: true,
            started_at: '2026-01-01T00:00:00Z',
            finished_at: '2026-01-01T00:00:00Z',
            context: { world_name: 'Test', muted: false, member_count: 2, member_names: [] },
            trace: [{ block_id: 'trigger:flow_2', status: 'matched', detail: null }],
            error: null,
          });

          const root = createRoot(document.getElementById('root'));
          root.render(
            <div className="app-shell">
              <div className="window-chrome window-chrome-has-center" />
              <div className="app-scroll-region app-scroll-region-automation">
                <div className="workspace-automation">
                  <AutomationEditor
                    rule={rule}
                    presets={[{ id: 'p1', name: 'Preset 1', translation_mode: 'automatic', speaker_target_language: 'zh-Hans', microphone_target_language: 'en', speaker_recognition_languages: [] }]}
                    glossarySources={[]}
                    liveContext={null}
                    vrOverlayEnabled={true}
                    onToggleWristMenu={() => {}}
                    onBack={() => {}}
                    onSave={noopAsync}
                    onRunNow={noopRun}
                    onTest={noopRun}
                    onLoadRuns={async () => []}
                  />
                </div>
              </div>
            </div>
          );

          const check = (cond, msg) => { if (!cond) throw new Error(msg); };
          const settle = (ms = 40) => new Promise((r) => setTimeout(r, ms));
          const rect = (el) => el.getBoundingClientRect();
          const sameRow = (a, b, msg) => check(Math.abs(rect(a).top - rect(b).top) <= 2, msg);

          try {
            await settle(280);

            // 1. Left header auto-expands to show full title without clipping on desktop, and wraps cleanly on narrow screens
            const headerLeft = document.querySelector('.automation-editor-header-left');
            const headerRight = document.querySelector('.automation-editor-header-actions');
            const titleInput = document.querySelector('.automation-title-input');
            if (${width} > 860) {
              check(Math.abs(rect(headerLeft).height - rect(headerRight).height) <= 1,
                'Left and right header islands share identical height: ' + rect(headerLeft).height + ' vs ' + rect(headerRight).height);
              check(rect(headerLeft).right < rect(headerRight).left, 'Header islands do not overlap at ' + ${width} + 'px');
              if (${width} >= 1200) {
                check(titleInput.scrollWidth <= titleInput.clientWidth + 2,
                  'Full title "EN World Auto Translate to Chinese" fits without clipping: scrollWidth=' + titleInput.scrollWidth + ', clientWidth=' + titleInput.clientWidth);
              }
            } else {
              check(rect(headerRight).top >= rect(headerLeft).bottom - 1,
                'Header wraps cleanly onto 2 rows at ' + ${width} + 'px');
            }

            // 2. Condition cards: delete button stays on row 1 right; text input and Aa button share row 2
            const condCards = [...document.querySelectorAll('.automation-condition-card')];
            check(condCards.length === 4, 'Expected 4 condition cards');
            for (const card of [condCards[0], condCards[3]]) {
              const head = card.querySelector('.automation-condition-head');
              const pill = head.querySelector('.automation-cond-field-pill');
              const removeBtn = head.querySelector('.automation-cond-remove');
              const input = card.querySelector('.automation-condition-value-row .automation-text-input');
              const caseBtn = card.querySelector('.automation-condition-value-row .automation-case-btn');
              sameRow(pill, removeBtn, 'Condition field pill and delete button stay on row 1');
              sameRow(input, caseBtn, 'Condition text input and Aa case-sensitive button stay on row 2 together');
              check(rect(input).top >= rect(head).bottom - 1, 'Value row sits cleanly below condition head');
              check(rect(input).width > 240, 'Condition input gets generous width (' + rect(input).width + 'px)');
            }
            // Bool and inline number conditions remain compact single-row cards
            for (const compactCard of [condCards[1], condCards[2]]) {
              check(!compactCard.querySelector('.automation-condition-value-row'), 'Compact bool/number condition has no extra row');
              const pill = compactCard.querySelector('.automation-cond-field-pill');
              const removeBtn = compactCard.querySelector('.automation-cond-remove');
              sameRow(pill, removeBtn, 'Compact condition stays on a single row');
            }

            // 3. Override Translation Languages renders as 2x2 grid at root with equal-height controls, and 1-col when nested
            const grids = [...document.querySelectorAll('.automation-override-grid')];
            const rootFields = [...grids[0].children];
            sameRow(rootFields[0], rootFields[1], 'Root Override Translation Languages forms 2 columns on row 1');
            sameRow(rootFields[2], rootFields[3], 'Root Override Translation Languages forms 2 columns on row 2');
            const micTrigger = rootFields[2].querySelector('.dropdown-trigger');
            const asrInput = rootFields[3].querySelector('.automation-text-input');
            check(Math.abs(rect(micTrigger).height - rect(asrInput).height) <= 1,
              'ASR text input height matches compact dropdown height (' + rect(asrInput).height + ' vs ' + rect(micTrigger).height + ')');
            const nestedFields = [...grids[1].children];
            check(rect(nestedFields[1]).top > rect(nestedFields[0]).bottom,
              'Nested Override Translation Languages degrades cleanly to 1 column');

            // 4. Send Avatar OSC Parameter uses full-width row 1 input and aligned row 2 type/value controls
            const oscBody = document.querySelector('.automation-osc-param-body');
            const oscParamInput = oscBody.querySelector('.automation-text-input.wide');
            const oscRow = oscBody.querySelector('.automation-pill-sentence');
            check(Math.abs(rect(oscParamInput).width - rect(oscBody).width) <= 2,
              'OSC parameter input spans full block width: ' + rect(oscParamInput).width + ' vs ' + rect(oscBody).width);
            check(rect(oscRow).top >= rect(oscParamInput).bottom, 'OSC type/value row sits below parameter input');

            // 5. Empty glossary note sits below pill sentence and preserves right-aligned segmented toggle
            const glossaryStack = document.querySelectorAll('.automation-stack-body')[0];
            const glossaryToggle = glossaryStack.querySelector('.automation-segmented-compact');
            const glossaryNote = glossaryStack.querySelector('.automation-inline-note');
            check(rect(glossaryNote).top >= rect(glossaryToggle).bottom, 'Empty glossary note renders below controls');
            check(Math.abs(rect(glossaryToggle).right - rect(glossaryStack).right) <= 2, 'Glossary Enable/Disable stays right-aligned');

            // 6. Open AI drawer -> underlying library gets covered/inert and AI header title stays single-line with model pill
            headerRight.querySelector('button').click();
            await settle();
            const library = document.querySelector('.automation-library');
            const aiDrawer = document.querySelector('.automation-ai-drawer');
            check(library.classList.contains('is-covered') && library.inert, 'Underlying library is inert and covered when AI drawer opens');
            if (${width} <= 860) {
              check(rect(aiDrawer).top >= rect(headerRight).bottom - 2,
                'AI drawer clears the wrapped 2-row header on narrow viewports (' + rect(aiDrawer).top + ' vs ' + rect(headerRight).bottom + ')');
            }

            // Trigger an AI message so the model pill ("deepseek-v4.1-flash-preview") renders next to the title
            const aiTextarea = aiDrawer.querySelector('.automation-ai-textarea');
            const nativeSetter = Object.getOwnPropertyDescriptor(window.HTMLTextAreaElement.prototype, 'value').set;
            nativeSetter.call(aiTextarea, 'Translate EN worlds');
            aiTextarea.dispatchEvent(new Event('input', { bubbles: true }));
            await settle();
            aiDrawer.querySelector('.automation-ai-send-btn').click();
            await settle();
            await settle();

            const aiTitleText = aiDrawer.querySelector('.automation-drawer-title-text');
            const aiModelPill = aiDrawer.querySelector('.automation-ai-model-pill');
            check(Boolean(aiModelPill), 'AI model pill rendered after chat turn');
            check(rect(aiTitleText).height <= 24, 'AI drawer title stays on a single line alongside model pill in en-US (' + rect(aiTitleText).height + 'px)');
            sameRow(aiTitleText, aiModelPill, 'AI title and model pill stay aligned on the same row');
            check(rect(aiTitleText).right <= rect(aiModelPill).left, 'AI title does not overlap model pill');

            // Switch to Japanese and trigger simulation trace badge on flow_2 hat to verify truncation without tool collision
            await i18next.changeLanguage('ja-JP');
            headerRight.querySelectorAll('button')[2].click(); // Run -> populates simResult with trace badge on trigger:flow_2
            await settle();
            await settle();
            check(rect(aiTitleText).height <= 24, 'AI drawer title stays on a single line alongside model pill in ja-JP');
            if (${width} > 860) {
              check(rect(headerLeft).right < rect(headerRight).left,
                'Header islands stay on one row without overlapping even in ja-JP at ' + ${width} + 'px');
              check(rect(aiDrawer).top >= rect(headerRight).bottom - 2,
                'AI drawer sits below single-row header in ja-JP at ' + ${width} + 'px');
            }
            const flow2Hat = document.querySelectorAll('.automation-flow-hat')[1];
            const hatMain = flow2Hat.querySelector('.automation-flow-hat-main');
            const hatTools = flow2Hat.querySelector('.automation-flow-hat-tools');
            const eventPill = hatMain.querySelector('.automation-trigger-event-pill');
            check(rect(eventPill).right <= rect(hatTools).left, 'Japanese trigger pill + trace badge do not collide with flow hat tools');

            root.unmount();

            // 7. Also verify AutomationWorkspace gallery truncates long Undo button and long Live Context world names cleanly
            const { AutomationWorkspace } = await import('./src/automation/components/AutomationWorkspace');
            await i18next.changeLanguage('en-US');
            const galleryRoot = createRoot(document.getElementById('root'));
            galleryRoot.render(
              <div className="workspace-automation">
                <AutomationWorkspace active={true} presets={[]} glossarySources={[]} health={null} />
              </div>
            );
            await settle(280);
            const undoBtn = document.querySelector('.automation-undo-btn');
            const worldChip = document.querySelector('.automation-context-chip');
            const worldStrong = worldChip.querySelector('strong');
            check(rect(undoBtn).width <= 261, 'Undo button is capped at 260px (' + rect(undoBtn).width + 'px)');
            check(rect(worldStrong).width <= 261, 'Context world name strong is capped at 260px (' + rect(worldStrong).width + 'px)');
            check(rect(worldChip).height <= 34, 'Context chip remains a single-line pill (' + rect(worldChip).height + 'px)');
            galleryRoot.unmount();

            document.getElementById('result').textContent = 'PASS';
          } catch (error) {
            document.getElementById('result').textContent = 'FAIL: ' + (error && error.stack ? error.stack : error);
          }
        `,
      },
        plugins: [
          {
            name: "automation-api-stub",
            setup(b) {
              b.onResolve({ filter: /(\.\.|\.\/)\/api$|\.\.\/api$|\.\/api$/ }, () => ({
                path: "automation-api",
                namespace: "stub",
              }));
              b.onLoad({ filter: /^automation-api$/, namespace: "stub" }, () => ({
                contents: `
                  export const automationApi = {
                    aiChat: async () => ({ reply: 'ok', model: 'deepseek-v4.1-flash-preview', draft: null, summary: null }),
                    list: async () => ({
                      automations: [],
                      paused: false,
                      undo: { automation_id: 'r1', automation_name: 'EN World Auto Translate to Simplified Chinese With Very Long Title For Testing', executed_at: '2026-01-01T00:00:00Z' },
                      context: {
                        world_name: '[JP/EN] Chill Night Rooftop Bar & Late Night Study Lounge v2.4.1 — Public Instance',
                        world_region: 'jp',
                        muted: false,
                        member_count: 12,
                        member_names: [],
                      },
                    }),
                  };
                `,
              }));
              b.onResolve({ filter: /useCoreEventStream$/ }, () => ({
                path: "core-events",
                namespace: "stub",
              }));
              b.onLoad({ filter: /^core-events$/, namespace: "stub" }, () => ({
                contents: `export const subscribeCoreAutomationExecuted = () => () => {};`,
              }));
            },
          },
        ],
      bundle: true,
      write: false,
      outfile: "automation-layout-test.js",
      format: "esm",
      platform: "browser",
      jsx: "automatic",
      define: { "import.meta.env.VITE_VRCS_SESSION_TOKEN": '""' },
    });

    const directory = mkdtempSync(join(testDirectory, ".automation-layout-browser-"));
    try {
      const html = join(directory, "test.html");
      const content = join(directory, "content.html");
      const javascript = bundle.outputFiles.find((file) => file.path.endsWith(".js")).text;
      const stylesheet = bundle.outputFiles.find((file) => file.path.endsWith(".css")).text;
      const errorCapture =
        '<script>const result = document.getElementById("result"); const reportError = message => { result.textContent = "FAIL: " + message; }; window.addEventListener("error", event => reportError(event.message)); window.addEventListener("unhandledrejection", event => reportError(String(event.reason))); new MutationObserver(() => parent.postMessage(result.textContent, "*")).observe(result, { childList: true });</script>';
      writeFileSync(
        content,
        "<style>" +
          stylesheet +
          '</style><div id="root" style="width:100vw;height:100vh"></div><pre id="result">PENDING</pre>' +
          errorCapture +
          '<script type="module">' +
          javascript.replace(/<\/script/gi, "<\\/script") +
          "</script>",
      );
        writeFileSync(
          html,
          '<iframe src="content.html" style="display:block;border:0;width:' +
            width +
            'px;height:900px"></iframe><pre id="result">PENDING</pre>' +
            '<script>window.addEventListener("message", event => { if (event.source === document.querySelector("iframe").contentWindow) document.getElementById("result").textContent = event.data; });</script>',
        );
        const result = spawnSync(
          browser,
          [
            "--headless=new",
            "--no-sandbox",
            "--dump-dom",
            "--virtual-time-budget=10000",
            "--disable-gpu",
            "--no-first-run",
            "--disable-background-networking",
            "--disable-extensions",
            "--window-size=" + width + ",900",
            "--user-data-dir=" + join(directory, "profile"),
            pathToFileURL(html).href,
          ],
          { encoding: "utf8", timeout: 30000, maxBuffer: 8 * 1024 * 1024 },
        );
        assert.ifError(result.error);
        assert.equal(result.status, 0, result.stderr);
        const report = result.stdout.match(/<pre id="result">([^<]*)<\/pre>/)?.[1];
        assert.equal(report, "PASS", report || result.stderr);
      } finally {
        rmSync(directory, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
      }
    },
  );
}
