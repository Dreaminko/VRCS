import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { existsSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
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

test("SettingsDialog discard guard protects all five editor modals and keeps clean/save flows immediate", {
  timeout: 30000,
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
        import { SettingsDialog, useSettingsDialogClose } from "./src/settings/components/SettingsDialog";
        import { LocalGlossaryDialog, SubscriptionGlossaryDialog } from "./src/settings/glossary/GlossaryDialogs";
        import { ApiProfileEditorDialog } from "./src/settings/sections/ApiManagementSettingsSection";
        import { CustomLocalModelDialog } from "./src/settings/local-llama/CustomLocalModelDialog";
        import { CustomBlockEditorDialog } from "./src/learning/components/CardTemplateLayoutEditor";
        import { createApiProfileDraft } from "./src/providers/api-profile-draft";
        import { glossaryEntryDraft } from "./src/settings/glossary/glossary-utils";
        import "./src/styles.css";
        import "./src/styles/app-shell.css";
        import "./src/styles/settings.css";

        await i18next.use(initReactI18next).init({
          lng: "en-US",
          resources: { "en-US": { translation: en.translation } },
        });

        const PROVIDER_DEFINITIONS = [
          {
            id: "openai_compatible",
            display_name: "OpenAI Compatible",
            category: "custom_protocol",
            services: [
              {
                id: "chat",
                capabilities: ["text_generation", "text_translation", "image_understanding"],
              },
            ],
            connection: {
              base_url: { mode: "editable", default: "https://api.example.com/v1" },
              auth_modes: ["bearer", "none"],
              default_auth_mode: "bearer",
              default_timeout_ms: 8000,
              fields: [],
            },
          },
        ];

        function ContextCancelButton() {
          const requestClose = useSettingsDialogClose();
          return (
            <button data-testid="context-cancel" type="button" onClick={() => requestClose?.()}>
              Context Cancel
            </button>
          );
        }

        let api = {};

        function Harness() {
          const triggerRef = useRef(null);
          const [mode, setMode] = useState("none");
          const [closeCount, setCloseCount] = useState(0);

          // Generic SettingsDialog test state
          const [genericText, setGenericText] = useState("initial");
          const [genericSaving, setGenericSaving] = useState(false);

          // LocalGlossaryDialog state
          const [localDraft, setLocalDraft] = useState(null);

          // SubscriptionGlossaryDialog state
          const [subDraft, setSubDraft] = useState(null);

          // ApiProfileEditorDialog state
          const [apiDraft, setApiDraft] = useState(null);

          // CustomBlockEditorDialog state
          const [blockOpen, setBlockOpen] = useState(false);
          const [savedBlock, setSavedBlock] = useState(null);

          // CustomLocalModelDialog state
          const [localModelOpen, setLocalModelOpen] = useState(false);

          api = {
            getCloseCount: () => closeCount,
            getMode: () => mode,
            getSavedBlock: () => savedBlock,
            openGeneric: () => {
              setGenericText("initial");
              setGenericSaving(false);
              setMode("generic");
            },
            saveGeneric: () => {
              setGenericSaving(true);
              setTimeout(() => {
                setGenericSaving(false);
                setMode("none");
              }, 20);
            },
            openLocalGlossary: () => {
              setLocalDraft({ name: "My Glossary", entries: [glossaryEntryDraft()] });
              setMode("localGlossary");
            },
            openSubscriptionGlossary: () => {
              setSubDraft({ url: "https://example.com/g.json", displayName: "Remote" });
              setMode("subscriptionGlossary");
            },
            openApiProfile: () => {
              setApiDraft(createApiProfileDraft(PROVIDER_DEFINITIONS, "openai_compatible"));
              setMode("apiProfile");
            },
            openCustomBlock: () => {
              setSavedBlock(null);
              setBlockOpen(true);
              setMode("customBlock");
            },
            openCustomLocalModel: () => {
              setLocalModelOpen(true);
              setMode("customLocalModel");
            },
          };

          const handleClose = () => {
            setCloseCount((c) => c + 1);
            setMode("none");
            setLocalDraft(null);
            setSubDraft(null);
            setApiDraft(null);
            setBlockOpen(false);
            setLocalModelOpen(false);
          };

          return (
            <div style={{ padding: 24 }}>
              <button ref={triggerRef} data-testid="trigger" type="button">Open Dialog</button>

              <SettingsDialog
                open={mode === "generic"}
                label="Generic Editor"
                saving={genericSaving}
                dirty={genericText !== "initial"}
                returnFocusRef={triggerRef}
                autoFocus
                onClose={handleClose}
              >
                {({ requestClose }) => (
                  <div className="api-profile-editor">
                    <div className="api-profile-editor-heading"><strong>Generic Editor</strong></div>
                    <div className="api-profile-editor-content">
                      <label className="field cloud-text-field">
                        <span>Name</span>
                        <input
                          data-testid="generic-input"
                          value={genericText}
                          onChange={(e) => setGenericText(e.target.value)}
                        />
                      </label>
                    </div>
                    <div className="api-profile-editor-actions">
                      <ContextCancelButton />
                      <div className="settings-inline-actions">
                        <button data-testid="generic-cancel" className="secondary-button" type="button" onClick={requestClose}>
                          Cancel
                        </button>
                      </div>
                    </div>
                  </div>
                )}
              </SettingsDialog>

              <LocalGlossaryDialog
                open={mode === "localGlossary"}
                draft={localDraft}
                saving={false}
                error=""
                returnFocusRef={triggerRef}
                onChange={setLocalDraft}
                onError={() => {}}
                onSave={() => { setLocalDraft(null); setMode("none"); }}
                onClose={handleClose}
              />

              <SubscriptionGlossaryDialog
                open={mode === "subscriptionGlossary"}
                draft={subDraft}
                saving={false}
                error=""
                returnFocusRef={triggerRef}
                onChange={setSubDraft}
                onSave={() => { setSubDraft(null); setMode("none"); }}
                onClose={handleClose}
              />

              <ApiProfileEditorDialog
                open={mode === "apiProfile"}
                draft={apiDraft}
                saving={false}
                providerDefinitions={PROVIDER_DEFINITIONS}
                error=""
                warning=""
                returnFocusRef={triggerRef}
                onChange={setApiDraft}
                onSave={() => { setApiDraft(null); setMode("none"); }}
                onClose={handleClose}
              />

              <CustomBlockEditorDialog
                open={mode === "customBlock" && blockOpen}
                block={null}
                existingBlocks={[]}
                returnFocusRef={triggerRef}
                onClose={handleClose}
                onSave={(saved) => {
                  setSavedBlock(saved);
                  setBlockOpen(false);
                  setMode("none");
                }}
                onDelete={() => {}}
              />

              <CustomLocalModelDialog
                open={mode === "customLocalModel" && localModelOpen}
                locale="en-US"
                initial={null}
                returnFocusRef={triggerRef}
                onClose={handleClose}
                onSaved={() => {}}
              />
            </div>
          );
        }

        const root = createRoot(document.getElementById("root"));
        root.render(<Harness />);

        const wait = (ms) => new Promise((r) => setTimeout(r, ms));
        const waitFrame = () => new Promise((r) => requestAnimationFrame(() => setTimeout(r, 25)));

        function setInputValue(el, value) {
          const proto = el.tagName === "TEXTAREA" ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
          const setter = Object.getOwnPropertyDescriptor(proto, "value").set;
          setter.call(el, value);
          el.dispatchEvent(new Event("input", { bubbles: true }));
        }

        function pressEscape() {
          document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }));
        }

        function confirmDialogEl() {
          return document.querySelector(".api-profile-dialog.confirm-dialog:not([inert])");
        }

        function activeDialogs() {
          return Array.from(document.querySelectorAll(".api-profile-dialog")).filter(
            (el) => !el.closest(".api-profile-dialog-backdrop.closing"),
          );
        }

        function assert(cond, msg) {
          if (!cond) throw new Error("ASSERTION FAILED: " + msg);
        }

        async function runAll() {
          await waitFrame();
          await wait(50);

          // 1. Generic SettingsDialog: clean closes immediately on Escape
          api.openGeneric();
          await waitFrame();
          assert(activeDialogs().length === 1, "generic dialog should open");
          pressEscape();
          await waitFrame();
          assert(!confirmDialogEl(), "clean generic dialog must not show confirm dialog");
          assert(api.getMode() === "none", "clean generic dialog should close immediately");
          await wait(200);

          // 2. Generic SettingsDialog: dirty blocks Escape, backdrop, close button, Cancel, and context Cancel
          api.openGeneric();
          await waitFrame();
          await waitFrame();
          const genericInput = document.querySelector('[data-testid="generic-input"]');
          genericInput.focus();
          setInputValue(genericInput, "edited value");
          await waitFrame();
          assert(document.activeElement === genericInput, "generic input should be focused before Escape");

          // Escape opens ConfirmDialog
          pressEscape();
          await waitFrame();
          assert(Boolean(confirmDialogEl()), "dirty Escape must open ConfirmDialog");
          assert(api.getMode() === "generic", "editor must stay open");

          // Escape on ConfirmDialog closes only ConfirmDialog and restores focus to input
          pressEscape();
          await wait(220);
          assert(!confirmDialogEl(), "Escape should dismiss ConfirmDialog");
          assert(api.getMode() === "generic", "editor must remain open after dismissing ConfirmDialog");
          assert(genericInput.value === "edited value", "unsaved value must be preserved");
          assert(
            document.activeElement === genericInput,
            "focus must return to edited input after cancelling discard (got " + document.activeElement?.tagName + " " + document.activeElement?.className + ")",
          );

          // Backdrop click opens ConfirmDialog
          const backdrop = document.querySelector(".api-profile-dialog-backdrop");
          backdrop.dispatchEvent(new MouseEvent("mousedown", { bubbles: true }));
          await waitFrame();
          assert(Boolean(confirmDialogEl()), "dirty backdrop click must open ConfirmDialog");
          confirmDialogEl().querySelector(".secondary-button:not(.api-danger-button)").click();
          await wait(220);
          assert(!confirmDialogEl(), "Cancel button in ConfirmDialog should close it");
          assert(api.getMode() === "generic", "editor stays open on Cancel");

          // Top-right close button opens ConfirmDialog
          document.querySelector(".api-profile-dialog-close").click();
          await waitFrame();
          assert(Boolean(confirmDialogEl()), "dirty close button must open ConfirmDialog");
          confirmDialogEl().querySelector(".secondary-button:not(.api-danger-button)").click();
          await wait(220);

          // Render-prop Cancel button opens ConfirmDialog
          document.querySelector('[data-testid="generic-cancel"]').click();
          await waitFrame();
          assert(Boolean(confirmDialogEl()), "dirty Cancel button must open ConfirmDialog");
          confirmDialogEl().querySelector(".secondary-button:not(.api-danger-button)").click();
          await wait(220);

          // Context hook Cancel button opens ConfirmDialog
          document.querySelector('[data-testid="context-cancel"]').click();
          await waitFrame();
          assert(Boolean(confirmDialogEl()), "dirty context Cancel must open ConfirmDialog");

          // Confirming discard closes both dialogs
          confirmDialogEl().querySelector(".api-danger-button").click();
          await wait(220);
          assert(!confirmDialogEl(), "ConfirmDialog should close after confirm");
          assert(api.getMode() === "none", "editor should close after confirming discard");

          // 3. Save flow closes without discard prompt and resets cleanly on reopen
          api.openGeneric();
          await waitFrame();
          setInputValue(document.querySelector('[data-testid="generic-input"]'), "to save");
          await waitFrame();
          api.saveGeneric();
          await wait(250);
          assert(!confirmDialogEl(), "saving must not open ConfirmDialog");
          assert(api.getMode() === "none", "editor should close after save");
          api.openGeneric();
          await waitFrame();
          assert(!confirmDialogEl(), "reopening after save must start clean");
          pressEscape();
          await wait(220);
          assert(api.getMode() === "none", "clean reopened dialog closes immediately");

          // 4. LocalGlossaryDialog (uses discardConfirm override with glossary-specific message)
          api.openLocalGlossary();
          await waitFrame();
          const localNameInput = document.querySelector(".glossary-local-dialog input");
          setInputValue(localNameInput, "Updated Glossary");
          await waitFrame();
          pressEscape();
          await waitFrame();
          assert(Boolean(confirmDialogEl()), "LocalGlossaryDialog dirty Escape must open ConfirmDialog");
          assert(
            confirmDialogEl().textContent.includes("Discard the unsaved glossary changes?"),
            "LocalGlossaryDialog must preserve glossary-specific discardConfirm copy",
          );
          confirmDialogEl().querySelector(".api-danger-button").click();
          await wait(220);
          assert(api.getMode() === "none", "LocalGlossaryDialog closes on confirm discard");

          // 5. SubscriptionGlossaryDialog
          api.openSubscriptionGlossary();
          await waitFrame();
          // Clean close first
          pressEscape();
          await wait(220);
          assert(api.getMode() === "none", "clean SubscriptionGlossaryDialog closes immediately");
          // Dirty check
          api.openSubscriptionGlossary();
          await waitFrame();
          const subUrlInput = document.querySelector(".glossary-subscription-dialog-form input[type='url']");
          setInputValue(subUrlInput, "https://example.com/updated.json");
          await waitFrame();
          pressEscape();
          await waitFrame();
          assert(Boolean(confirmDialogEl()), "dirty SubscriptionGlossaryDialog must open ConfirmDialog");
          assert(
            confirmDialogEl().textContent.includes("Discard your unsaved changes?"),
            "SubscriptionGlossaryDialog uses shared discard copy",
          );
          confirmDialogEl().querySelector(".api-danger-button").click();
          await wait(220);
          assert(api.getMode() === "none", "SubscriptionGlossaryDialog closes on confirm discard");

          // 6. ApiProfileEditorDialog
          api.openApiProfile();
          await waitFrame();
          pressEscape();
          await wait(220);
          assert(api.getMode() === "none", "clean ApiProfileEditorDialog closes immediately");
          api.openApiProfile();
          await waitFrame();
          const profileNameInput = document.querySelector('[data-profile-field="name"] input');
          setInputValue(profileNameInput, "My Custom API");
          await waitFrame();
          // Cancel button inside ApiProfileEditor
          const apiCancelBtn = Array.from(document.querySelectorAll(".api-profile-editor-actions button"))
            .find((b) => b.textContent.trim() === "Cancel");
          apiCancelBtn.click();
          await waitFrame();
          assert(Boolean(confirmDialogEl()), "dirty ApiProfileEditorDialog Cancel must open ConfirmDialog");
          confirmDialogEl().querySelector(".api-danger-button").click();
          await wait(220);
          assert(api.getMode() === "none", "ApiProfileEditorDialog closes on confirm discard");

          // 7. CustomBlockEditorDialog (dirty check + save closes without discard prompt)
          api.openCustomBlock();
          await waitFrame();
          pressEscape();
          await wait(220);
          assert(api.getMode() === "none", "clean CustomBlockEditorDialog closes immediately");
          api.openCustomBlock();
          await waitFrame();
          const blockInput = document.querySelector(".card-template-block-dialog input");
          const blockTextarea = document.querySelector(".card-template-block-dialog textarea");
          setInputValue(blockInput, "Grammar Notes");
          setInputValue(blockTextarea, "Explain grammar points.");
          await waitFrame();
          pressEscape();
          await waitFrame();
          assert(Boolean(confirmDialogEl()), "dirty CustomBlockEditorDialog must open ConfirmDialog");
          confirmDialogEl().querySelector(".secondary-button:not(.api-danger-button)").click();
          await wait(220);
          assert(blockTextarea.value === "Explain grammar points.", "prompt edit preserved after cancelling discard");
          // Submit save -> closes without discard prompt
          document.querySelector(".card-template-block-dialog button[type='submit']").click();
          await wait(220);
          assert(!confirmDialogEl(), "saving CustomBlockEditorDialog must not open ConfirmDialog");
          assert(api.getMode() === "none", "CustomBlockEditorDialog closes after save");
          assert(api.getSavedBlock()?.name === "Grammar Notes", "saved block received");

          // 8. CustomLocalModelDialog (leave ConfirmDialog open at the end for optional screenshot capture!)
          api.openCustomLocalModel();
          await waitFrame();
          pressEscape();
          await wait(220);
          assert(api.getMode() === "none", "clean CustomLocalModelDialog closes immediately");
          api.openCustomLocalModel();
          await waitFrame();
          const modelPathInput = document.querySelector(".custom-llama-dialog input");
          setInputValue(modelPathInput, "/models/qwen3-8b.gguf");
          await waitFrame();
          pressEscape();
          await waitFrame();
          assert(Boolean(confirmDialogEl()), "dirty CustomLocalModelDialog must open ConfirmDialog");

          window.__TEST_READY_FOR_SCREENSHOT__ = true;
          document.getElementById("result").textContent = JSON.stringify({ status: "PASS" });
        }

        runAll().catch((err) => {
          document.getElementById("result").textContent = String(err?.stack ?? err);
        });
      `,
    },
    bundle: true,
    format: "esm",
    write: false,
    outdir: "out",
    define: { "process.env.NODE_ENV": '"development"', "import.meta.env": "{}" },
  });

  const jsFile = bundle.outputFiles.find((file) => file.path.endsWith(".js"));
  const cssFile = bundle.outputFiles.find((file) => file.path.endsWith(".css"));
  const directory = mkdtempSync(join(testDirectory, ".settings-dialog-guard-"));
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
      "--disable-background-networking",
      "--disable-extensions",
      "--window-size=1180,760",
      "--remote-debugging-port=0",
      "--user-data-dir=" + join(directory, "profile"),
      "about:blank",
    ], { timeout: 25000, windowsHide: true });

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
    await send("Emulation.setDeviceMetricsOverride", { width: 1180, height: 760, deviceScaleFactor: 1, mobile: false }, sessionId);
    await send("Page.navigate", { url: pathToFileURL(html).href }, sessionId);

    let outcome;
    const deadline = Date.now() + 20000;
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
