import assert from "node:assert/strict";
import test from "node:test";
import type { TestContext } from "node:test";

import {
  buildLanguageDropdownOptions,
  buildSwapItemTextPatch,
  isSourceTranslationUsable,
  normalizeLearningLanguage,
  resolveLearningLanguages,
  swapLearningLanguages,
} from "../src/learning/language-control.ts";
import {
  learningPreferencesSnapshot,
  readCardTemplatePreferences,
  readLearningPreferences,
  subscribeLearningPreferences,
  updateCardTemplatePreferences,
  updateLearningPreferences,
  legacyLearningBinding,
  clearLegacyLearningBinding,
} from "../src/learning/preferences.ts";

test("follows the app language for new, missing, or invalid preferences", () => {
  for (const value of [null, "{", "{}", '{"explanationLanguage":"invalid locale"}']) {
    assert.equal(readLearningPreferences(value).explanationLanguage, "ui");
  }
});

test("preserves saved language choices, AI configuration, and legacy detail levels", () => {
  for (const explanationLanguage of ["zh-CN", "en-US", "ja-JP", "zh-Hant", "fr-FR", "ui"]) {
    const saved = { profileId: "profile-one", model: "model-one", explanationLanguage };
    const normalizedExplainIn = explanationLanguage === "ui" ? null : normalizeLearningLanguage(explanationLanguage);
    assert.deepEqual(readLearningPreferences(JSON.stringify({
      ...saved,
      explanationLevel: "standard",
    })), {
      ...saved,
      speakingLanguages: [],
      defaultSpeakingLanguage: "auto",
      explainInLanguages: normalizedExplainIn ? [normalizedExplainIn] : [],
      explanationLevel: "intermediate",
      showOriginalSource: true,
      thinkingEnabled: false,
      reasoningControl: null,
    });
  }
});

test("defaults old preferences to disabled thinking and preserves saved reasoning controls", () => {
  const legacy = readLearningPreferences('{"profileId":"profile-one","model":"model-one"}');
  assert.equal(legacy.thinkingEnabled, false);
  assert.equal(legacy.reasoningControl, null);
  for (const reasoningControl of [
    { type: "effort", value: "high" },
    { type: "budget_tokens", value: 4096 },
    { type: "budget_tokens", value: -1 },
  ]) {
    const saved = readLearningPreferences(JSON.stringify({ thinkingEnabled: true, reasoningControl }));
    assert.equal(saved.thinkingEnabled, true);
    assert.deepEqual(saved.reasoningControl, reasoningControl);
  }
});

test("ignores malformed saved thinking controls", () => {
  for (const reasoningControl of [
    { type: "effort", value: "" },
    { type: "effort", value: " high " },
    { type: "budget_tokens", value: -2 },
    { type: "budget_tokens", value: 2.5 },
    { type: "budget_tokens", value: 4_294_967_296 },
    { type: "other", value: "high" },
  ]) {
    const saved = readLearningPreferences(JSON.stringify({ thinkingEnabled: "true", reasoningControl }));
    assert.equal(saved.thinkingEnabled, false);
    assert.equal(saved.reasoningControl, null);
  }
});

function mockWindow(t: TestContext) {
  const previous = Object.getOwnPropertyDescriptor(globalThis, "window");
  let saved: string | null = null;
  const target = Object.assign(new EventTarget(), {
    localStorage: {
      getItem: () => saved,
      setItem: (_key: string, value: string) => { saved = value; },
    },
  });
  Object.defineProperty(globalThis, "window", { configurable: true, value: target });
  t.after(() => {
    if (previous) Object.defineProperty(globalThis, "window", previous);
    else Reflect.deleteProperty(globalThis, "window");
  });
  return target;
}

test("synchronizes display preferences without storing model bindings", (t) => {
  mockWindow(t);
  const first: string[] = [];
  const second: string[] = [];
  const readLanguage = () => readLearningPreferences(learningPreferencesSnapshot()).explanationLanguage;
  const stopFirst = subscribeLearningPreferences(() => first.push(readLanguage()));
  const stopSecond = subscribeLearningPreferences(() => second.push(readLanguage()));
  try {
    updateLearningPreferences((current) => ({ ...current, model: "model-one" }));
    assert.equal(readLanguage(), "ui");
    updateLearningPreferences((current) => ({ ...current, explanationLanguage: "zh-Hant" }));
    assert.deepEqual(first, ["ui", "zh-Hant"]);
    assert.deepEqual(second, first);
    assert.equal(readLearningPreferences(learningPreferencesSnapshot()).model, "");

    stopFirst();
    updateLearningPreferences((current) => ({ ...current, explanationLanguage: "ui" }));
    assert.deepEqual(first, ["ui", "zh-Hant"]);
    assert.deepEqual(second, ["ui", "zh-Hant", "ui"]);
    assert.equal(readLanguage(), "ui");
  } finally {
    stopFirst();
    stopSecond();
  }
});

test("keeps legacy bindings for import and clears only model fields after migration", (t) => {
  const target = mockWindow(t);
  target.localStorage.setItem("vrcs.learning.preferences.v1", JSON.stringify({
    profileId: "old-profile", model: "old-model", thinkingEnabled: true,
    reasoningControl: { type: "effort", value: "high" }, explanationLanguage: "ja-JP", explanationLevel: "advanced",
  }));
  updateLearningPreferences((current) => ({ ...current, explanationLanguage: "zh-Hant" }));
  assert.deepEqual(legacyLearningBinding(learningPreferencesSnapshot()), {
    profile_id: "old-profile", model: "old-model", use_default_model: false, thinking_enabled: true,
    reasoning_control: { type: "effort", value: "high" },
  });
  clearLegacyLearningBinding();
  assert.equal(legacyLearningBinding(learningPreferencesSnapshot()), null);
  assert.deepEqual(JSON.parse(learningPreferencesSnapshot()!), {
    speakingLanguages: [],
    defaultSpeakingLanguage: "auto",
    explainInLanguages: ["zh-Hant", "ja"],
    explanationLanguage: "zh-Hant",
    explanationLevel: "advanced",
    showOriginalSource: true,
  });
});

test("resolves and swaps Speaking and Explain In even outside preset lists", () => {
  const preferences = readLearningPreferences(JSON.stringify({
    speakingLanguages: ["ja", "en"],
    defaultSpeakingLanguage: "ja",
    explainInLanguages: ["zh-Hans"],
    explanationLanguage: "zh-Hans",
  }));
  const initial = resolveLearningLanguages({
    itemSourceLanguage: "ja",
    preferences,
    uiLocale: "en-US",
  });
  assert.equal(initial.effectiveSpeakingLanguage, "ja");
  assert.equal(initial.explainInLanguage, "zh-Hans");
  assert.equal(initial.canSwap, true);

  const swapped = swapLearningLanguages(initial.effectiveSpeakingLanguage, initial.explainInLanguage);
  assert.deepEqual(swapped, { speakingLanguage: "zh-Hans", explanationLanguage: "ja" });

  const afterSwap = resolveLearningLanguages({
    itemSourceLanguage: "ja",
    preferences,
    itemOverride: swapped!,
    uiLocale: "en-US",
  });
  assert.equal(afterSwap.effectiveSpeakingLanguage, "zh-Hans");
  assert.equal(afterSwap.explainInLanguage, "ja");

  // Swapped languages stay selectable in dropdowns even when outside presets.
  const speakingOptions = buildLanguageDropdownOptions(preferences.speakingLanguages, afterSwap.speakingValue, "en-US");
  const explainInOptions = buildLanguageDropdownOptions(preferences.explainInLanguages, afterSwap.explainInLanguage, "en-US");
  assert.ok(speakingOptions.some((option) => option.value === "zh-Hans"));
  assert.ok(explainInOptions.some((option) => option.value === "ja"));
});

test("notifies consumers when another window changes or clears preferences", (t) => {
  const target = mockWindow(t);
  let changes = 0;
  const stop = subscribeLearningPreferences(() => { changes += 1; });
  try {
    for (const key of ["unrelated", "vrcs.learning.preferences.v1", null]) {
      target.dispatchEvent(Object.assign(new Event("storage"), { key }));
    }
    assert.equal(changes, 2);
  } finally {
    stop();
  }
});

test("normalizes and persists card template overrides, custom card types, and custom blocks", (t) => {
  mockWindow(t);
  updateCardTemplatePreferences((current) => ({
    cardTemplates: {
      ...current.cardTemplates,
      vocabulary: {
        front: ["grammar_points", "grammar_points", "custom:blk_1"],
        back: ["reading", "meaning", "grammar_points", "custom:missing"],
      },
    },
    customCardTemplates: [
      { id: "kanji_recall", name: "汉字回忆卡", baseType: "vocabulary", front: [], back: ["reading", "custom:blk_1"] },
      { id: "bad id!", name: "Ignored", baseType: "sentence", front: [], back: [] },
    ],
    customCardBlocks: [
      { id: "blk_1", name: "词源", prompt: "说明词源" },
      { id: "blk_blank", name: "Invalid", prompt: "   " },
    ],
  }));
  const loaded = readCardTemplatePreferences(learningPreferencesSnapshot());
  assert.deepEqual(loaded.cardTemplates.vocabulary, {
    front: ["grammar_points", "custom:blk_1"],
    back: ["reading", "meaning"],
  });
  assert.equal(loaded.customCardTemplates.length, 1);
  assert.equal(loaded.customCardTemplates[0]?.id, "kanji_recall");
  assert.deepEqual(loaded.customCardTemplates[0]?.back, ["reading", "custom:blk_1"]);
  assert.deepEqual(loaded.customCardBlocks, [{ id: "blk_1", name: "词源", prompt: "说明词源" }]);

  // Deleting a custom block prunes its references across built-in and custom templates.
  updateCardTemplatePreferences((current) => ({
    ...current,
    customCardBlocks: [],
  }));
  const pruned = readCardTemplatePreferences(learningPreferencesSnapshot());
  assert.deepEqual(pruned.customCardBlocks, []);
  assert.deepEqual(pruned.cardTemplates.vocabulary.front, ["grammar_points"]);
  assert.deepEqual(pruned.customCardTemplates[0]?.back, ["reading"]);
});

test("keeps detected item language over mismatched defaultSpeakingLanguage and builds swap patches", () => {
  const prefs = readLearningPreferences(JSON.stringify({
    speakingLanguages: ["ko", "zh-Hant"],
    defaultSpeakingLanguage: "ko",
    explainInLanguages: ["en"],
    explanationLanguage: "en",
  }));

  const mismatched = resolveLearningLanguages({
    itemSourceLanguage: "en",
    preferences: prefs,
    uiLocale: "en-US",
  });
  assert.equal(mismatched.speakingValue, "auto");
  assert.equal(mismatched.effectiveSpeakingLanguage, "en");

  const chinesePrefs = readLearningPreferences(JSON.stringify({
    speakingLanguages: ["zh-Hant"],
    defaultSpeakingLanguage: "zh-Hant",
    explainInLanguages: ["en"],
    explanationLanguage: "en",
  }));
  const scriptPreserved = resolveLearningLanguages({
    itemSourceLanguage: "zh-Hans",
    preferences: chinesePrefs,
    uiLocale: "en-US",
  });
  assert.equal(scriptPreserved.effectiveSpeakingLanguage, "zh-Hant");

  assert.equal(
    isSourceTranslationUsable(
      { source_translation: "어떻게 하는지 찾아내라.", source_language: "en", source_translation_language: "ko" },
      "en",
      "en",
    ),
    false,
  );
  assert.deepEqual(
    buildSwapItemTextPatch(
      {
        working_text: "Figure out how to do it.",
        source_translation: "어떻게 하는지 찾아내라.",
        source_language: "en",
        source_translation_language: null,
      },
      "Figure out how to do it.",
      "",
      "ko",
      "en",
    ),
    {
      working_text: "어떻게 하는지 찾아내라.",
      source_translation: "Figure out how to do it.",
      source_language: "ko",
      source_translation_language: "en",
    },
  );
});

test("defaults showOriginalSource to true and persists toggle updates", (t) => {
  mockWindow(t);
  assert.equal(readLearningPreferences(null).showOriginalSource, true);
  assert.equal(readLearningPreferences("{}").showOriginalSource, true);
  updateLearningPreferences((current) => ({ ...current, showOriginalSource: false }));
  assert.equal(readLearningPreferences(learningPreferencesSnapshot()).showOriginalSource, false);
  updateLearningPreferences((current) => ({ ...current, showOriginalSource: true }));
  assert.equal(readLearningPreferences(learningPreferencesSnapshot()).showOriginalSource, true);
});

test("ignores stale itemSourceLanguage after editing workingText or when script mismatches", () => {
  const enFrPrefs = readLearningPreferences(JSON.stringify({
    speakingLanguages: ["en"],
    defaultSpeakingLanguage: "en",
    explainInLanguages: ["fr"],
    explanationLanguage: "fr",
  }));

  const editedEn = resolveLearningLanguages({
    itemSourceLanguage: "fr",
    sourceText: "Le chat dort.",
    workingText: "The cat sleeps.",
    preferences: enFrPrefs,
    uiLocale: "fr-FR",
  });
  assert.equal(editedEn.speakingValue, "en");
  assert.equal(editedEn.effectiveSpeakingLanguage, "en");
  assert.equal(editedEn.explainInLanguage, "fr");

  const koPrefs = readLearningPreferences(JSON.stringify({
    speakingLanguages: ["ko"],
    defaultSpeakingLanguage: "ko",
    explainInLanguages: ["en"],
    explanationLanguage: "en",
  }));
  const scriptRecovered = resolveLearningLanguages({
    itemSourceLanguage: "en",
    sourceText: "고양이는 우주선 안에 넣어진 후 우주로 갔다.",
    workingText: "고양이는 우주선 안에 넣어진 후 우주로 갔다.",
    preferences: koPrefs,
    uiLocale: "en-US",
  });
  assert.equal(scriptRecovered.effectiveSpeakingLanguage, "ko");
});
