import assert from "node:assert/strict";
import test from "node:test";

import { restoreListItemAtIndex } from "../src/shared/ui/undo-list.ts";

test("restoreListItemAtIndex restores a removed item at its original index", () => {
  const current = [{ id: "a" }, { id: "c" }];
  const restored = restoreListItemAtIndex(
    current,
    { id: "b" },
    1,
    (item) => item.id === "b",
  );
  assert.deepEqual(restored, [{ id: "a" }, { id: "b" }, { id: "c" }]);
  assert.deepEqual(current, [{ id: "a" }, { id: "c" }]);
});

test("restoreListItemAtIndex clamps out-of-range indices to current list bounds", () => {
  const current = [{ id: "a" }];
  assert.deepEqual(
    restoreListItemAtIndex(current, { id: "z" }, 10, (item) => item.id === "z"),
    [{ id: "a" }, { id: "z" }],
  );
  assert.deepEqual(
    restoreListItemAtIndex(current, { id: "first" }, -3, (item) => item.id === "first"),
    [{ id: "first" }, { id: "a" }],
  );
});

test("restoreListItemAtIndex skips restoration when the user already re-added a duplicate", () => {
  const current = [{ id: "ja" }, { id: "en" }];
  const restored = restoreListItemAtIndex(
    current,
    { id: "en" },
    0,
    (item) => item.id === "en",
  );
  assert.equal(restored, current);
});

test("restoreListItemAtIndex respects an optional maximum list length", () => {
  const current = [{ id: "1" }, { id: "2" }, { id: "3" }];
  const restored = restoreListItemAtIndex(
    current,
    { id: "4" },
    1,
    (item) => item.id === "4",
    3,
  );
  assert.equal(restored, current);
});
