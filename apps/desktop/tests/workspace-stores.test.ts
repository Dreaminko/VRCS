import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import test from "node:test";
import { build } from "esbuild";

import type { ConversationCatalog } from "../src/conversations/conversations";
import type { ChatboxStoreState } from "../src/chatbox/chatbox-store";

const desktopDir = fileURLToPath(new URL("..", import.meta.url));

const storeBundle = await build({
  stdin: {
    contents: `
      export * from "./src/conversations/conversation-store.ts";
      export * from "./src/chatbox/chatbox-store.ts";
      export * from "./src/chatbox/chatbox.ts";
      export * from "./src/learning/learning-store-core.ts";
    `,
    resolveDir: desktopDir,
  },
  bundle: true,
  write: false,
  format: "esm",
  platform: "node",
  define: { "import.meta.env.VITE_VRCS_SESSION_TOKEN": '""' },
});

const stores = await import(
  `data:text/javascript;base64,${Buffer.from(storeBundle.outputFiles[0].text).toString("base64")}`
) as typeof import("../src/conversations/conversation-store.ts")
  & typeof import("../src/chatbox/chatbox-store.ts")
  & typeof import("../src/chatbox/chatbox.ts")
  & typeof import("../src/learning/learning-store-core.ts");

function makeCatalog(title = "Room Alpha", subtitleCount = 1): ConversationCatalog {
  return {
    conversations: [
      {
        id: "conv-1",
        active: true,
        subtitle_count: subtitleCount,
        started_at: "2026-10-31T00:00:00Z",
        updated_at: "2026-10-31T00:01:00Z",
        ended_at: null,
        automatic_title: title,
        custom_title: null,
        icon: null,
      },
    ],
  };
}

test("conversation store publishes catalog and selectedId with independent listeners and clean reset", () => {
  stores.resetConversationStore();

  let catalogCalls = 0;
  let selectedCalls = 0;
  const unsubCatalog = stores.subscribeConversationCatalog(() => {
    catalogCalls += 1;
  });
  const unsubSelected = stores.subscribeSelectedConversationId(() => {
    selectedCalls += 1;
  });

  try {
    const catalog = makeCatalog("First Title", 2);
    assert.equal(stores.publishConversationCatalog(catalog), true);
    assert.equal(stores.getConversationCatalog(), catalog);
    assert.equal(catalogCalls, 1);
    assert.equal(selectedCalls, 0);

    // Same reference is a no-op
    assert.equal(stores.publishConversationCatalog(catalog), false);
    assert.equal(catalogCalls, 1);

    // Selected ID updates do not notify catalog subscribers
    assert.equal(stores.publishSelectedConversationId("conv-1"), true);
    assert.equal(stores.getSelectedConversationId(), "conv-1");
    assert.equal(catalogCalls, 1);
    assert.equal(selectedCalls, 1);

    // Same selected ID is a no-op
    assert.equal(stores.publishSelectedConversationId("conv-1"), false);
    assert.equal(selectedCalls, 1);

    // Reset clears both and notifies both
    stores.resetConversationStore();
    assert.equal(stores.getConversationCatalog(), null);
    assert.equal(stores.getSelectedConversationId(), null);
    assert.equal(catalogCalls, 2);
    assert.equal(selectedCalls, 2);
  } finally {
    unsubCatalog();
    unsubSelected();
    stores.resetConversationStore();
  }
});

test("chatbox store derives local and remote previews, tracks staleness, and resets cleanly", () => {
  stores.resetChatboxStore();

  let notifications = 0;
  const unsub = stores.subscribeChatboxState(() => {
    notifications += 1;
  });

  try {
    const baseContext = {
      ...stores.DEFAULT_CHATBOX_CONTEXT,
      available: true,
      open: true,
      preferredTarget: "ja",
      oscEnabled: true,
      unitextEnabled: false,
      roomScopeId: "room-1",
    };

    const nextDraft = {
      ...stores.createChatboxDraft("ja"),
      original: "Hello world",
      send_mode: "bilingual" as const,
      translation: "こんにちは世界",
    };

    stores.updateChatboxState((current) => ({
      ...current,
      context: baseContext,
      draft: nextDraft,
      translationBasis: {
        original: "Hello world",
        targetLanguage: "ja",
        roomScopeId: "room-1",
      },
    }));
    assert.equal(notifications, 1);

    const localSnapshot = stores.deriveChatboxComposerSnapshot(stores.getChatboxState());
    assert.equal(localSnapshot.translationStale, false);
    assert.equal(localSnapshot.preferredTarget, "ja");
    assert.equal(localSnapshot.preview.text.includes("Hello world"), true);

    // Matching remote preview overrides local preview
    const resolvedDraft = stores.resolveChatboxDraftInput(nextDraft, baseContext);
    const remotePreviewValue = {
      text: "REMOTE: Hello world / こんにちは世界",
      char_count: 35,
      limit: 144,
      over_limit: false,
      truncated: false,
      sendable: true,
    };
    stores.updateChatboxState((current) => ({
      ...current,
      remotePreview: {
        draft: resolvedDraft,
        enforceOscLimit: stores.computeChatboxEnforceOscLimit(nextDraft, baseContext),
        value: remotePreviewValue,
      },
    }));

    const remoteSnapshot = stores.deriveChatboxComposerSnapshot(stores.getChatboxState());
    assert.equal(remoteSnapshot.preview.text, "REMOTE: Hello world / こんにちは世界");
    assert.equal(stores.sameChatboxComposerSnapshot(localSnapshot, remoteSnapshot), false);

    // Editing original text marks translation stale and falls back to local preview
    stores.updateChatboxState((current) => ({
      ...current,
      draft: { ...current.draft, original: "Hello world updated" },
    }));
    const staleSnapshot = stores.deriveChatboxComposerSnapshot(stores.getChatboxState());
    assert.equal(staleSnapshot.translationStale, true);
    assert.notEqual(staleSnapshot.preview.text, remotePreviewValue.text);

    // Identity updater does not notify
    const countBefore = notifications;
    stores.updateChatboxState((current: ChatboxStoreState) => current);
    assert.equal(notifications, countBefore);

    // Reset restores initial state
    stores.resetChatboxStore();
    const afterReset = stores.getChatboxState();
    assert.equal(afterReset.draft.original, "");
    assert.equal(afterReset.remotePreview, null);
    assert.equal(afterReset.busy, null);
    assert.equal(afterReset.feedback, null);
  } finally {
    unsub();
    stores.resetChatboxStore();
  }
});

test("learning store isolates streaming analysis and item edits with independent listeners and clean reset", () => {
  stores.resetLearningStore();

  let streamingCalls = 0;
  let editCalls = 0;
  const unsubStreaming = stores.subscribeStreamingLearningAnalysis(() => {
    streamingCalls += 1;
  });
  const unsubEdits = stores.subscribeLearningItemEdits(() => {
    editCalls += 1;
  });

  const emptyPartial = {
    summary: "",
    segments: [],
    grammar_points: [],
    uncertainties: [],
    examples: [],
  };

  try {
    // Streaming lifecycle
    assert.equal(
      stores.setStreamingLearningAnalysis(42, { stage: "generating", partial: emptyPartial }),
      true,
    );
    assert.equal(streamingCalls, 1);
    assert.equal(editCalls, 0);

    // Same stage is deduplicated
    assert.equal(stores.updateStreamingLearningAnalysisStage(42, "generating"), false);
    assert.equal(streamingCalls, 1);

    // Stage transition notifies
    assert.equal(stores.updateStreamingLearningAnalysisStage(42, "repairing"), true);
    assert.equal(stores.getStreamingLearningAnalysis(42)?.stage, "repairing");
    assert.equal(streamingCalls, 2);

    // Partial update preserves stage
    const partial = { ...emptyPartial, summary: "Partial explanation" };
    assert.equal(stores.updateStreamingLearningAnalysisPartial(42, partial), true);
    assert.equal(stores.getStreamingLearningAnalysis(42)?.stage, "repairing");
    assert.equal(stores.getStreamingLearningAnalysis(42)?.partial.summary, "Partial explanation");
    assert.equal(streamingCalls, 3);

    // Item edits do not notify streaming subscribers
    assert.equal(stores.patchLearningItemEdits(42, { workingText: "Edited text" }), true);
    assert.equal(stores.getLearningItemEdits(42)?.workingText, "Edited text");
    assert.equal(editCalls, 1);
    assert.equal(streamingCalls, 3);

    // Clearing single item
    assert.equal(stores.clearStreamingLearningAnalysis(42), true);
    assert.equal(stores.getStreamingLearningAnalysis(42), undefined);
    assert.equal(stores.clearStreamingLearningAnalysis(42), false);

    // Reset clears remaining edits
    stores.resetLearningStore();
    assert.equal(stores.getLearningItemEdits(42), undefined);
  } finally {
    unsubStreaming();
    unsubEdits();
    stores.resetLearningStore();
  }
});

test("workspace hooks do not hold high-frequency slices in root React useState and register resets", async () => {
  const [
    catalogSource,
    workspaceSource,
    chatboxSource,
    learningInboxSource,
    learningWorkspaceSource,
    coreSessionSource,
    appSource,
  ] = await Promise.all([
    readFile(new URL("../src/conversations/useConversationCatalog.ts", import.meta.url), "utf8"),
    readFile(new URL("../src/conversations/useConversationWorkspace.ts", import.meta.url), "utf8"),
    readFile(new URL("../src/chatbox/useChatboxWorkspace.ts", import.meta.url), "utf8"),
    readFile(new URL("../src/learning/hooks/useLearningInbox.ts", import.meta.url), "utf8"),
    readFile(new URL("../src/learning/hooks/useLearningWorkspace.ts", import.meta.url), "utf8"),
    readFile(new URL("../src/app/useCoreSession.ts", import.meta.url), "utf8"),
    readFile(new URL("../src/app/App.tsx", import.meta.url), "utf8"),
  ]);

  assert.equal(catalogSource.includes("useState<ConversationCatalog"), false);
  assert.equal(chatboxSource.includes("useState<ChatboxDraft"), false);
  assert.equal(chatboxSource.includes("useState<RemotePreviewState"), false);
  assert.equal(chatboxSource.includes('useState<"translate" | "send"'), false);
  assert.equal(learningInboxSource.includes("useState<Record<number, StreamingLearningAnalysis"), false);
  assert.equal(learningWorkspaceSource.includes("useState<Record<number, LearningItemEdits"), false);

  assert.equal(coreSessionSource.includes("resetConversationStore"), true);
  assert.equal(coreSessionSource.includes("resetChatboxStore"), true);
  assert.equal(coreSessionSource.includes("resetLearningStore"), true);
  assert.equal(coreSessionSource.includes("registerCoreResetCallback"), true);

  assert.equal(workspaceSource.includes("return useMemo("), true);
  assert.equal(appSource.includes("const dashboardCapture = useMemo("), true);
});
