import assert from "node:assert/strict";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { build } from "esbuild";

import {
  MAX_AI_SESSION_TURNS,
  type CommandExecuteRequest,
  type CommandExecuteResponse,
  type CommandPlanRequest,
  type CommandPlanResponse,
} from "../src/search/command-ai-types.ts";
import type { CommandPlanStreamCallbacks } from "../src/search/command-ai-api.ts";
import type { useGlobalSearchAi } from "../src/search/useGlobalSearchAi.ts";

type UseGlobalSearchAiOptions = Parameters<typeof useGlobalSearchAi>[0];
type UseGlobalSearchAiResult = ReturnType<typeof useGlobalSearchAi>;

type Deferred<T> = {
  promise: Promise<T>;
  resolve: (value: T) => void;
  reject: (reason?: unknown) => void;
};

function createDeferred<T>(): Deferred<T> {
  let resolve!: (value: T) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

async function flushMicrotasks(): Promise<void> {
  for (let i = 0; i < 6; i += 1) {
    await Promise.resolve();
  }
}

function depsChanged(prev: unknown[] | undefined, next: unknown[] | undefined): boolean {
  if (!prev || !next || prev.length !== next.length) return true;
  for (let i = 0; i < prev.length; i += 1) {
    if (!Object.is(prev[i], next[i])) return true;
  }
  return false;
}

interface RecordedPlanCall {
  input: CommandPlanRequest;
  callbacks: CommandPlanStreamCallbacks;
  signal?: AbortSignal;
  deferred: Deferred<CommandPlanResponse>;
}

interface RecordedExecuteCall {
  input: CommandExecuteRequest;
  signal?: AbortSignal;
  deferred: Deferred<CommandExecuteResponse>;
}

async function createGlobalSearchAiHarness() {
  const key = `__globalSearchAiTest_${Math.random().toString(36).slice(2)}`;
  const states: unknown[] = [];
  const refs: Array<{ current: unknown }> = [];
  const callbacks: Array<{ fn: unknown; deps?: unknown[] }> = [];
  const effects: Array<{ fn: () => void | (() => void); deps?: unknown[]; cleanup?: () => void; pending: boolean }> = [];
  let stateCursor = 0;
  let refCursor = 0;
  let callbackCursor = 0;
  let effectCursor = 0;
  let lastOptions: UseGlobalSearchAiOptions | null = null;
  let lastResult!: UseGlobalSearchAiResult;
  let rerenderScheduled = false;

  const planCalls: RecordedPlanCall[] = [];
  const executeCalls: RecordedExecuteCall[] = [];

  const mockCommandAiApi = {
    planStream(
      input: CommandPlanRequest,
      callbacksArg: CommandPlanStreamCallbacks,
      signal?: AbortSignal,
    ): Promise<CommandPlanResponse> {
      const deferred = createDeferred<CommandPlanResponse>();
      planCalls.push({ input, callbacks: callbacksArg, signal, deferred });
      if (signal) {
        signal.addEventListener(
          "abort",
          () => deferred.reject(new DOMException("Aborted", "AbortError")),
          { once: true },
        );
      }
      return deferred.promise;
    },
    execute(
      input: CommandExecuteRequest,
      signal?: AbortSignal,
    ): Promise<CommandExecuteResponse> {
      const deferred = createDeferred<CommandExecuteResponse>();
      executeCalls.push({ input, signal, deferred });
      if (signal) {
        signal.addEventListener(
          "abort",
          () => deferred.reject(new DOMException("Aborted", "AbortError")),
          { once: true },
        );
      }
      return deferred.promise;
    },
  };

  const hooks = {
    useState<T>(initial: T | (() => T)) {
      const index = stateCursor++;
      if (!(index in states)) {
        states[index] = typeof initial === "function" ? (initial as () => T)() : initial;
      }
      const setState = (next: T | ((current: T) => T)) => {
        const prev = states[index] as T;
        const resolved = typeof next === "function" ? (next as (current: T) => T)(prev) : next;
        if (!Object.is(prev, resolved)) {
          states[index] = resolved;
          if (!rerenderScheduled && lastOptions) {
            rerenderScheduled = true;
            render(lastOptions);
          }
        }
      };
      return [states[index] as T, setState] as const;
    },
    useRef<T>(initial: T) {
      const index = refCursor++;
      if (!(index in refs)) refs[index] = { current: initial };
      return refs[index] as { current: T };
    },
    useCallback<T>(fn: T, deps?: unknown[]) {
      const index = callbackCursor++;
      const prev = callbacks[index];
      if (!prev || depsChanged(prev.deps, deps)) {
        callbacks[index] = { fn, deps };
      }
      return callbacks[index].fn as T;
    },
    useEffect(fn: () => void | (() => void), deps?: unknown[]) {
      const index = effectCursor++;
      const prev = effects[index];
      if (!prev) {
        effects[index] = { fn, deps, pending: true };
      } else if (depsChanged(prev.deps, deps)) {
        prev.fn = fn;
        prev.deps = deps;
        prev.pending = true;
      }
    },
  };

  Object.assign(globalThis, {
    [key]: {
      hooks,
      mockCommandAiApi,
    },
  });

  const searchDir = fileURLToPath(new URL("../src/search", import.meta.url));
  const bundle = await build({
    entryPoints: [fileURLToPath(new URL("../src/search/useGlobalSearchAi.ts", import.meta.url))],
    bundle: true,
    write: false,
    format: "esm",
    platform: "node",
    plugins: [
      {
        name: "global-search-ai-test-stubs",
        setup(builder) {
          builder.onResolve({ filter: /^react$/ }, (args) => ({ path: args.path, namespace: "test-react" }));
          builder.onLoad({ filter: /.*/, namespace: "test-react" }, () => ({
            contents: `
              export const { useState, useRef, useCallback, useEffect } = globalThis.${key}.hooks;
              export const useLayoutEffect = useEffect;
              export const useMemo = (fn) => fn();
            `,
          }));
          builder.onResolve({ filter: /command-ai-api$/ }, (args) => ({ path: args.path, namespace: "test-command-ai-api" }));
          builder.onLoad({ filter: /.*/, namespace: "test-command-ai-api" }, () => ({
            resolveDir: searchDir,
            contents: `
              export * from "./command-ai-types.ts";
              export const commandAiApi = globalThis.${key}.mockCommandAiApi;
            `,
          }));
        },
      },
    ],
  });

  const mod = await import(
    `data:text/javascript;base64,${Buffer.from(bundle.outputFiles[0]!.text).toString("base64")}`
  ) as typeof import("../src/search/useGlobalSearchAi.ts");

  const runPendingEffects = () => {
    for (const effect of effects) {
      if (!effect.pending) continue;
      effect.pending = false;
      effect.cleanup?.();
      effect.cleanup = effect.fn() || undefined;
    }
  };

  const render = (options: UseGlobalSearchAiOptions) => {
    lastOptions = options;
    rerenderScheduled = true;
    try {
      stateCursor = 0;
      refCursor = 0;
      callbackCursor = 0;
      effectCursor = 0;
      lastResult = mod.useGlobalSearchAi(options);
    } finally {
      rerenderScheduled = false;
    }
    runPendingEffects();
    return lastResult;
  };

  const unmount = () => {
    for (const effect of effects) {
      effect.cleanup?.();
      effect.cleanup = undefined;
    }
    delete (globalThis as Record<string, unknown>)[key];
  };

  return {
    render,
    current: () => lastResult,
    planCalls,
    executeCalls,
    unmount,
  };
}

function makeBaseOptions(overrides: Partial<UseGlobalSearchAiOptions> = {}): UseGlobalSearchAiOptions {
  return {
    open: true,
    coreReady: true,
    page: "live",
    locale: "en-US",
    selectedConversationId: "conv-1",
    onSelectConversation: () => {},
    onSelectSubtitle: () => {},
    onSelectLearningItem: () => {},
    onSelectPage: () => {},
    onSelectSettings: () => {},
    onQuickAction: () => {},
    onCloseSearch: () => {},
    ...overrides,
  };
}

test("closing and reopening Global Search preserves AI thread and keeps in-flight plan and execute requests running", async () => {
  const harness = await createGlobalSearchAiHarness();
  try {
    const base = makeBaseOptions({ open: true });
    harness.render(base);

    // Start a plan request while popover is open.
    const submitPromise = harness.current().submit("Check status and start capture");
    assert.equal(harness.current().active, true);
    assert.equal(harness.current().state.planning, true);
    assert.equal(harness.current().hasThread, true);
    assert.equal(harness.planCalls.length, 1);

    // Close popover while planning is in-flight — must NOT abort or wipe state.
    harness.render({ ...base, open: false });
    assert.equal(harness.planCalls[0]!.signal?.aborted, false);
    assert.equal(harness.current().state.planning, true);
    assert.equal(harness.current().active, true);

    // Complete planning while popover is closed.
    harness.planCalls[0]!.deferred.resolve({
      reply: "Ready to start capture.",
      model: "gpt-test",
      action: {
        kind: "set_capture",
        title: "Start audio capture",
        requires_confirmation: true,
        params: { action: "start" },
      },
    });
    await submitPromise;
    await flushMicrotasks();

    // Reopen popover — completed turn, model, and pending action are intact.
    harness.render({ ...base, open: true });
    assert.equal(harness.current().active, true);
    assert.equal(harness.current().state.activeModel, "gpt-test");
    assert.equal(harness.current().state.turns.length, 2);
    const assistantTurn = harness.current().state.turns[1]!;
    assert.equal(assistantTurn.actionStatus, "pending");

    // Confirm action, then close popover while execute is in-flight.
    const confirmPromise = harness.current().confirmAction(assistantTurn.id);
    assert.equal(harness.executeCalls.length, 1);
    assert.equal(harness.current().state.turns[1]!.actionStatus, "executing");

    harness.render({ ...base, open: false });
    assert.equal(harness.executeCalls[0]!.signal?.aborted, false);

    // Execute finishes while closed.
    harness.executeCalls[0]!.deferred.resolve({ ok: true, kind: "set_capture", result: {} });
    await confirmPromise;
    await flushMicrotasks();

    // Reopen popover — action shows executed.
    harness.render({ ...base, open: true });
    assert.equal(harness.current().state.turns[1]!.actionStatus, "executed");
  } finally {
    harness.unmount();
  }
});

test("exit leaves AI view without clearing turns, enter restores thread, and clearConversation aborts and resets", async () => {
  const harness = await createGlobalSearchAiHarness();
  try {
    harness.render(makeBaseOptions());

    const submit1 = harness.current().submit("Summarize chat");
    harness.planCalls[0]!.deferred.resolve({
      reply: "Summary of chat.",
      model: "gpt-test",
      action: {
        kind: "clear_unitext",
        title: "Clear UniText",
        requires_confirmation: true,
        params: {},
      },
    });
    await submit1;
    await flushMicrotasks();

    // Exit AI view (Escape / Back to Search).
    harness.current().exit();
    assert.equal(harness.current().active, false);
    assert.equal(harness.current().hasThread, true);
    assert.equal(harness.current().state.turns.length, 2);

    // Re-enter AI view — thread is restored.
    harness.current().enter();
    assert.equal(harness.current().active, true);
    assert.equal(harness.current().state.turns.length, 2);

    // Start both a follow-up plan and an action execution, then click New Thread (clearConversation).
    const assistantId = harness.current().state.turns[1]!.id;
    const confirmPromise = harness.current().confirmAction(assistantId);
    const submit2 = harness.current().submit("Follow up");
    assert.equal(harness.planCalls.length, 2);
    assert.equal(harness.executeCalls.length, 1);

    harness.current().clearConversation();
    await Promise.all([confirmPromise, submit2]);
    await flushMicrotasks();

    assert.equal(harness.planCalls[1]!.signal?.aborted, true);
    assert.equal(harness.executeCalls[0]!.signal?.aborted, true);
    assert.equal(harness.current().active, true);
    assert.equal(harness.current().hasThread, false);
    assert.equal(harness.current().state.turns.length, 0);
    assert.equal(harness.current().state.planning, false);
  } finally {
    harness.unmount();
  }
});

test("reference clicks and immediate UI actions navigate and close popover without wiping thread history", async () => {
  const harness = await createGlobalSearchAiHarness();
  const events: string[] = [];
  let isOpen = true;

  const rerender = () => {
    harness.render(makeBaseOptions({
      open: isOpen,
      onSelectConversation: (id) => events.push(`conv:${id}`),
      onSelectSubtitle: (cid, sid) => events.push(`sub:${cid}:${sid}`),
      onSelectLearningItem: (id) => events.push(`learn:${id}`),
      onSelectPage: (page) => events.push(`page:${page}`),
      onCloseSearch: () => {
        events.push("close");
        isOpen = false;
        rerender();
      },
    }));
  };

  try {
    rerender();

    // Turn 1: answer with reference chip.
    const submit1 = harness.current().submit("Find my last chat");
    harness.planCalls[0]!.deferred.resolve({
      reply: "Here is your conversation.",
      model: "gpt-test",
      references: [{ kind: "conversation", conversation_id: "conv-9", title: "Tea Time" }],
    });
    await submit1;
    await flushMicrotasks();

    // Click reference chip -> navigates and closes popover, but thread remains intact.
    harness.current().activateReference({ kind: "conversation", conversation_id: "conv-9", title: "Tea Time" });
    assert.deepEqual(events, ["conv:conv-9", "close"]);
    assert.equal(isOpen, false);
    assert.equal(harness.current().state.turns.length, 2);

    // Reopen popover and trigger an immediate UI action (requires_confirmation: false).
    isOpen = true;
    rerender();
    const submit2 = harness.current().submit("Open settings");
    harness.planCalls[1]!.deferred.resolve({
      reply: "Opening settings.",
      model: "gpt-test",
      action: {
        kind: "navigate_page",
        title: "Open Settings",
        requires_confirmation: false,
        params: { page: "settings" },
      },
    });
    await submit2;
    await flushMicrotasks();

    assert.deepEqual(events, ["conv:conv-9", "close", "page:settings", "close"]);
    assert.equal(isOpen, false);
    // Prior turns AND the immediate action turn (marked executed) are preserved.
    assert.equal(harness.current().state.turns.length, 4);
    assert.equal(harness.current().state.turns[3]!.actionStatus, "executed");
  } finally {
    harness.unmount();
  }
});

test("confirming Turn B while Turn A is executing runs both in order without aborting Turn A or stranding cards", async () => {
  const harness = await createGlobalSearchAiHarness();
  try {
    harness.render(makeBaseOptions());

    const submitA = harness.current().submit("Action A");
    harness.planCalls[0]!.deferred.resolve({
      reply: "Plan A",
      model: "gpt-test",
      action: {
        kind: "clear_unitext",
        title: "Action A",
        requires_confirmation: true,
        params: { step: "a" },
      },
    });
    await submitA;

    const submitB = harness.current().submit("Action B");
    harness.planCalls[1]!.deferred.resolve({
      reply: "Plan B",
      model: "gpt-test",
      action: {
        kind: "set_capture",
        title: "Action B",
        requires_confirmation: true,
        params: { action: "start" },
      },
    });
    await submitB;
    await flushMicrotasks();

    const turnAId = harness.current().state.turns[1]!.id;
    const turnBId = harness.current().state.turns[3]!.id;

    // Confirm Turn A, then confirm Turn B while Turn A is still in-flight.
    const confirmA = harness.current().confirmAction(turnAId);
    const confirmB = harness.current().confirmAction(turnBId);

    // Only Turn A should have started executing; Turn A must NOT be aborted.
    assert.equal(harness.executeCalls.length, 1);
    assert.equal(harness.executeCalls[0]!.input.kind, "clear_unitext");
    assert.equal(harness.executeCalls[0]!.signal?.aborted, false);
    assert.equal(harness.current().state.turns[1]!.actionStatus, "executing");
    assert.equal(harness.current().state.turns[3]!.actionStatus, "executing");

    // Resolve Turn A -> Turn B automatically starts next.
    harness.executeCalls[0]!.deferred.resolve({ ok: true, kind: "clear_unitext", result: {} });
    await confirmA;
    await flushMicrotasks();

    assert.equal(harness.current().state.turns[1]!.actionStatus, "executed");
    assert.equal(harness.executeCalls.length, 2);
    assert.equal(harness.executeCalls[1]!.input.kind, "set_capture");
    assert.equal(harness.executeCalls[1]!.signal?.aborted, false);

    // Resolve Turn B -> both completed cleanly.
    harness.executeCalls[1]!.deferred.resolve({ ok: true, kind: "set_capture", result: {} });
    await confirmB;
    await flushMicrotasks();

    assert.equal(harness.current().state.turns[1]!.actionStatus, "executed");
    assert.equal(harness.current().state.turns[3]!.actionStatus, "executed");
  } finally {
    harness.unmount();
  }
});

test("cancelling an executing or queued action rolls back to pending and lets remaining actions finish cleanly", async () => {
  const harness = await createGlobalSearchAiHarness();
  try {
    harness.render(makeBaseOptions());

    const submitA = harness.current().submit("Action A");
    harness.planCalls[0]!.deferred.resolve({
      reply: "Plan A",
      model: "gpt-test",
      action: { kind: "clear_unitext", title: "A", requires_confirmation: true, params: {} },
    });
    await submitA;

    const submitB = harness.current().submit("Action B");
    harness.planCalls[1]!.deferred.resolve({
      reply: "Plan B",
      model: "gpt-test",
      action: { kind: "set_capture", title: "B", requires_confirmation: true, params: { action: "start" } },
    });
    await submitB;

    const submitC = harness.current().submit("Action C");
    harness.planCalls[2]!.deferred.resolve({
      reply: "Plan C",
      model: "gpt-test",
      action: { kind: "new_conversation", title: "C", requires_confirmation: true, params: {} },
    });
    await submitC;
    await flushMicrotasks();

    const turnAId = harness.current().state.turns[1]!.id;
    const turnBId = harness.current().state.turns[3]!.id;
    const turnCId = harness.current().state.turns[5]!.id;

    // Confirm A (running), B (queued), C (queued).
    const confirmA = harness.current().confirmAction(turnAId);
    const confirmB = harness.current().confirmAction(turnBId);
    const confirmC = harness.current().confirmAction(turnCId);

    // Dismissing queued Turn B removes it from queue and rolls it back to pending without touching Turn A.
    harness.current().dismissAction(turnBId);
    await confirmB;
    assert.equal(harness.current().state.turns[3]!.actionStatus, "pending");
    assert.equal(harness.executeCalls[0]!.signal?.aborted, false);

    // Dismissing executing Turn A aborts only Turn A, rolls it back to pending, and immediately starts Turn C.
    harness.current().dismissAction(turnAId);
    await confirmA;
    await flushMicrotasks();

    assert.equal(harness.executeCalls[0]!.signal?.aborted, true);
    assert.equal(harness.current().state.turns[1]!.actionStatus, "pending");
    assert.equal(harness.executeCalls.length, 2);
    assert.equal(harness.executeCalls[1]!.input.kind, "new_conversation");

    // Turn C finishes cleanly.
    harness.executeCalls[1]!.deferred.resolve({ ok: true, kind: "new_conversation", result: {} });
    await confirmC;
    await flushMicrotasks();

    assert.equal(harness.current().state.turns[5]!.actionStatus, "executed");

    // Clicking dismiss again on pending Turn A now marks it dismissed.
    harness.current().dismissAction(turnAId);
    assert.equal(harness.current().state.turns[1]!.actionStatus, "dismissed");
  } finally {
    harness.unmount();
  }
});

test("failed action transitions to error while allowing retry and not blocking queued turns", async () => {
  const harness = await createGlobalSearchAiHarness();
  try {
    harness.render(makeBaseOptions());

    const submitA = harness.current().submit("Action A");
    harness.planCalls[0]!.deferred.resolve({
      reply: "Plan A",
      model: "gpt-test",
      action: { kind: "clear_unitext", title: "A", requires_confirmation: true, params: {} },
    });
    await submitA;

    const submitB = harness.current().submit("Action B");
    harness.planCalls[1]!.deferred.resolve({
      reply: "Plan B",
      model: "gpt-test",
      action: { kind: "set_capture", title: "B", requires_confirmation: true, params: { action: "start" } },
    });
    await submitB;
    await flushMicrotasks();

    const turnAId = harness.current().state.turns[1]!.id;
    const turnBId = harness.current().state.turns[3]!.id;

    const confirmA = harness.current().confirmAction(turnAId);
    const confirmB = harness.current().confirmAction(turnBId);

    // Fail Turn A -> error state, Turn B starts next.
    harness.executeCalls[0]!.deferred.reject(new Error("Core unavailable"));
    await confirmA;
    await flushMicrotasks();

    assert.equal(harness.current().state.turns[1]!.actionStatus, "error");
    assert.equal(harness.current().state.turns[1]!.actionError, "Core unavailable");
    assert.equal(harness.executeCalls.length, 2);

    // Resolve Turn B.
    harness.executeCalls[1]!.deferred.resolve({ ok: true, kind: "set_capture", result: {} });
    await confirmB;
    await flushMicrotasks();
    assert.equal(harness.current().state.turns[3]!.actionStatus, "executed");

    // Retry Turn A from error state -> succeeds.
    const retryA = harness.current().confirmAction(turnAId);
    assert.equal(harness.executeCalls.length, 3);
    harness.executeCalls[2]!.deferred.resolve({ ok: true, kind: "clear_unitext", result: {} });
    await retryA;
    await flushMicrotasks();

    assert.equal(harness.current().state.turns[1]!.actionStatus, "executed");
    assert.equal(harness.current().state.turns[1]!.actionError, null);
  } finally {
    harness.unmount();
  }
});

test("caps stored session turns at MAX_AI_SESSION_TURNS and aborts in-flight requests on unmount", async () => {
  const harness = await createGlobalSearchAiHarness();
  try {
    harness.render(makeBaseOptions());

    const totalExchanges = MAX_AI_SESSION_TURNS / 2 + 3;
    for (let i = 0; i < totalExchanges; i += 1) {
      const p = harness.current().submit(`Question ${i}`);
      harness.planCalls[i]!.deferred.resolve({
        reply: `Answer ${i}`,
        model: "gpt-test",
        action: i === totalExchanges - 1
          ? { kind: "clear_unitext", title: "Final", requires_confirmation: true, params: {} }
          : null,
      });
      await p;
    }
    await flushMicrotasks();

    assert.equal(harness.current().state.turns.length, MAX_AI_SESSION_TURNS);
    assert.equal(harness.current().state.turns[0]!.content, "Question 3");

    // Start an in-flight execute and in-flight plan, then unmount.
    const lastTurnId = harness.current().state.turns[MAX_AI_SESSION_TURNS - 1]!.id;
    void harness.current().confirmAction(lastTurnId);
    void harness.current().submit("Unmount query");

    const activeExecuteSignal = harness.executeCalls[0]!.signal;
    const activePlanSignal = harness.planCalls[harness.planCalls.length - 1]!.signal;
    assert.equal(activeExecuteSignal?.aborted, false);
    assert.equal(activePlanSignal?.aborted, false);

    harness.unmount();
    assert.equal(activeExecuteSignal?.aborted, true);
    assert.equal(activePlanSignal?.aborted, true);
  } finally {
    harness.unmount();
  }
});
