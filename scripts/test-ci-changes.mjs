import assert from "node:assert/strict";
import { test } from "node:test";
import { classifyChanges } from "./ci-changes.mjs";

const none = {
  rust: false,
  frontend: false,
  docsDrift: false,
  packaging: false,
  cargoAudit: false,
  npmAudit: false,
};
const expectFlags = (overrides = {}) => ({ ...none, ...overrides });

for (const [file, expected] of [
  ["README.md", {}],
  ["docs/CONFIGURATION.md", { docsDrift: true }],
  ["docs/CONTRIBUTING.md", { docsDrift: true }],
  ["Cargo.toml", { rust: true }],
  ["Cargo.lock", { rust: true, cargoAudit: true }],
  ["deny.toml", { cargoAudit: true }],
  [".cargo/config.toml", { rust: true }],
  ["core/src/lib.rs", { rust: true }],
  ["crates/player-audio-scan/src/lib.rs", { rust: true }],
  ["scripts/run-tauri.ps1", { rust: true }],
  ["scripts/run-tauri.mjs", { rust: true }],
  ["scripts/check-rust.ps1", { rust: true }],
  ["scripts/test-check-rust.ps1", { rust: true }],
  ["scripts/prepare-qwen-runtime.ps1", { rust: true }],
  ["scripts/update-llama-runtime.ps1", { rust: true }],
  ["scripts/update-models-dev.ps1", { rust: true }],
  ["packaging/linux/app.vrcs.network-capture.policy", { rust: true, packaging: true }],
  ["packaging/linux/postinst", { rust: true, packaging: true }],
  ["packaging/macos/Info.plist", { rust: true, packaging: true }],
  ["packaging/macos/Entitlements.plist", { rust: true, packaging: true }],
  ["package.json", { frontend: true }],
  ["package-lock.json", { frontend: true, npmAudit: true }],
  ["scripts/check-frontend-boundaries.mjs", { frontend: true }],
  ["scripts/check-styles.mjs", { frontend: true }],
  ["scripts/test-check-styles.mjs", { frontend: true }],
  ["scripts/dev-vr.mjs", { frontend: true }],
  ["scripts/dev-vr.test.mjs", { frontend: true }],
  ["apps/desktop/src/App.tsx", { frontend: true }],
  ["apps/desktop/src/i18n/locales/en-US.json", { rust: true, frontend: true }],
  ["apps/desktop/src/lan-display/LanDisplayApp.tsx", { rust: true, frontend: true }],
  ["apps/desktop/lan-display.html", { rust: true, frontend: true }],
  ["apps/desktop/vite.lan-display.config.ts", { rust: true, frontend: true }],
  ["apps/desktop/src/about/project-links.json", { rust: true, frontend: true }],
  ["apps/desktop/src-tauri/src/lib.rs", { rust: true, frontend: true }],
  [".github/workflows/ci.yml", { rust: true, frontend: true, packaging: true, cargoAudit: true, npmAudit: true }],
  ...["preview", "release", "nightly"].map((name) => [`.github/workflows/${name}.yml`, { rust: true, frontend: true, packaging: true }]),
  ...["ci-changes.mjs", "test-ci-changes.mjs", "find-release-ci.mjs", "test-release-ci.mjs", "release-metadata.mjs", "test-release-metadata.mjs", "changelog-utils.mjs", "nightly-release.mjs", "build-linux-release.mjs", "build-macos-release.mjs", "install-linux-deps.sh", "verify-linux-package.sh", "build-release.ps1", "write-release-metadata.ps1"].map((name) => [`scripts/${name}`, { rust: true, frontend: true, packaging: true }]),
]) {
  test(`selects required checks for ${file}`, () => {
    assert.deepEqual(classifyChanges([file]), expectFlags(expected));
  });
}
test("full release validation includes unchanged areas", () => {
  assert.deepEqual(
    classifyChanges(["README.md"], true),
    expectFlags({ rust: true, frontend: true, docsDrift: true, packaging: true, cargoAudit: true, npmAudit: true }),
  );
});
test("independent changed areas accumulate", () => {
  assert.deepEqual(
    classifyChanges(["core/src/lib.rs", "apps/desktop/src/App.tsx"]),
    expectFlags({ rust: true, frontend: true }),
  );
  assert.deepEqual(
    classifyChanges(["docs/CONFIGURATION.md", "apps/desktop/src/App.tsx"]),
    expectFlags({ frontend: true, docsDrift: true }),
  );
  assert.deepEqual(
    classifyChanges(["docs/CONTRIBUTING.md", "Cargo.lock", "package-lock.json"]),
    expectFlags({ rust: true, frontend: true, docsDrift: true, cargoAudit: true, npmAudit: true }),
  );
});
