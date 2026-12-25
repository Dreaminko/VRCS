import assert from "node:assert/strict";
import test from "node:test";

import { ApiError } from "../src/core-client/api-error.ts";
import {
  extractCommandAiError,
  readNavigatePageParams,
  readNavigateSettingsParams,
} from "../src/search/command-ai-types.ts";

test("readNavigatePageParams accepts only valid desktop pages", () => {
  assert.equal(readNavigatePageParams({ page: "live" }), "live");
  assert.equal(readNavigatePageParams({ page: "learning" }), "learning");
  assert.equal(readNavigatePageParams({ page: "automation" }), "automation");
  assert.equal(readNavigatePageParams({ page: "settings" }), "settings");
  assert.equal(readNavigatePageParams({ page: "unknown" }), null);
  assert.equal(readNavigatePageParams({}), null);
});

test("readNavigateSettingsParams parses category, optional api_tab, and trimmed highlight_text", () => {
  assert.deepEqual(
    readNavigateSettingsParams({
      category: "api",
      api_tab: "models",
      highlight_text: "  Text AI  ",
    }),
    {
      category: "api",
      apiTab: "models",
      highlightText: "Text AI",
    },
  );
  assert.deepEqual(
    readNavigateSettingsParams({
      category: "translation",
      api_tab: "invalid",
      highlight_text: "   ",
    }),
    {
      category: "translation",
      apiTab: undefined,
      highlightText: undefined,
    },
  );
  assert.equal(readNavigateSettingsParams({}), null);
});

test("extractCommandAiError preserves ApiError code and falls back cleanly for generic errors", () => {
  const apiErr = new ApiError({
    code: "command_ai.not_configured",
    detail: "Configure a default Text AI model",
    status: 422,
  });
  assert.deepEqual(extractCommandAiError(apiErr), {
    message: "Configure a default Text AI model",
    code: "command_ai.not_configured",
  });
  assert.deepEqual(extractCommandAiError(new Error("boom")), {
    message: "boom",
  });
  assert.deepEqual(extractCommandAiError("raw error"), {
    message: "raw error",
  });
});
