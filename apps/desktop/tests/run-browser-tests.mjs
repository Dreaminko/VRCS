import { spawnSync } from "node:child_process";
import { readdirSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const testsDir = dirname(fileURLToPath(import.meta.url));
const desktopDir = dirname(testsDir);
const userArgs = process.argv.slice(2);

const testFiles = userArgs.length > 0
  ? userArgs
  : readdirSync(testsDir)
    .filter((entry) => entry.endsWith(".browser.mjs"))
    .sort()
    .map((entry) => join("tests", entry));

const result = spawnSync(
  process.execPath,
  ["--test", "--test-concurrency=1", ...testFiles],
  { cwd: desktopDir, stdio: "inherit" },
);

if (result.error) {
  throw result.error;
}
process.exit(result.status ?? 1);
