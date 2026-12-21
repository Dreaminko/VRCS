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

test("All six dialog, confirm, and undo guard flows protect edits and data end-to-end", {
  timeout: 45000,
  skip: !browser && "Chrome or Edge is required",
}, async () => {
  const bundle = await build({
    stdin: {
      resolveDir: join(testDirectory, ".."),
      loader: "tsx",
      contents: String.raw`
        import React, { useRef, useState } from "react";
        import { createRoot } from "react-dom/client";
        import i18next from "i18next";
        import { initReactI18next } from "react-i18next";
        import en from "./src/i18n/locales/en-US.json";
        import { UndoToastProvider } from "./src/shared/ui/UndoToast";
        import { ModelSelectionField } from "./src/settings/api/ModelSelectionField";
        import { TranslationEnhancementSettings } from "./src/settings/translation/TranslationEnhancementSettings";
        import { WristMenuCustomizer } from "./src/settings/sections/WristMenuCustomizer";
        import { GlossaryEntryTable } from "./src/settings/glossary/GlossaryEntryTable";
        import { LearningLanguagePresetField } from "./src/learning/components/LearningLanguagePresetField";
        import { GlobalSearchHomeView } from "./src/search/GlobalSearchHomeView";
        import { useGlobalSearchRecents } from "./src/search/useGlobalSearchRecents";
        import { recordRecentSearchItem } from "./src/search/recent-items";
        import { DEFAULT_WRIST_MENU_ITEMS } from "./src/settings/vr-overlay-settings";
        import { glossaryEntryDraft } from "./src/settings/glossary/glossary-utils";
        import "./src/styles.css";
        import "./src/styles/app-shell.css";
        import "./src/styles/settings.css";

        await i18next.use(initReactI18next).init({
          lng: "en-US",
          resources: { "en-US": { translation: en.translation } },
        });

        const PROFILES = [
          {
            id: "openai-1",
            name: "OpenAI",
            provider: "openai",
            provider_display_name: "OpenAI",
            enabled_capabilities: ["text_generation", "text_translation", "image_understanding"],
            credential: { configured: true },
            status: "ready",
            capabilities: {
              requires_api_key: true,
              supports_model_listing: true,
              supports_text_generation: true,
              supported_languages: [],
            },
          },
        ];

        const CUSTOM_PROMPT = "Custom system prompt with 100% bespoke instructions.{glossary}{context}";
        const CUSTOM_WRIST_ITEMS = ["capture", "wrist"];

        // Seed recent search items in localStorage before mounting hook.
        window.localStorage.clear();
        let seeded = [];
        seeded = recordRecentSearchItem(seeded, {
          key: "conv:alpha",
          kind: "conversation",
          conversationId: "alpha",
          title: "Alpha Session",
        });
        seeded = recordRecentSearchItem(seeded, {
          key: "conv:beta",
          kind: "conversation",
          conversationId: "beta",
          title: "Beta Session",
        });

        function Harness() {
          const [modelValue, setModelValue] = useState({
            backend: "api",
            profile_id: "openai-1",
            model: "gpt-4o",
            use_default_model: true,
          });
          const [modelChanges, setModelChanges] = useState(0);

          const [promptText, setPromptText] = useState(CUSTOM_PROMPT);

          const [wristItems, setWristItems] = useState(CUSTOM_WRIST_ITEMS);
          const wristDraft = {
            vr_overlay: {
              backend: "openxr",
              wrist: { enabled: true },
              headset: { enabled: true },
              wrist_menu: { items: wristItems, opacity: 1 },
            },
            osc: { enabled: false, mute_sync_enabled: false },
            ocr: { enabled: false, master_enabled: false, hand_gesture_enabled: false },
            unitext: { enabled: false, send_port: 9000, receive_port: 9001 },
            translation: { mode: "manual" },
            vision: { enabled: false, vr_enabled: false },
            features: { ocr: false, visual_question_answering: false, vrchat_network: false },
          };

          const fileInputRef = useRef(null);
          const [glossaryEntries, setGlossaryEntries] = useState(() => [
            { ...glossaryEntryDraft(), rowId: "r1", source: "AlphaTerm", targets: { "zh-Hans": "甲" } },
            { ...glossaryEntryDraft(), rowId: "r2", source: "BetaTerm", targets: { "zh-Hans": "乙" } },
            { ...glossaryEntryDraft(), rowId: "r3", source: "GammaTerm", targets: { "zh-Hans": "丙" } },
          ]);

          const [learningLangs, setLearningLangs] = useState(["ja", "en", "ko"]);
          const [learningDefault, setLearningDefault] = useState("ja");

          const recents = useGlobalSearchRecents(true);

          window.__state = {
            getModelChanges: () => modelChanges,
            getPromptText: () => promptText,
            getWristItems: () => wristItems,
            getGlossarySources: () => glossaryEntries.map((e) => e.source),
            getLearningState: () => ({ languages: learningLangs, defaultLanguage: learningDefault }),
            getRecents: () => recents.recentItems.map((i) => i.key),
            pushRecent: (item) => recents.pushRecent(item),
          };

          return (
              <div className="settings-surface" style={{ padding: 20, display: "grid", gap: 16 }}>
                <section data-testid="flow-model">
                  <ModelSelectionField
                    label="Translation Model"
                    value={modelValue}
                    fallback={{ backend: "api", profile_id: "openai-1", model: "gpt-4o" }}
                    profiles={PROFILES}
                    capability="text_translation"
                    onChange={(next) => {
                      setModelValue(next);
                      setModelChanges((c) => c + 1);
                    }}
                  />
                </section>

                <section data-testid="flow-prompt">
                  <TranslationEnhancementSettings
                    translation={{
                      prompt: {
                        system_prompt: promptText,
                        context_enabled: false,
                        include_speaker: true,
                        include_microphone: true,
                        include_chatbox: false,
                        max_messages: 6,
                        max_chars: 1200,
                      },
                    }}
                    preferredTarget="en"
                    localContextOnly={false}
                    disabled={false}
                    onChange={(patch) => {
                      if (typeof patch.system_prompt === "string") setPromptText(patch.system_prompt);
                    }}
                  />
                </section>

                <section data-testid="flow-wrist">
                  <WristMenuCustomizer
                    draft={wristDraft}
                    os="windows"
                    onChange={(items) => setWristItems(items)}
                  />
                </section>

                <section data-testid="flow-glossary">
                  <GlossaryEntryTable
                    entries={glossaryEntries}
                    targetLanguages={["zh-Hans"]}
                    fileInputRef={fileInputRef}
                    saving={false}
                    showValidation={false}
                    onChange={setGlossaryEntries}
                  />
                </section>

                <section data-testid="flow-learning">
                  <LearningLanguagePresetField
                    label="Source languages"
                    languages={learningLangs}
                    defaultLanguage={learningDefault}
                    fallbackValue="auto"
                    fallbackLabel="Auto detect"
                    onChange={(nextLangs, nextDefault) => {
                      setLearningLangs(nextLangs);
                      setLearningDefault(nextDefault);
                    }}
                  />
                </section>

                <section data-testid="flow-recents">
                  <GlobalSearchHomeView
                    visibleRecents={recents.recentItems}
                    clearingRecents={recents.clearingRecents}
                    conversationMap={new Map()}
                    discoverEntries={[]}
                    activeActionId={null}
                    onClearRecents={recents.clearRecents}
                    onActivateRecent={() => {}}
                    onSelectDiscoverTab={() => {}}
                  />
                </section>
              </div>
          );
        }

        const root = createRoot(document.getElementById("root"));
        root.render(<UndoToastProvider><Harness /></UndoToastProvider>);

        const tick = (ms = 30) => new Promise((resolve) => setTimeout(resolve, ms));
        const wait = async (predicate, label, timeoutMs = 4000) => {
          const start = Date.now();
          while (Date.now() - start < timeoutMs) {
            const value = predicate();
            if (value) return value;
            await tick(25);
          }
          throw new Error("Timed out waiting for: " + label);
        };
        const check = (cond, msg) => {
          if (!cond) throw new Error(msg);
        };
        const dialogByLabel = (label) => document.querySelector('[role="dialog"][aria-label="' + label + '"]');
        const confirmButtons = (dialog) => [...dialog.querySelectorAll(".settings-inline-actions button")];

        (async () => {
          try {
            // 1. ModelSelectionField: clean close vs dirty discard guard
            const editBtn = await wait(
              () => document.querySelector('[data-testid="flow-model"] .model-selection-change'),
              "model edit button",
            );
            editBtn.focus();
            editBtn.click();
            const modelDialog = await wait(() => dialogByLabel("Translation Model"), "model dialog open");

            // Clean cancel closes immediately without discard confirmation.
            const cancelBtn = [...modelDialog.querySelectorAll("button")].find((b) => b.textContent.trim() === "Cancel");
            cancelBtn.click();
            await wait(() => !dialogByLabel("Translation Model"), "clean model dialog close");
            check(!dialogByLabel("Discard changes"), "clean close must not open discard confirmation");

            // Reopen, edit source to Independent (dirty), then test Escape, Cancel, and Discard.
            editBtn.focus();
            editBtn.click();
            const modelDialog2 = await wait(() => dialogByLabel("Translation Model"), "model dialog reopen");
            const independentBtn = [...modelDialog2.querySelectorAll("button")].find((b) => b.textContent.trim() === "Independent");
            independentBtn.click();
            await tick(40);

            // Press Escape -> discard confirm opens.
            document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
            const discardDialog1 = await wait(() => dialogByLabel("Discard changes"), "discard confirm on Escape");
            confirmButtons(discardDialog1)[0].click(); // Cancel discard
            await wait(() => !dialogByLabel("Discard changes"), "discard confirm closes on cancel");
            check(Boolean(dialogByLabel("Translation Model")), "model dialog stays open after canceling discard");

            // Click backdrop -> discard confirm opens -> cancel keeps dialog open.
            const backdrop = document.querySelector(".api-profile-dialog-backdrop");
            backdrop.dispatchEvent(new MouseEvent("mousedown", { bubbles: true }));
            backdrop.dispatchEvent(new MouseEvent("click", { bubbles: true }));
            const discardDialogBackdrop = await wait(() => dialogByLabel("Discard changes"), "discard confirm on backdrop");
            confirmButtons(discardDialogBackdrop)[0].click();
            await wait(() => !dialogByLabel("Discard changes"), "discard confirm closes on backdrop cancel");
            check(Boolean(dialogByLabel("Translation Model")), "model dialog stays open after backdrop cancel");

            // Click Cancel button -> discard confirm opens -> confirm discard closes dialog & restores focus.
            const cancelBtn2 = [...dialogByLabel("Translation Model").querySelectorAll("button")].find((b) => b.textContent.trim() === "Cancel");
            cancelBtn2.click();
            const discardDialog2 = await wait(() => dialogByLabel("Discard changes"), "discard confirm on Cancel");
            confirmButtons(discardDialog2)[1].click(); // Confirm discard
            await wait(() => !dialogByLabel("Translation Model"), "model dialog closes on discard confirm");
            await wait(() => document.activeElement === editBtn, "focus restored to model edit trigger");
            check(window.__state.getModelChanges() === 0, "discard must not call onChange");

            // 2. TranslationEnhancementSettings: Restore default confirm guard
            const restorePromptBtn = [...document.querySelectorAll('[data-testid="flow-prompt"] button')]
              .find((b) => b.textContent.includes("Restore default"));
            restorePromptBtn.focus();
            restorePromptBtn.click();
            const promptConfirm = await wait(() => dialogByLabel("Restore default"), "restore prompt confirm");
            confirmButtons(promptConfirm)[0].click(); // Cancel
            await wait(() => !dialogByLabel("Restore default"), "prompt confirm cancel closes");
            check(window.__state.getPromptText() === CUSTOM_PROMPT, "canceling restore prompt preserves custom prompt");
            await wait(() => document.activeElement === restorePromptBtn, "focus restored to restore prompt button");

            restorePromptBtn.click();
            const promptConfirm2 = await wait(() => dialogByLabel("Restore default"), "restore prompt confirm 2");
            confirmButtons(promptConfirm2)[1].click(); // Confirm
            await wait(() => !dialogByLabel("Restore default"), "prompt confirm closes after restore");
            check(window.__state.getPromptText() !== CUSTOM_PROMPT, "confirming restore prompt applies default prompt");

            // 3. WristMenuCustomizer: Restore defaults confirm guard
            const restoreWristBtn = document.querySelector('[data-testid="flow-wrist"] .wrist-menu-compact-btn');
            restoreWristBtn.focus();
            restoreWristBtn.click();
            const wristConfirm = await wait(() => dialogByLabel("Restore defaults"), "restore wrist confirm");
            confirmButtons(wristConfirm)[0].click(); // Cancel
            await wait(() => !dialogByLabel("Restore defaults"), "wrist confirm cancel closes");
            check(
              JSON.stringify(window.__state.getWristItems()) === JSON.stringify(CUSTOM_WRIST_ITEMS),
              "canceling wrist restore preserves custom items",
            );
            await wait(() => document.activeElement === restoreWristBtn, "focus restored to wrist restore button");

            restoreWristBtn.click();
            const wristConfirm2 = await wait(() => dialogByLabel("Restore defaults"), "restore wrist confirm 2");
            confirmButtons(wristConfirm2)[1].click(); // Confirm
            await wait(() => !dialogByLabel("Restore defaults"), "wrist confirm closes after restore");
            const expectedWristDefaults = DEFAULT_WRIST_MENU_ITEMS.filter((id) => id !== "settings");
            check(
              JSON.stringify(window.__state.getWristItems()) === JSON.stringify(expectedWristDefaults),
              "confirming wrist restore applies default items",
            );

            // 4. GlossaryEntryTable: single-row delete UndoToast
            const deleteRow2Btn = document.querySelector('[data-testid="flow-glossary"] [data-row-id="r2"] .api-danger-button');
            deleteRow2Btn.click();
            await wait(
              () => JSON.stringify(window.__state.getGlossarySources()) === JSON.stringify(["AlphaTerm", "GammaTerm"]),
              "glossary row removed",
            );
            check(document.querySelectorAll('[role="dialog"]').length === 0, "single-row glossary delete must not open modal");
            const glossaryUndoBtn = await wait(() => document.querySelector(".undo-toast-action"), "glossary undo toast");
            check(
              document.querySelector(".undo-toast-message").textContent.includes("BetaTerm"),
              "glossary undo toast mentions removed term",
            );
            glossaryUndoBtn.click();
            await wait(
              () => JSON.stringify(window.__state.getGlossarySources()) === JSON.stringify(["AlphaTerm", "BetaTerm", "GammaTerm"]),
              "glossary row restored at original index",
            );

            // 5. LearningLanguagePresetField: preset removal UndoToast restores order + default
            const deleteFirstLangBtn = document.querySelector('[data-testid="flow-learning"] .translation-route-row button[aria-label="Delete"]');
            deleteFirstLangBtn.click();
            await wait(
              () => JSON.stringify(window.__state.getLearningState()) === JSON.stringify({ languages: ["en", "ko"], defaultLanguage: "en" }),
              "learning language removed",
            );
            const learningUndoBtn = await wait(() => document.querySelector(".undo-toast-action"), "learning undo toast");
            learningUndoBtn.click();
            await wait(
              () => JSON.stringify(window.__state.getLearningState()) === JSON.stringify({ languages: ["ja", "en", "ko"], defaultLanguage: "ja" }),
              "learning language and default restored",
            );

            // 6. GlobalSearchHomeView + useGlobalSearchRecents: clear recent + undo without duplicates
            const clearRecentsBtn = document.querySelector('[data-testid="flow-recents"] .global-search-clear-recents');
            clearRecentsBtn.click();
            await wait(() => window.__state.getRecents().length === 0, "recents cleared");
            check(window.localStorage.getItem("vrcs.global-search.recent.v1") === null, "localStorage cleared");

            // Push a new item and a duplicate of an old item before clicking Undo.
            window.__state.pushRecent({
              key: "conv:gamma",
              kind: "conversation",
              conversationId: "gamma",
              title: "Gamma Session",
            });
            await wait(() => JSON.stringify(window.__state.getRecents()) === JSON.stringify(["conv:gamma"]), "new recent recorded");

            const recentsUndoBtn = await wait(() => document.querySelector(".undo-toast-action"), "recents undo toast");
            recentsUndoBtn.click();
            await wait(
              () => JSON.stringify(window.__state.getRecents()) === JSON.stringify(["conv:gamma", "conv:beta", "conv:alpha"]),
              "recents restored without duplicates",
            );
            const stored = JSON.parse(window.localStorage.getItem("vrcs.global-search.recent.v1"));
            check(
              JSON.stringify(stored.map((i) => i.key)) === JSON.stringify(["conv:gamma", "conv:beta", "conv:alpha"]),
              "localStorage restored with merged recents",
            );

            // Leave an active UndoToast visible if capturing a screenshot.
            document.querySelector('[data-testid="flow-glossary"] [data-row-id="r2"] .api-danger-button').click();
            await wait(() => document.querySelector(".undo-toast-action"), "screenshot undo toast");

            document.getElementById("result").textContent = JSON.stringify({ status: "PASS" });
          } catch (error) {
            document.getElementById("result").textContent = String(error?.stack ?? error);
          }
        })();
      `,
    },
    plugins: [{
      name: "guard-flows-stubs",
      setup(build) {
        build.onResolve({ filter: /local-llama-api$/ }, () => ({ path: "local-llama-api", namespace: "stub" }));
        build.onResolve({ filter: /useProfileModels$/ }, () => ({ path: "useProfileModels", namespace: "stub" }));
        build.onResolve({ filter: /core-client\/capabilities$/ }, () => ({ path: "capabilities", namespace: "stub" }));
        build.onLoad({ filter: /^local-llama-api$/, namespace: "stub" }, () => ({
          contents: `
            export const MANAGED_LLAMA_PROFILE_ID = "managed_llama_local";
            export const isLocalLlamaProfile = (p) => p?.id === MANAGED_LLAMA_PROFILE_ID;
            export const localLlamaModelsForCapability = () => [];
            export const useLocalLlamaModels = () => ({ models: [], loading: false, error: "", refresh: async () => {} });
          `,
        }));
        build.onLoad({ filter: /^useProfileModels$/, namespace: "stub" }, () => ({
          contents: `
            export const useProfileModels = () => ({ models: ["gpt-4o", "gpt-4.1"], modelDetails: {}, loading: false, error: "", refresh: async () => {} });
          `,
        }));
        build.onLoad({ filter: /^capabilities$/, namespace: "stub" }, () => ({
          contents: `
            export const CapabilityNotice = () => null;
            export const usePlatformCapabilities = () => ({
              core: { inference: { local_translation: { supported: false }, local_llama: { supported: false } } },
              desktop: {},
            });
          `,
        }));
      },
    }],
    bundle: true,
    write: false,
    outdir: "out",
    format: "esm",
    platform: "browser",
    jsx: "automatic",
    define: { "import.meta.env.VITE_VRCS_SESSION_TOKEN": '""' },
  });

  const jsFile = bundle.outputFiles.find((file) => file.path.endsWith(".js"));
  const cssFile = bundle.outputFiles.find((file) => file.path.endsWith(".css"));
  const directory = mkdtempSync(join(tmpdir(), "vrcs-guard-flows-"));
  const html = join(directory, "index.html");
  let browserProcess;
  let socket;

  try {
    writeFileSync(
      html,
      '<!doctype html><style>' + (cssFile?.text ?? "") + '</style><div id="root"></div><pre id="result">PENDING</pre>'
      + '<script>window.addEventListener("error", e => document.getElementById("result").textContent = e.error?.stack ?? e.message)</script>'
      + '<script type="module">' + jsFile.text.replace(/<\/script/gi, "<\\/script") + "</script>",
    );

    browserProcess = spawn(browser, [
      "--headless=new",
      "--no-sandbox",
      "--disable-gpu",
      "--no-first-run",
      "--force-prefers-reduced-motion=reduce",
      "--disable-background-networking",
      "--disable-extensions",
      "--window-size=1180,820",
      "--remote-debugging-port=0",
      "--user-data-dir=" + join(directory, "profile"),
      "about:blank",
    ], { timeout: 35000, windowsHide: true });

    const endpoint = await new Promise((resolve, reject) => {
      let stderr = "";
      browserProcess.once("error", reject);
      browserProcess.once("exit", (code) => reject(new Error("Browser exited: " + code + " " + stderr)));
      browserProcess.stderr.on("data", (chunk) => {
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
    socket.addEventListener("message", (event) => {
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
    const page = targetInfos.find((target) => target.type === "page");
    const { sessionId } = await send("Target.attachToTarget", { targetId: page.targetId, flatten: true });
    await send("Emulation.setDeviceMetricsOverride", { width: 1180, height: 820, deviceScaleFactor: 1, mobile: false }, sessionId);
    await send("Page.navigate", { url: pathToFileURL(html).href }, sessionId);

    let outcome;
    const deadline = Date.now() + 25000;
    while (Date.now() < deadline) {
      const response = await send("Runtime.evaluate", {
        expression: "document.getElementById('result')?.textContent",
        returnByValue: true,
      }, sessionId);
      outcome = response.result?.value;
      if (outcome && outcome !== "PENDING") break;
      await new Promise((resolve) => setTimeout(resolve, 40));
    }

    let parsed;
    try {
      parsed = JSON.parse(outcome);
    } catch {
      assert.fail("Browser test failed:\n" + outcome);
    }
    assert.equal(parsed.status, "PASS");

    if (process.env.CAPTURE_SCREENSHOT) {
      const { data } = await send("Page.captureScreenshot", { format: "png" }, sessionId);
      writeFileSync(process.env.CAPTURE_SCREENSHOT, Buffer.from(data, "base64"));
    }

    await send("Browser.close");
  } finally {
    socket?.close();
    if (browserProcess?.pid && browserProcess.exitCode === null) {
      browserProcess.kill("SIGKILL");
      await new Promise((resolve) => browserProcess.exitCode !== null ? resolve() : browserProcess.once("exit", resolve));
    }
    try {
      rmSync(directory, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
    } catch {
      // Ignore transient Chrome profile lock cleanup errors on exit.
    }
  }
});
