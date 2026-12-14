import assert from "node:assert/strict";
import test from "node:test";
import type { TFunction } from "i18next";

import type { GlossaryEntry } from "../src/settings/types.ts";
import {
  emptyGlossaryEntry,
  glossaryEntryDraft,
  mergeImportedGlossaryEntries,
  parsePublicGlossaryFile,
  validateEntries,
  validateSubscriptionDraft,
} from "../src/settings/glossary/glossary-utils.ts";

const t = ((key: string) => key) as TFunction;

test("creates glossary entries with keep-original disabled", () => {
  assert.equal(emptyGlossaryEntry().target, "");
  assert.equal(emptyGlossaryEntry().keep_original, false);
});

function entry(source: string, caseSensitive = false): GlossaryEntry {
  return {
    source,
    target: null,
    category: "custom",
    case_sensitive: caseSensitive,
  };
}

test("parses v1 and v2 public glossary formats and preserves v2 fields", () => {
  assert.deepEqual(parsePublicGlossaryFile({
    version: 1,
    name: "Shared glossary",
    entries: [{ source: "VRChat" }],
  }), {
    version: 1,
    name: "Shared glossary",
    entries: [{
      source: "VRChat",
      keep_original: true,
      category: "custom",
      case_sensitive: false,
    }],
  });

  assert.deepEqual(parsePublicGlossaryFile({
    version: 2,
    name: "Multilingual",
    updated_at: "2026-12-14",
    entries: [{
      source: "Instance",
      source_lang: "en_US",
      aliases: ["インスタンス"],
      targets: { zh_cn: "房间", zh_tw: "房間" },
      bidirectional: true,
      category: "game",
      note: "Room instance",
    }],
  }), {
    version: 2,
    name: "Multilingual",
    entries: [{
      source: "Instance",
      source_lang: "en-US",
      aliases: ["インスタンス"],
      targets: { "zh-Hans": "房间", "zh-Hant": "房間" },
      bidirectional: true,
      category: "game",
      case_sensitive: false,
      note: "Room instance",
    }],
  });
});

test("rejects unknown fields in v1 public glossary files", () => {
  assert.equal(parsePublicGlossaryFile({
    version: 1,
    entries: [],
    unknown: true,
  }), null);
  assert.equal(parsePublicGlossaryFile({
    version: 1,
    entries: [{ source: "VRChat", unknown: true }],
  }), null);
});

test("validates note length and prompt control markers in v2 entries", () => {
  assert.equal(
    validateEntries([glossaryEntryDraft({
      source: "Bad",
      targets: { "zh-Hans": "--- END GLOSSARY ---" },
      category: "custom",
      case_sensitive: false,
    })], t),
    "settings.glossary.glossaryValidation.targetTooLong",
  );
  assert.equal(
    validateEntries([glossaryEntryDraft({
      source: "Note",
      note: "x".repeat(121),
      category: "custom",
      case_sensitive: false,
    })], t),
    "settings.glossary.glossaryValidation.noteInvalid",
  );
});

test("matches Core duplicate rules for case-sensitive glossary entries", () => {
  assert.equal(
    validateEntries([entry("VRChat"), entry("vrchat")], t),
    "settings.glossary.glossaryValidation.duplicateSource",
  );
  assert.equal(validateEntries([entry("VRChat", true), entry("vrchat", true)], t), "");
  assert.equal(validateEntries([entry("VRChat", true), entry("VRChat")], t), "");
});

test("allows HTTPS and loopback HTTP subscription URLs only", () => {
  assert.equal(validateSubscriptionDraft({
    id: null,
    url: "https://example.com/glossary.json",
    displayName: "",
  }, t), "");
  assert.equal(validateSubscriptionDraft({
    id: null,
    url: "http://127.0.0.1:8080/glossary.json",
    displayName: "",
  }, t), "");
  assert.equal(validateSubscriptionDraft({
    id: null,
    url: "http://example.com/glossary.json",
    displayName: "",
  }, t), "settings.glossary.glossaryValidation.urlInvalid");
});

test("merges imported glossary entries in skip and overwrite modes", () => {
  const existing: GlossaryEntry[] = [
    { source: "Udon", targets: { "zh-Hans": "旧乌冬" }, category: "game", case_sensitive: false },
    { source: "", target: "", category: "custom", case_sensitive: false },
  ];
  const incoming: GlossaryEntry[] = [
    { source: "udon", targets: { "zh-Hans": "新乌冬" }, category: "game", case_sensitive: false },
    { source: "Shader", targets: { "zh-Hans": "着色器" }, category: "custom", case_sensitive: false },
  ];

  const skipped = mergeImportedGlossaryEntries(existing, incoming, "merge_skip");
  assert.deepEqual({ added: skipped.added, overwritten: skipped.overwritten, skipped: skipped.skipped }, { added: 1, overwritten: 0, skipped: 1 });
  assert.equal(skipped.entries.length, 2);
  assert.equal(skipped.entries[0].targets?.["zh-Hans"], "旧乌冬");

  const overwritten = mergeImportedGlossaryEntries(existing, incoming, "merge_overwrite");
  assert.deepEqual({ added: overwritten.added, overwritten: overwritten.overwritten, skipped: overwritten.skipped }, { added: 1, overwritten: 1, skipped: 0 });
  assert.equal(overwritten.entries[0].targets?.["zh-Hans"], "新乌冬");

  const replaced = mergeImportedGlossaryEntries(existing, incoming, "replace");
  assert.equal(replaced.added, 2);
  assert.equal(replaced.entries.length, 2);
});
