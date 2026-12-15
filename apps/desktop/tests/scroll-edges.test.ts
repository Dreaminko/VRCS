import assert from "node:assert/strict";
import test from "node:test";

import {
  DEFAULT_SCROLL_EDGE_RAMP,
  DEFAULT_SCROLL_EDGE_THRESHOLD,
  NO_SCROLL_EDGES,
  measureScrollEdges,
} from "../src/shared/lib/scroll-edges.ts";

test("returns no visible edges when content fits or metrics are invalid", () => {
  assert.deepEqual(
    measureScrollEdges({ scrollTop: 0, scrollHeight: 300, clientHeight: 300 }),
    NO_SCROLL_EDGES,
  );
  assert.deepEqual(
    measureScrollEdges({ scrollTop: 0, scrollHeight: 302, clientHeight: 300 }),
    NO_SCROLL_EDGES,
  );
  assert.deepEqual(
    measureScrollEdges({ scrollTop: 0, scrollHeight: 0, clientHeight: 0 }),
    NO_SCROLL_EDGES,
  );
  assert.deepEqual(
    measureScrollEdges({ scrollTop: 0, scrollHeight: 400, clientHeight: 0 }),
    NO_SCROLL_EDGES,
  );
  assert.deepEqual(
    measureScrollEdges({ scrollTop: Number.NaN, scrollHeight: 400, clientHeight: 200 }),
    NO_SCROLL_EDGES,
  );
  assert.deepEqual(
    measureScrollEdges({ scrollTop: 0, scrollHeight: 400, clientHeight: 200 }, Number.POSITIVE_INFINITY),
    NO_SCROLL_EDGES,
  );
  assert.deepEqual(
    measureScrollEdges({ scrollTop: 0, scrollHeight: 400, clientHeight: 200 }, DEFAULT_SCROLL_EDGE_THRESHOLD, 0),
    NO_SCROLL_EDGES,
  );
});

test("tracks top and bottom overflow edges and continuous ramp progress across scroll positions", () => {
  assert.deepEqual(
    measureScrollEdges({ scrollTop: 0, scrollHeight: 600, clientHeight: 240 }),
    { top: false, bottom: true, topProgress: 0, bottomProgress: 1 },
  );
  assert.deepEqual(
    measureScrollEdges({ scrollTop: DEFAULT_SCROLL_EDGE_THRESHOLD, scrollHeight: 600, clientHeight: 240 }),
    { top: false, bottom: true, topProgress: 0, bottomProgress: 1 },
  );
  assert.deepEqual(
    measureScrollEdges({
      scrollTop: DEFAULT_SCROLL_EDGE_THRESHOLD + DEFAULT_SCROLL_EDGE_RAMP / 2,
      scrollHeight: 600,
      clientHeight: 240,
    }),
    { top: true, bottom: true, topProgress: 0.5, bottomProgress: 1 },
  );
  assert.deepEqual(
    measureScrollEdges({ scrollTop: 180, scrollHeight: 600, clientHeight: 240 }),
    { top: true, bottom: true, topProgress: 1, bottomProgress: 1 },
  );
  assert.deepEqual(
    measureScrollEdges({
      scrollTop: 600 - 240 - DEFAULT_SCROLL_EDGE_THRESHOLD,
      scrollHeight: 600,
      clientHeight: 240,
    }),
    { top: true, bottom: false, topProgress: 1, bottomProgress: 0 },
  );
  assert.deepEqual(
    measureScrollEdges({
      scrollTop: 600 - 240 - DEFAULT_SCROLL_EDGE_THRESHOLD - DEFAULT_SCROLL_EDGE_RAMP / 4,
      scrollHeight: 600,
      clientHeight: 240,
    }),
    { top: true, bottom: true, topProgress: 1, bottomProgress: 0.25 },
  );
});

test("handles negative or overscrolled scrollTop values cleanly", () => {
  assert.deepEqual(
    measureScrollEdges({ scrollTop: -6, scrollHeight: 600, clientHeight: 240 }),
    { top: false, bottom: true, topProgress: 0, bottomProgress: 1 },
  );
  assert.deepEqual(
    measureScrollEdges({ scrollTop: 400, scrollHeight: 600, clientHeight: 240 }),
    { top: true, bottom: false, topProgress: 1, bottomProgress: 0 },
  );
});
