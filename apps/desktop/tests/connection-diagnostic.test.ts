import assert from "node:assert/strict";
import test from "node:test";

import { connectionTestOutcome } from "../src/providers/connection-diagnostic.ts";
import type { ConnectionDiagnostic } from "../src/providers/types.ts";

const completion: ConnectionDiagnostic = {
  ok: true,
  tested_model: "Custom/A",
  model_source: "requested",
  checks: [{ name: "completion", status: "passed" }],
};

test("an explicit model needs confirmation of that exact request", () => {
  const outcome = (overrides: Partial<ConnectionDiagnostic>) =>
    connectionTestOutcome({ ...completion, ...overrides }, "text_translation", " Custom/A ");
  assert.equal(outcome({}), "passed");
  assert.equal(outcome({ tested_model: "custom/a" }), "unverified");
  assert.equal(outcome({ tested_model: undefined }), "unverified");
  assert.equal(outcome({ model_source: "automatic" }), "unverified");
  assert.equal(connectionTestOutcome(completion, "text_translation", " "), "unverified");
});

test("a catalog response or the wrong capability cannot trigger activation", () => {
  assert.equal(connectionTestOutcome({ ok: true }, "text_generation"), "unverified");
  assert.equal(connectionTestOutcome({
    ok: true, checks: [{ name: "models", status: "passed" }],
  }, "text_generation"), "unverified");
  assert.equal(connectionTestOutcome(completion, "speech_to_text"), "unverified");
  assert.equal(connectionTestOutcome({
    ok: true, checks: [{ name: "recognition", status: "passed" }],
  }, "speech_to_text"), "passed");
});

test("a failed check vetoes success and a catalog warning allows a working model", () => {
  assert.equal(connectionTestOutcome({ ...completion, ok: false }, "text_generation"), "failed");
  assert.equal(connectionTestOutcome({
    ...completion, checks: [
      { name: "completion", status: "passed" }, { name: "streaming", status: "failed" },
    ],
  }, "text_generation"), "failed");
  assert.equal(connectionTestOutcome({
    ...completion, model_source: "configured", checks: [
      { name: "models", status: "warning" }, { name: "completion", status: "passed" },
    ],
  }, "text_generation"), "passed");
});
