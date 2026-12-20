import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

import { contentLanguageTag } from "../src/shared/ui-language.ts";

const baseCss = readFileSync(new URL("../src/styles/base.css", import.meta.url), "utf8");

test("Simplified Chinese uses an SC font before Japanese CJK fonts", () => {
  const stack = baseCss.match(/--font-ui-zh-hans-default:\s*([^;]+);/)?.[1];
  assert.ok(stack, "the Simplified Chinese font stack should be defined");
  assert.ok(stack.indexOf('"Microsoft YaHei UI"') >= 0);
  assert.ok(stack.indexOf('"Yu Gothic UI"') === -1);
  assert.match(baseCss, /:lang\(zh-CN\)[\s\S]*?font-family:\s*var\(--font-ui-zh-hans\)/);
});

test("Traditional Chinese uses a TC font stack for zh-Hant variants", () => {
  const stack = baseCss.match(/--font-ui-zh-hant-default:\s*([^;]+);/)?.[1];
  assert.ok(stack, "the Traditional Chinese font stack should be defined");
  assert.ok(stack.indexOf('"Microsoft JhengHei UI"') >= 0);
  assert.ok(stack.indexOf('"Yu Gothic UI"') === -1);
  assert.match(baseCss, /:lang\(zh-Hant\)[\s\S]*?font-family:\s*var\(--font-ui-zh-hant\)/);
});

test("bare recognition language codes receive script-appropriate language tags", () => {
  assert.equal(contentLanguageTag("zh"), "zh-CN");
  assert.equal(contentLanguageTag("ja"), "ja-JP");
  assert.equal(contentLanguageTag("ko"), "ko-KR");
  assert.equal(contentLanguageTag("zh_Hans"), "zh-Hans");
  assert.equal(contentLanguageTag("auto"), undefined);
  assert.equal(contentLanguageTag(null), undefined);
});
