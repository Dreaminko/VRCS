import { execFileSync } from "node:child_process";
import { appendFileSync } from "node:fs";
import { resolve } from "node:path";
import { fileURLToPath } from "node:url";

export function classifyChanges(files, full = false) {
  let rust = full;
  let frontend = full;
  let docsDrift = full;
  let packaging = full;
  let cargoAudit = full;
  let npmAudit = full;
  for (const file of files) {
    const workflow = /^\.github\/workflows\/(ci|release|preview|nightly)\.yml$/.test(file);
    const releaseScript = /^scripts\/(?:build-.*release|install-linux-deps|verify-linux-package|release-metadata|write-release-metadata|test-release-metadata|find-release-ci|test-release-ci|ci-changes|test-ci-changes|changelog-utils|nightly-release)\.(?:ps1|mjs|sh)$/.test(file);
    const packagingDir = /^packaging\/(?:linux|macos)\//.test(file);
    if (workflow || releaseScript || packagingDir) packaging = true;
    if (["docs/CONFIGURATION.md", "docs/CONTRIBUTING.md"].includes(file)) docsDrift = true;
    if (["Cargo.lock", "deny.toml", ".github/workflows/ci.yml"].includes(file)) cargoAudit = true;
    if (["package-lock.json", ".github/workflows/ci.yml"].includes(file)) npmAudit = true;
    if (workflow || releaseScript || packagingDir || /^(core\/|crates\/|apps\/cli\/|apps\/desktop\/src-tauri\/|apps\/desktop\/src\/i18n\/locales\/|apps\/desktop\/src\/lan-display\/|\.cargo\/)/.test(file) || ["Cargo.toml", "Cargo.lock", "rust-toolchain.toml", "apps/desktop/src/about/project-links.json", "apps/desktop/lan-display.html", "apps/desktop/vite.lan-display.config.ts", "scripts/run-tauri.ps1", "scripts/run-tauri.mjs"].includes(file) || /^scripts\/(?:check-rust|test-check-rust|test-core|prepare-qwen-runtime|update-llama-runtime|update-models-dev)\.ps1$/.test(file)) rust = true;
    if (workflow || releaseScript || file.startsWith("apps/desktop/") || ["package.json", "package-lock.json", "scripts/check-i18n.mjs", "scripts/check-frontend-boundaries.mjs", "scripts/check-frontend-boundaries.test.mjs", "scripts/check-styles.mjs", "scripts/test-check-styles.mjs", "scripts/dev-vr.mjs", "scripts/dev-vr.test.mjs"].includes(file)) frontend = true;
  }
  return { rust, frontend, docsDrift, packaging, cargoAudit, npmAudit };
}
if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const base = process.env.BASE_SHA;
  let full = process.env.FULL_CHECK === "true" || !base || /^0+$/.test(base);
  let files = [];
  if (!full) {
    try {
      files = execFileSync("git", ["diff", "--name-only", `${base}...HEAD`], { encoding: "utf8" }).trim().split(/\r?\n/).filter(Boolean);
    } catch {
      full = true;
    }
  }
  const result = classifyChanges(files, full);
  appendFileSync(
    process.env.GITHUB_OUTPUT,
    `rust=${result.rust}\nfrontend=${result.frontend}\ndocs_drift=${result.docsDrift}\npackaging=${result.packaging}\ncargo_audit=${result.cargoAudit}\nnpm_audit=${result.npmAudit}\n`,
  );
}
