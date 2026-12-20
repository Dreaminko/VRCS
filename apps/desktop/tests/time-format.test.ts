import assert from "node:assert/strict";
import test from "node:test";

import { conversationTime, timestamp } from "../src/shared/app-utils.ts";
import {
  currentTimeFormatPreference,
  isTimeFormatPreference,
  readTimeFormatPreference,
  resolveTimeFormat,
  subscribeTimeFormatPreference,
  timeFormatIntlOptions,
  updateTimeFormatPreference,
  writeTimeFormatPreference,
} from "../src/shared/time-format.ts";
import { formatLastCheckedTime } from "../src/updates/update-notes.ts";

function installFakeWindow(storage = new Map<string, string>()) {
  const previousWindow = Object.getOwnPropertyDescriptor(globalThis, "window");
  const handlers = new Map<string, (event: { key: string | null }) => void>();
  Object.defineProperty(globalThis, "window", {
    configurable: true,
    value: {
      localStorage: {
        getItem: (key: string) => storage.get(key) ?? null,
        setItem: (key: string, value: string) => storage.set(key, value),
        clear: () => storage.clear(),
      },
      addEventListener: (type: string, handler: (event: { key: string | null }) => void) => {
        handlers.set(type, handler);
      },
      removeEventListener: (type: string) => {
        handlers.delete(type);
      },
    },
  });
  return {
    handlers,
    storage,
    restore() {
      if (previousWindow) Object.defineProperty(globalThis, "window", previousWindow);
      else delete (globalThis as { window?: unknown }).window;
    },
  };
}

test("validates time format preferences", () => {
  assert.equal(isTimeFormatPreference("system"), true);
  assert.equal(isTimeFormatPreference("12h"), true);
  assert.equal(isTimeFormatPreference("24h"), true);
  assert.equal(isTimeFormatPreference("24"), false);
  assert.equal(isTimeFormatPreference("12"), false);
  assert.equal(isTimeFormatPreference(null), false);
  assert.equal(isTimeFormatPreference(undefined), false);
});

test("resolves time format preference against system default", () => {
  assert.equal(resolveTimeFormat("system", "12h"), "12h");
  assert.equal(resolveTimeFormat("system", "24h"), "24h");
  assert.equal(resolveTimeFormat("12h", "24h"), "12h");
  assert.equal(resolveTimeFormat("24h", "12h"), "24h");
  assert.deepEqual(timeFormatIntlOptions("12h"), { hour12: true });
  assert.deepEqual(timeFormatIntlOptions("24h"), { hourCycle: "h23" });
});

test("reads, writes, and clears time format preference with system fallback", () => {
  const fake = installFakeWindow();
  try {
    updateTimeFormatPreference("system");
    assert.equal(readTimeFormatPreference(), "system");
    assert.equal(currentTimeFormatPreference(), "system");

    fake.storage.set("vrcs.timeFormat", "12h");
    assert.equal(readTimeFormatPreference(), "12h");
    assert.equal(currentTimeFormatPreference(), "12h");

    fake.storage.set("vrcs.timeFormat", "invalid");
    assert.equal(readTimeFormatPreference(), "system");
    assert.equal(currentTimeFormatPreference(), "system");

    writeTimeFormatPreference("24h");
    assert.equal(fake.storage.get("vrcs.timeFormat"), "24h");
    assert.equal(currentTimeFormatPreference(), "24h");

    fake.storage.clear();
    assert.equal(currentTimeFormatPreference(), "system");
  } finally {
    fake.restore();
  }
});

test("falls back cleanly when window or localStorage throws", () => {
  const previousWindow = Object.getOwnPropertyDescriptor(globalThis, "window");
  delete (globalThis as { window?: unknown }).window;
  try {
    assert.equal(readTimeFormatPreference(), "system");
    writeTimeFormatPreference("12h");
    updateTimeFormatPreference("24h");
    assert.equal(currentTimeFormatPreference(), "24h");
  } finally {
    if (previousWindow) Object.defineProperty(globalThis, "window", previousWindow);
  }

  Object.defineProperty(globalThis, "window", {
    configurable: true,
    value: {
      localStorage: {
        getItem: () => { throw new Error("blocked"); },
        setItem: () => { throw new Error("blocked"); },
      },
      addEventListener: () => undefined,
      removeEventListener: () => undefined,
    },
  });
  try {
    assert.equal(readTimeFormatPreference(), "system");
    updateTimeFormatPreference("12h");
    assert.equal(currentTimeFormatPreference(), "12h");
  } finally {
    if (previousWindow) Object.defineProperty(globalThis, "window", previousWindow);
    else delete (globalThis as { window?: unknown }).window;
    // Reset module fallback state for subsequent tests.
    const fake = installFakeWindow();
    updateTimeFormatPreference("system");
    fake.restore();
  }
});

test("notifies subscribers for local updates and cross-window storage changes", () => {
  const fake = installFakeWindow();
  let calls = 0;
  const snapshots: string[] = [];
  try {
    updateTimeFormatPreference("system");
    const unsubscribe = subscribeTimeFormatPreference(() => {
      calls += 1;
      snapshots.push(currentTimeFormatPreference());
    });
    assert.equal(fake.handlers.has("storage"), true);

    updateTimeFormatPreference("12h");
    assert.equal(calls, 1);
    assert.deepEqual(snapshots, ["12h"]);

    fake.storage.set("vrcs.timeFormat", "24h");
    fake.handlers.get("storage")!({ key: "vrcs.timeFormat" });
    assert.deepEqual(snapshots, ["12h", "24h"]);

    fake.handlers.get("storage")!({ key: "vrcs.other" });
    assert.deepEqual(snapshots, ["12h", "24h"]);

    fake.storage.clear();
    fake.handlers.get("storage")!({ key: null });
    assert.deepEqual(snapshots, ["12h", "24h", "system"]);

    unsubscribe();
    assert.equal(fake.handlers.has("storage"), false);
  } finally {
    fake.restore();
  }
});

test("formats timestamps and last-checked times across locales in 12h and 24h modes", () => {
  const midnight = new Date(2026, 11, 4, 0, 5, 0).toISOString();
  const afternoon = new Date(2026, 11, 4, 21, 30, 0);
  const afternoonIso = afternoon.toISOString();
  const afternoonMs = afternoon.getTime();

  const locales = [
    { locale: "en-US", period12: /\bPM\b/i },
    { locale: "zh-CN", period12: /下午/ },
    { locale: "zh-Hant", period12: /下午|晚上/ },
    { locale: "ja-JP", period12: /午後/ },
  ] as const;

  for (const { locale, period12 } of locales) {
    const midnight24 = timestamp(midnight, locale, "24h");
    const midnight12 = timestamp(midnight, locale, "12h");
    assert.match(midnight24, /00:05/);
    assert.doesNotMatch(midnight24, /24:05/);
    assert.doesNotMatch(midnight24, /AM|PM|上午|下午|午前|午後/i);
    assert.notEqual(midnight12, midnight24);

    const evening24 = timestamp(afternoonIso, locale, "24h");
    const evening12 = timestamp(afternoonIso, locale, "12h");
    assert.match(evening24, /21:30/);
    assert.doesNotMatch(evening24, /AM|PM|上午|下午|午前|午後/i);
    assert.match(evening12, /0?9:30/);
    assert.match(evening12, period12);

    // Ensure toggling back to 24h does not return a stale cached 12h formatter.
    assert.equal(timestamp(afternoonIso, locale, "24h"), evening24);

    const checked24 = formatLastCheckedTime(afternoonMs, locale, "24h");
    const checked12 = formatLastCheckedTime(afternoonMs, locale, "12h");
    assert.ok(checked24 && checked12);
    assert.match(checked24, /21:30/);
    assert.doesNotMatch(checked24, /AM|PM|上午|下午|午前|午後/i);
    assert.match(checked12, /0?9:30/);
    assert.match(checked12, period12);
  }
});

test("formats conversationTime for today, yesterday, and older dates in 12h and 24h", () => {
  const now = new Date();
  const todayEvening = new Date(now.getFullYear(), now.getMonth(), now.getDate(), 21, 30, 0).toISOString();
  const yesterdayEvening = new Date(now.getFullYear(), now.getMonth(), now.getDate() - 1, 21, 30, 0).toISOString();
  const olderDate = new Date(2025, 0, 15, 21, 30, 0).toISOString();

  assert.equal(
    conversationTime(todayEvening, "en-US", "Today", "Yesterday", "24h"),
    "Today 21:30",
  );
  assert.match(
    conversationTime(todayEvening, "en-US", "Today", "Yesterday", "12h"),
    /^Today 0?9:30\sPM$/i,
  );
  assert.equal(
    conversationTime(yesterdayEvening, "en-US", "Today", "Yesterday", "24h"),
    "Yesterday 21:30",
  );
  assert.match(
    conversationTime(yesterdayEvening, "en-US", "Today", "Yesterday", "12h"),
    /^Yesterday 0?9:30\sPM$/i,
  );

  const older24 = conversationTime(olderDate, "zh-CN", "今天", "昨天", "24h");
  const older12 = conversationTime(olderDate, "zh-CN", "今天", "昨天", "12h");
  assert.match(older24, /1\/15/);
  assert.match(older24, /21:30/);
  assert.match(older12, /1\/15/);
  assert.match(older12, /下午0?9:30/);
});
