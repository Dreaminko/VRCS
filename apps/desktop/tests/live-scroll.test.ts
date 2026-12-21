import assert from "node:assert/strict";
import test from "node:test";
import {
  easeOutCubic,
  LIVE_SCROLL_RETURN_MAX_DURATION_MS,
  LIVE_SCROLL_RETURN_MIN_DURATION_MS,
  planReturnToBottomScroll,
  shouldFollowLiveScroll,
} from "../src/shared/lib/live-scroll.ts";

test("stops following as soon as the user scrolls upward", () => {
  assert.equal(shouldFollowLiveScroll(true, {
    scrollTop: 499,
    previousScrollTop: 520,
    scrollHeight: 1000,
    clientHeight: 480,
  }), false);
});

test("keeps following while new content increases the distance from the bottom", () => {
  assert.equal(shouldFollowLiveScroll(true, {
    scrollTop: 520,
    previousScrollTop: 520,
    scrollHeight: 1100,
    clientHeight: 480,
  }), true);
});

test("keeps following when shorter final text clamps the scroll offset", () => {
  assert.equal(shouldFollowLiveScroll(true, {
    scrollTop: 520,
    previousScrollTop: 1500,
    scrollHeight: 1000,
    clientHeight: 480,
  }), true);
  // The next delta must still follow even though it has grown beyond the bottom.
  assert.equal(shouldFollowLiveScroll(true, {
    scrollTop: 520,
    previousScrollTop: 520,
    scrollHeight: 1100,
    clientHeight: 480,
  }), true);
});

test("keeps following when a taller viewport clamps the scroll offset", () => {
  assert.equal(shouldFollowLiveScroll(true, {
    scrollTop: 520,
    previousScrollTop: 680,
    scrollHeight: 1000,
    clientHeight: 480,
  }), true);
});

test("layout clamping does not resume following for someone reading history", () => {
  assert.equal(shouldFollowLiveScroll(false, {
    scrollTop: 520,
    previousScrollTop: 600,
    scrollHeight: 1000,
    clientHeight: 480,
  }), false);
});

test("scrolling above the clamped bottom still pauses following", () => {
  assert.equal(shouldFollowLiveScroll(true, {
    scrollTop: 499,
    previousScrollTop: 1500,
    scrollHeight: 1000,
    clientHeight: 480,
  }), false);
});

test("keeps following when all content fits after the preview shrinks", () => {
  assert.equal(shouldFollowLiveScroll(true, {
    scrollTop: 0,
    previousScrollTop: 300,
    scrollHeight: 480,
    clientHeight: 480,
  }), true);
});

test("resumes following only after the user returns to the bottom", () => {
  assert.equal(shouldFollowLiveScroll(false, {
    scrollTop: 400,
    previousScrollTop: 360,
    scrollHeight: 1000,
    clientHeight: 480,
  }), false);
  assert.equal(shouldFollowLiveScroll(false, {
    scrollTop: 500,
    previousScrollTop: 400,
    scrollHeight: 1000,
    clientHeight: 480,
  }), true);
});

test("return-to-bottom animates directly for short distances", () => {
  const plan = planReturnToBottomScroll({
    scrollTop: 2000,
    scrollHeight: 3000,
    clientHeight: 600,
  });
  assert.equal(plan.jumped, false);
  assert.equal(plan.startScrollTop, 2000);
  assert.equal(plan.maxScrollTop, 2400);
  assert.ok(plan.durationMs >= LIVE_SCROLL_RETURN_MIN_DURATION_MS);
  assert.ok(plan.durationMs <= LIVE_SCROLL_RETURN_MAX_DURATION_MS);
});

test("return-to-bottom jumps near the bottom for long conversations", () => {
  const plan = planReturnToBottomScroll({
    scrollTop: 500,
    scrollHeight: 40_000,
    clientHeight: 800,
  });
  assert.equal(plan.jumped, true);
  assert.equal(plan.maxScrollTop, 39_200);
  assert.equal(plan.maxScrollTop - plan.startScrollTop, 1200);
  assert.equal(plan.durationMs, LIVE_SCROLL_RETURN_MAX_DURATION_MS);
});

test("easeOutCubic starts fast and settles cleanly", () => {
  assert.equal(easeOutCubic(-0.2), 0);
  assert.equal(easeOutCubic(0), 0);
  assert.equal(easeOutCubic(1), 1);
  assert.equal(easeOutCubic(1.5), 1);
  assert.ok(easeOutCubic(0.5) > 0.5);
  assert.ok(easeOutCubic(0.25) < easeOutCubic(0.75));
});
