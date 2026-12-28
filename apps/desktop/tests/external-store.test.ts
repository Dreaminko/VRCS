import assert from "node:assert/strict";
import test from "node:test";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import * as externalStore from "../src/shared/external-store.ts";

const mod = {
  ...externalStore,
  createElement,
  renderToStaticMarkup,
};

test("createExternalStore deduplicates publishes, supports normalize/update/reset, and tracks subscribers", () => {
  const EMPTY: number[] = [];
  const subscriberCounts: number[] = [];
  const store = mod.createExternalStore<number[]>(() => EMPTY, {
    normalize: (next) => (next.length === 0 ? EMPTY : next),
    onSubscribersChange: (count) => subscriberCounts.push(count),
  });

  let notifications = 0;
  const unsub = store.subscribe(() => {
    notifications += 1;
  });

  assert.deepEqual(subscriberCounts, [1]);
  assert.equal(store.get(), EMPTY);

  // Publishing another empty array normalizes to EMPTY and does not notify
  assert.equal(store.publish([]), false);
  assert.equal(notifications, 0);

  // Publishing a non-empty array notifies
  const first = [1, 2];
  assert.equal(store.publish(first), true);
  assert.equal(store.get(), first);
  assert.equal(notifications, 1);

  // Same reference is deduplicated
  assert.equal(store.publish(first), false);
  assert.equal(notifications, 1);

  // Update with identity returns current and does not notify
  assert.equal(store.update((current) => current), first);
  assert.equal(notifications, 1);

  // Update with new value notifies
  const updated = store.update((current) => [...current, 3]);
  assert.deepEqual(updated, [1, 2, 3]);
  assert.equal(notifications, 2);

  // Reset restores EMPTY and notifies
  assert.equal(store.reset(), true);
  assert.equal(store.get(), EMPTY);
  assert.equal(notifications, 3);

  // Second reset is a no-op
  assert.equal(store.reset(), false);
  assert.equal(notifications, 3);

  unsub();
  assert.deepEqual(subscriberCounts, [1, 0]);
});

test("createExternalStore respects custom isEqual comparator", () => {
  const store = mod.createExternalStore(
    { count: 1, tag: "a" },
    { isEqual: mod.shallowEqual },
  );

  let notifications = 0;
  const unsub = store.subscribe(() => {
    notifications += 1;
  });

  try {
    assert.equal(store.publish({ count: 1, tag: "a" }), false);
    assert.equal(notifications, 0);

    assert.equal(store.publish({ count: 2, tag: "a" }), true);
    assert.equal(notifications, 1);
    assert.equal(store.get().count, 2);
  } finally {
    unsub();
  }
});

test("createKeyedListenerRegistry isolates notifications per key and cleans up", () => {
  const registry = mod.createKeyedListenerRegistry<string>();
  let aCalls = 0;
  let bCalls = 0;

  const unsubA = registry.subscribe("a", () => { aCalls += 1; });
  const unsubB = registry.subscribe("b", () => { bCalls += 1; });

  registry.notify("a");
  assert.equal(aCalls, 1);
  assert.equal(bCalls, 0);

  registry.notifyAll();
  assert.equal(aCalls, 2);
  assert.equal(bCalls, 1);

  unsubA();
  registry.notify("a");
  assert.equal(aCalls, 2);

  unsubB();
  registry.notifyAll();
  assert.equal(bCalls, 1);
});

test("shallowEqual compares primitives, arrays, and plain objects accurately", () => {
  assert.equal(mod.shallowEqual(1, 1), true);
  assert.equal(mod.shallowEqual(NaN, NaN), true);
  assert.equal(mod.shallowEqual(null, null), true);
  assert.equal(mod.shallowEqual(null, {}), false);
  assert.equal(mod.shallowEqual([1, 2], [1, 2]), true);
  assert.equal(mod.shallowEqual([1, 2], [1, 3]), false);
  assert.equal(mod.shallowEqual([1, 2], [1, 2, 3]), false);
  assert.equal(mod.shallowEqual({ a: 1, b: "x" }, { a: 1, b: "x" }), true);
  assert.equal(mod.shallowEqual({ a: 1, b: "x" }, { a: 1, b: "y" }), false);
  assert.equal(mod.shallowEqual({ a: 1 }, { a: 1, b: undefined }), false);
  assert.equal(mod.shallowEqual([], {}), false);
});

test("useStoreValue and useStoreSelector read snapshots and respect enabled/disabledState", () => {
  const store = mod.createExternalStore<{ count: number; label: string } | null>({
    count: 7,
    label: "ready",
  });

  function ValueProbe({ enabled }: { enabled: boolean }) {
    const value = mod.useStoreValue(store, {
      enabled,
      disabledValue: () => null,
    });
    return mod.createElement("span", null, value ? `${value.label}:${value.count}` : "disabled");
  }

  function SelectorProbe({ enabled }: { enabled: boolean }) {
    const slice = mod.useStoreSelector(
      store,
      (state) => ({ count: state?.count ?? -1 }),
      {
        isEqual: mod.shallowEqual,
        enabled,
        disabledState: () => null,
      },
    );
    return mod.createElement("span", null, String(slice.count));
  }

  assert.equal(
    mod.renderToStaticMarkup(mod.createElement(ValueProbe, { enabled: true })),
    "<span>ready:7</span>",
  );
  assert.equal(
    mod.renderToStaticMarkup(mod.createElement(ValueProbe, { enabled: false })),
    "<span>disabled</span>",
  );
  assert.equal(
    mod.renderToStaticMarkup(mod.createElement(SelectorProbe, { enabled: true })),
    "<span>7</span>",
  );
  assert.equal(
    mod.renderToStaticMarkup(mod.createElement(SelectorProbe, { enabled: false })),
    "<span>-1</span>",
  );
});
