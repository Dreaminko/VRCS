import assert from "node:assert/strict";
import { generateKeyPairSync, sign } from "node:crypto";
import { execFileSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, relative } from "node:path";
import { test } from "node:test";
import { aggregateRelease, checkProjectVersion, publishAssetNames, releaseTargets, resolveReleaseNotes, stagePublishAssets, validateMachOArchitecture, validatePackage, verifyUpdaterSignature, writeTargetManifest } from "./release-metadata.mjs";
import { extractChangelogSection, formatCommitChangelog } from "./changelog-utils.mjs";
import { buildNightlyNotes } from "./nightly-release.mjs";
import { createDmgWithFallback, detachMountWithRetry, isTransientHdiutilError } from "./build-macos-release.mjs";

const version = "1.2.3";
const { publicKey, privateKey } = generateKeyPairSync("ed25519");
const rawKey = publicKey.export({ format: "der", type: "spki" }).subarray(-32);
const keyId = Buffer.from("0102030405060708", "hex");
const encodedKey = Buffer.from(`untrusted comment: test key\n${Buffer.concat([Buffer.from("Ed"), keyId, rawKey]).toString("base64")}\n`).toString("base64");
function signature(data) {
  const sig = sign(null, data, privateKey);
  const packet = Buffer.concat([Buffer.from("Ed"), keyId, sig]);
  const comment = "timestamp:12345";
  const global = sign(null, Buffer.concat([sig, Buffer.from(comment)]), privateKey);
  return Buffer.from(`untrusted comment: test signature\n${packet.toString("base64")}\ntrusted comment: ${comment}\n${global.toString("base64")}\n`).toString("base64");
}
function elf(arch, appimage = false) {
  const data = Buffer.alloc(64);
  Buffer.from([127, 69, 76, 70, 2, 1]).copy(data);
  data.writeUInt16LE(arch === "x86_64" ? 62 : 183, 18);
  if (appimage) Buffer.from([65, 73, 2]).copy(data, 8);
  return data;
}
function machO64(arch) {
  const data = Buffer.alloc(32);
  data.writeUInt32LE(0xfeedfacf, 0);
  data.writeUInt32LE(arch === "aarch64" ? 0x0100000c : 0x01000007, 4);
  return data;
}
function machOFat(arches, is64 = false) {
  const entrySize = is64 ? 32 : 20;
  const data = Buffer.alloc(8 + arches.length * entrySize);
  data.writeUInt32BE(is64 ? 0xcafebabf : 0xcafebabe, 0);
  data.writeUInt32BE(arches.length, 4);
  arches.forEach((arch, index) => {
    data.writeUInt32BE(arch === "aarch64" ? 0x0100000c : 0x01000007, 8 + index * entrySize);
  });
  return data;
}
function dmgFixture() {
  const trailer = Buffer.alloc(512);
  trailer.write("koly", 0, "ascii");
  trailer.writeUInt32BE(4, 4);
  trailer.writeUInt32BE(512, 8);
  return Buffer.concat([Buffer.from("VRCS DMG fixture"), trailer]);
}
function fixture(t) {
  const root = mkdtempSync(join(tmpdir(), "vrcs-metadata-"));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  return root;
}
function appimage(root, arch, payloadArch = arch) {
  const directory = join(root, `appdir-${arch}-${payloadArch}`);
  mkdirSync(join(directory, "usr/bin"), { recursive: true });
  writeFileSync(join(directory, "usr/bin/vrcs-desktop"), elf(payloadArch), { mode: 0o755 });
  const squashfs = join(root, `payload-${arch}-${payloadArch}.squashfs`);
  execFileSync("mksquashfs", [directory, squashfs, "-noappend", "-no-progress", "-processors", "1"], { stdio: "pipe" });
  return Buffer.concat([elf(arch, true), readFileSync(squashfs)]);
}
function buildRpmFixture(root, arch, artifact, payloadArch = arch) {
  const rpmTop = join(root, `rpm-${arch}-${payloadArch}`);
  for (const dir of ["SPECS", "BUILD", "BUILDROOT", "RPMS", "SRPMS", "SOURCES"]) {
    mkdirSync(join(rpmTop, dir), { recursive: true });
  }
  const stageRoot = join(rpmTop, "STAGE");
  mkdirSync(join(stageRoot, "usr/bin"), { recursive: true });
  mkdirSync(join(stageRoot, "usr/lib/vrcs"), { recursive: true });
  writeFileSync(join(stageRoot, "usr/bin/vrcs-desktop"), elf(payloadArch), { mode: 0o755 });
  const specPath = join(rpmTop, "SPECS/vrcs.spec");
  writeFileSync(specPath, [
    `%define _topdir ${rpmTop}`,
    "%define _build_id_links none",
    "%define __strip /bin/true",
    "%define __os_install_post %{nil}",
    "%define debug_package %{nil}",
    "Name: vrcs",
    `Version: ${version}`,
    "Release: 1",
    "Summary: test release consumer",
    "License: AGPL-3.0-only",
    `BuildArch: ${arch}`,
    "AutoReqProv: no",
    "%description",
    "test release consumer",
    "%install",
    "mkdir -p %{buildroot}/usr/bin %{buildroot}/usr/lib/vrcs",
    `cp -a ${stageRoot}/usr/bin/vrcs-desktop %{buildroot}/usr/bin/vrcs-desktop`,
    "%files",
    "%attr(0755, root, root) /usr/bin/vrcs-desktop",
    "%dir /usr/lib/vrcs",
    "",
  ].join("\n"));
  execFileSync("rpmbuild", ["-bb", "--nodeps", "--define", `_topdir ${rpmTop}`, specPath], { stdio: "pipe" });
  copyFileSync(join(rpmTop, "RPMS", arch, `vrcs-${version}-1.${arch}.rpm`), artifact);
}
function packageFixture(root, target) {
  const artifact = join(root, `VRCS-${version}-${target.suffix}`);
  if (target.channel === "deb") {
    const directory = join(root, `deb-${target.arch}`);
    mkdirSync(join(directory, "DEBIAN"), { recursive: true });
    mkdirSync(join(directory, "usr/bin"), { recursive: true });
    mkdirSync(join(directory, "usr/lib/vrcs"), { recursive: true });
    writeFileSync(join(directory, "DEBIAN/control"), `Package: vrcs\nVersion: ${version}\nArchitecture: ${target.arch === "x86_64" ? "amd64" : "arm64"}\nMaintainer: Test <test@example.invalid>\nDescription: test release consumer\n`);
    writeFileSync(join(directory, "usr/bin/vrcs-desktop"), elf(target.arch), { mode: 0o755 });
    execFileSync("dpkg-deb", ["--build", "--root-owner-group", directory, artifact], { stdio: "pipe" });
  } else if (target.channel === "rpm") {
    buildRpmFixture(root, target.arch, artifact);
  } else if (target.channel === "appimage") writeFileSync(artifact, appimage(root, target.arch));
  else if (target.channel === "dmg") writeFileSync(artifact, dmgFixture());
  else if (target.channel === "app") {
    const appDir = join(root, `macos-app-${target.arch}`);
    const binDir = join(appDir, "VRCS.app/Contents/MacOS");
    mkdirSync(binDir, { recursive: true });
    writeFileSync(join(binDir, "VRCS"), machO64(target.arch), { mode: 0o755 });
    execFileSync("tar", ["-czf", artifact, "-C", appDir, "VRCS.app"], { stdio: "pipe" });
  }
  else {
    const data = Buffer.alloc(128);
    data.write("MZ");
    data.writeUInt32LE(64, 60);
    data.write("PE\0\0", 64);
    data.writeUInt16LE(0x14c, 68);
    writeFileSync(artifact, data);
  }
  if (target.targets.length) writeFileSync(`${artifact}.sig`, signature(readFileSync(artifact)));
  writeTargetManifest({ root, version, ...target });
  return artifact;
}
function complete(t) {
  const root = fixture(t);
  for (const target of releaseTargets) packageFixture(root, target);
  return root;
}
test("every release manifest must agree on the version", (t) => {
  const root = fixture(t);
  const tauri = join(root, "apps/desktop/src-tauri");
  mkdirSync(tauri, { recursive: true });
  mkdirSync(join(root, "core"), { recursive: true });
  mkdirSync(join(root, "apps/cli"), { recursive: true });
  writeFileSync(join(tauri, "tauri.conf.json"), JSON.stringify({ version }));
  writeFileSync(join(tauri, "Cargo.toml"), `[package]\nversion = "${version}"\n`);
  writeFileSync(join(root, "core/Cargo.toml"), `[package]\nversion = "${version}"\n`);
  writeFileSync(join(root, "apps/cli/Cargo.toml"), `[package]\nversion = "${version}"\n`);
  writeFileSync(join(root, "apps/desktop/package.json"), JSON.stringify({ version }));
  assert.doesNotThrow(() => checkProjectVersion(version, root));
  writeFileSync(join(root, "apps/desktop/package.json"), JSON.stringify({ version: "9.9.9" }));
  assert.throws(() => checkProjectVersion(version, root), /version mismatch/);
});

const linux = process.platform === "linux";
test("all published architectures aggregate cleanly with Windows and Linux standard targets", { skip: !linux }, (t) => {
  const root = complete(t);
  const latest = JSON.parse(readFileSync(aggregateRelease({ root, version, publicKey: encodedKey }), "utf8"));
  assert.deepEqual(Object.keys(latest.platforms).sort(), ["windows-x86_64-standard", "linux-x86_64-standard", "macos-aarch64-standard"].sort());
  for (const arch of ["x86_64"]) assert.ok(latest.platforms[`linux-${arch}-standard`].url.endsWith(`linux-${arch}.AppImage`));
});
test("missing architecture never produces partial latest.json", { skip: !linux }, (t) => {
  const root = complete(t);
  rmSync(join(root, "linux-x86_64-appimage.manifest.json"));
  assert.throws(() => aggregateRelease({ root, version, publicKey: encodedKey }), /every release target/);
});
test("missing rpm manifest never produces partial latest.json", { skip: !linux }, (t) => {
  const root = complete(t);
  rmSync(join(root, "linux-x86_64-rpm.manifest.json"));
  assert.throws(() => aggregateRelease({ root, version, publicKey: encodedKey }), /every release target/);
});
test("rejects fabricated updater signature on deb or rpm packages", { skip: !linux }, (t) => {
  for (const channel of ["deb", "rpm"]) {
    const root = complete(t);
    const manifestPath = join(root, `linux-x86_64-${channel}.manifest.json`);
    const manifest = JSON.parse(readFileSync(manifestPath, "utf8"));
    manifest.signature = `${manifest.artifact}.sig`;
    writeFileSync(manifestPath, `${JSON.stringify(manifest, null, 2)}\n`);
    writeFileSync(join(root, manifest.signature), signature(readFileSync(join(root, manifest.artifact))));
    assert.throws(() => aggregateRelease({ root, version, publicKey: encodedKey }), /package-manager updates/);
  }
});
for (const mutation of ["empty signature", "wrong signature", "modified package", "wrong architecture"]) {
  test(`rejects ${mutation} before publishing updater metadata`, { skip: !linux }, (t) => {
    const root = complete(t);
    const artifact = join(root, `VRCS-${version}-linux-x86_64.AppImage`);
    if (mutation === "empty signature") writeFileSync(`${artifact}.sig`, " ");
    if (mutation === "wrong signature") writeFileSync(`${artifact}.sig`, signature(Buffer.from("different package")));
    if (mutation === "modified package") writeFileSync(artifact, Buffer.concat([readFileSync(artifact), Buffer.from("modified")]));
    if (mutation === "wrong architecture") writeFileSync(artifact, elf("aarch64", true));
    assert.throws(() => aggregateRelease({ root, version, publicKey: encodedKey }), /signature|checksum|architecture/i);
  });
}
test("deb control architecture cannot conceal a wrong ELF payload", { skip: !linux }, (t) => {
  const root = fixture(t);
  const target = releaseTargets.find((target) => target.channel === "deb" && target.arch === "x86_64");
  const artifact = packageFixture(root, target);
  const directory = join(root, "deb-x86_64");
  writeFileSync(join(directory, "usr/bin/vrcs-desktop"), elf("aarch64"));
  execFileSync("dpkg-deb", ["--build", directory, artifact], { stdio: "pipe" });
  assert.throws(() => validatePackage(artifact, target), /ELF architecture/);
});
test("rpm header architecture cannot conceal a wrong ELF payload", { skip: !linux }, (t) => {
  const root = fixture(t);
  const target = releaseTargets.find((target) => target.channel === "rpm" && target.arch === "x86_64");
  const artifact = join(root, `VRCS-${version}-${target.suffix}`);
  buildRpmFixture(root, "x86_64", artifact, "aarch64");
  assert.throws(() => validatePackage(artifact, target), /ELF architecture/);
});
test("unsigned local AppImages have no fabricated signature", { skip: !linux }, (t) => {
  const root = fixture(t);
  const target = releaseTargets.find((target) => target.channel === "appimage");
  writeFileSync(join(root, `VRCS-${version}-${target.suffix}`), appimage(root, target.arch));
  const manifest = JSON.parse(readFileSync(writeTargetManifest({ root, version, ...target }), "utf8"));
  assert.equal(manifest.signature, null);
});
test("AppImage runtime architecture cannot conceal a wrong payload", { skip: !linux }, (t) => {
  const root = fixture(t);
  const target = releaseTargets.find((target) => target.channel === "appimage" && target.arch === "x86_64");
  const artifact = join(root, "wrong-payload.AppImage");
  writeFileSync(artifact, appimage(root, "x86_64", "aarch64"));
  assert.throws(() => validatePackage(artifact, target), /ELF architecture/);
});

test("validatePackage and writeTargetManifest preserve extractTo for deb and rpm", { skip: !linux }, (t) => {
  const root = fixture(t);
  for (const channel of ["deb", "rpm"]) {
    const target = releaseTargets.find((item) => item.channel === channel && item.arch === "x86_64");
    const artifact = packageFixture(root, target);
    const validateDir = join(root, `extract-validate-${channel}`);
    validatePackage(artifact, target, { extractTo: validateDir });
    assert.ok(existsSync(join(validateDir, "usr/bin/vrcs-desktop")));

    const manifestDir = join(root, `extract-manifest-${channel}`);
    const manifestPath = writeTargetManifest({ root, version, ...target, extractTo: manifestDir });
    assert.ok(existsSync(manifestPath));
    assert.ok(existsSync(join(manifestDir, "usr/bin/vrcs-desktop")));
  }
});

test("aggregateRelease accepts relative artifact directories including RPM packages", { skip: !linux }, (t) => {
  const root = complete(t);
  const relativeRoot = relative(process.cwd(), root);
  const latestPath = aggregateRelease({ root: relativeRoot, version, publicKey: encodedKey });
  assert.ok(existsSync(latestPath));
});

test("validatePackage checks PE headers without loading invalid installers", (t) => {
  const root = fixture(t);
  const target = releaseTargets.find((item) => item.channel === "nsis");
  const artifact = packageFixture(root, target);
  assert.doesNotThrow(() => validatePackage(artifact, target));

  const empty = join(root, "empty.exe");
  writeFileSync(empty, Buffer.alloc(0));
  assert.throws(() => validatePackage(empty, target), /empty/);

  const badOffset = join(root, "bad-offset.exe");
  const data = Buffer.alloc(128);
  data.write("MZ");
  data.writeUInt32LE(512, 60);
  writeFileSync(badOffset, data);
  assert.throws(() => validatePackage(badOffset, target), /Invalid PE/);
});

test("updater verifies both payload and trusted comment signatures", () => {
  const data = Buffer.from("signed package");
  assert.doesNotThrow(() => verifyUpdaterSignature(data, signature(data), encodedKey));
  const tampered = Buffer.from(signature(data), "base64").toString("utf8").replace("timestamp:12345", "timestamp:54321");
  assert.throws(() => verifyUpdaterSignature(data, Buffer.from(tampered).toString("base64"), encodedKey), /verification failed/);
});

test("publishAssetNames lists only the installers, SHA256SUMS.txt, and latest.json", () => {
  assert.deepEqual(publishAssetNames(version), [
    `VRCS-${version}-windows-x64.exe`,
    `VRCS-${version}-linux-x86_64.deb`,
    `VRCS-${version}-linux-x86_64.rpm`,
    `VRCS-${version}-linux-x86_64.AppImage`,
    `VRCS-${version}-macos-arm64.dmg`,
    `VRCS-${version}-macos-arm64.app.tar.gz`,
    "SHA256SUMS.txt",
    "latest.json",
  ]);
  assert.throws(() => publishAssetNames("not-a-version"), /Invalid release version/);
});

test("validateMachOArchitecture accepts matching 64-bit thin and universal binaries", () => {
  assert.doesNotThrow(() => validateMachOArchitecture(machO64("aarch64"), "aarch64"));
  assert.doesNotThrow(() => validateMachOArchitecture(machO64("x86_64"), "x86_64"));
  assert.doesNotThrow(() => validateMachOArchitecture(machOFat(["x86_64", "aarch64"]), "aarch64"));
  assert.doesNotThrow(() => validateMachOArchitecture(machOFat(["x86_64", "aarch64"], true), "aarch64"));

  assert.throws(() => validateMachOArchitecture(machO64("x86_64"), "aarch64"), /Mach-O/);
  assert.throws(() => validateMachOArchitecture(machOFat(["x86_64"]), "aarch64"), /Mach-O/);
  assert.throws(() => validateMachOArchitecture(elf("aarch64"), "aarch64"), /Mach-O/);
  assert.throws(() => validateMachOArchitecture(Buffer.alloc(4), "aarch64"), /Mach-O/);
});

test("validatePackage checks Apple UDIF DMG trailers and writes unsigned macOS manifests", (t) => {
  const root = fixture(t);
  const target = releaseTargets.find((item) => item.os === "macos" && item.channel === "dmg");
  const artifact = packageFixture(root, target);
  assert.doesNotThrow(() => validatePackage(artifact, target));
  const manifest = JSON.parse(readFileSync(join(root, "macos-aarch64-dmg.manifest.json"), "utf8"));
  assert.equal(manifest.artifact, `VRCS-${version}-macos-arm64.dmg`);
  assert.equal(manifest.signature, null);

  const truncated = join(root, "truncated.dmg");
  writeFileSync(truncated, Buffer.alloc(128));
  assert.throws(() => validatePackage(truncated, target), /UDIF DMG/);

  const badMagic = join(root, "bad-magic.dmg");
  writeFileSync(badMagic, Buffer.alloc(512));
  assert.throws(() => validatePackage(badMagic, target), /UDIF DMG/);

  const appTarget = releaseTargets.find((item) => item.os === "macos" && item.channel === "app");
  const appArtifact = packageFixture(root, appTarget);
  assert.doesNotThrow(() => validatePackage(appArtifact, appTarget));

  const wrongAppDir = join(root, "macos-app-wrong");
  mkdirSync(join(wrongAppDir, "VRCS.app/Contents/MacOS"), { recursive: true });
  writeFileSync(join(wrongAppDir, "VRCS.app/Contents/MacOS/VRCS"), machO64("x86_64"), { mode: 0o755 });
  const wrongAppArchive = join(root, "wrong-arch.app.tar.gz");
  execFileSync("tar", ["-czf", wrongAppArchive, "-C", wrongAppDir, "VRCS.app"], { stdio: "pipe" });
  assert.throws(() => validatePackage(wrongAppArchive, appTarget), /Mach-O/);

  const notGzip = join(root, "not-gzip.app.tar.gz");
  writeFileSync(notGzip, Buffer.from("not a gzip archive"));
  assert.throws(() => validatePackage(notGzip, appTarget), /gzip/);
});

test("stagePublishAssets isolates publishable files and rejects overlapping or incomplete directories", (t) => {
  const workspace = fixture(t);
  const root = join(workspace, "release-artifacts");
  const publishDir = join(workspace, "release-publish");
  mkdirSync(root, { recursive: true });
  const expected = publishAssetNames(version);
  for (const name of expected) writeFileSync(join(root, name), `content:${name}`);
  for (const extra of [
    "windows-x86_64-nsis.manifest.json",
    "linux-x86_64-appimage.manifest.json",
    "linux-x86_64.ldd.txt",
    "linux-x86_64-deb.runtime.json",
    `VRCS-${version}-windows-x64.exe.sig`,
    `VRCS-${version}-windows-x64.exe.sha256`,
  ]) {
    writeFileSync(join(root, extra), `extra:${extra}`);
  }

  mkdirSync(publishDir, { recursive: true });
  writeFileSync(join(publishDir, "stale.manifest.json"), "stale");
  const staged = stagePublishAssets({ root, version, publishDir });
  assert.equal(staged.length, expected.length);
  assert.deepEqual(readdirSync(publishDir).sort(), [...expected].sort());
  assert.equal(readFileSync(join(publishDir, "latest.json"), "utf8"), "content:latest.json");

  rmSync(join(root, "SHA256SUMS.txt"));
  assert.throws(() => stagePublishAssets({ root, version, publishDir }), /Missing publishable release asset/);
  assert.deepEqual(readdirSync(publishDir).sort(), [...expected].sort());

  writeFileSync(join(root, "SHA256SUMS.txt"), "content:SHA256SUMS.txt");
  for (const badPublishDir of [root, join(root, "nested"), workspace]) {
    assert.throws(() => stagePublishAssets({ root, version, publishDir: badPublishDir }), /separate from artifact root/);
    assert.ok(existsSync(join(root, "latest.json")));
  }
});

test("aggregateRelease writes SHA256SUMS.txt and stages strictly publishable assets", { skip: !linux }, (t) => {
  const workspace = fixture(t);
  const root = join(workspace, "release-artifacts");
  const publishDir = join(workspace, "release-publish");
  mkdirSync(root, { recursive: true });
  for (const target of releaseTargets) packageFixture(root, target);
  writeFileSync(join(root, "linux-x86_64.ldd.txt"), "ldd diagnostic");
  writeFileSync(join(root, "linux-x86_64-deb.runtime.json"), "{}");

  const latestPath = aggregateRelease({ root, version, publicKey: encodedKey, publishDir });
  assert.ok(existsSync(latestPath));
  assert.deepEqual(readdirSync(publishDir).sort(), [...publishAssetNames(version)].sort());
  const sums = readFileSync(join(publishDir, "SHA256SUMS.txt"), "utf8");
  assert.ok(!sums.includes("\r\n"));
  assert.equal(sums.trim().split("\n").length, releaseTargets.length);
  execFileSync("sha256sum", ["-c", "SHA256SUMS.txt"], { cwd: publishDir, stdio: "pipe" });

  const brokenRoot = join(workspace, "broken-artifacts");
  const brokenPublish = join(workspace, "broken-publish");
  mkdirSync(brokenRoot, { recursive: true });
  for (const target of releaseTargets) packageFixture(brokenRoot, target);
  rmSync(join(brokenRoot, "linux-x86_64-rpm.manifest.json"));
  assert.throws(() => aggregateRelease({ root: brokenRoot, version, publicKey: encodedKey, publishDir: brokenPublish }), /every release target/);
  assert.ok(!existsSync(join(brokenRoot, "SHA256SUMS.txt")));
  assert.ok(!existsSync(brokenPublish));
});

test("extractChangelogSection parses matching version blocks cleanly", () => {
  const markdown = [
    "# Changelog",
    "",
    "## [Unreleased]",
    "- Pending work",
    "",
    "## [0.4.1] - 2026-11-25",
    "### Features",
    "- Added rich update dialog",
    "",
    "## 0.4.0",
    "### Fixes",
    "- Fixed startup crash",
  ].join("\n");

  assert.equal(
    extractChangelogSection(markdown, "0.4.1"),
    "### Features\n- Added rich update dialog",
  );
  assert.equal(
    extractChangelogSection(markdown, "0.4.0"),
    "### Fixes\n- Fixed startup crash",
  );
  assert.equal(extractChangelogSection(markdown, "0.3.9"), null);
});

test("formatCommitChangelog groups conventional commits and omits noisy entries", () => {
  const notes = formatCommitChangelog(
    [
      { sha: "1234567890abcdef", subject: "feat(desktop): add update details dialog" },
      { sha: "abcdef1234567890", subject: "fix(core): prevent audio stall" },
      { sha: "2222222222222222", subject: "style: run rustfmt" },
      { sha: "3333333333333333", subject: "Merge pull request #99 from test/branch" },
    ],
    {
      heading: "VRCS 0.4.1-nightly.20261125",
      compareUrl: "https://github.com/Dreaminko/VRCS/compare/0.4.0...abc",
    },
  );
  assert.match(notes, /### Features\n- \*\*desktop\*\*: add update details dialog \(`1234567`\)/);
  assert.match(notes, /### Fixes\n- \*\*core\*\*: prevent audio stall \(`abcdef1`\)/);
  assert.doesNotMatch(notes, /rustfmt/);
  assert.doesNotMatch(notes, /Merge pull request/);
  assert.match(notes, /\[Full Changelog\]\(https:\/\/github\.com\/Dreaminko\/VRCS\/compare\/0\.4\.0\.\.\.abc\)/);
});

test("resolveReleaseNotes prefers explicit notes, notesFile, then docs/CHANGELOG.md", (t) => {
  const root = fixture(t);
  const changelogDir = join(root, "docs");
  mkdirSync(changelogDir, { recursive: true });
  writeFileSync(
    join(changelogDir, "CHANGELOG.md"),
    "## [1.2.3] - 2026-11-25\n\n### Features\n- Changelog feature\n",
  );
  const notesFile = join(root, "override.md");
  writeFileSync(notesFile, "### Features\n- File override\n");

  assert.equal(
    resolveReleaseNotes({ version, repoRoot: root }),
    "### Features\n- Changelog feature",
  );
  assert.equal(
    resolveReleaseNotes({ version, repoRoot: root, notesFile }),
    "### Features\n- File override",
  );
  assert.equal(
    resolveReleaseNotes({ version, repoRoot: root, notes: "Direct notes", notesFile }),
    "Direct notes",
  );
});

test("buildNightlyNotes includes build date, commit list, and compare link", () => {
  const notes = buildNightlyNotes({
    version: "0.4.1-nightly.20261125",
    date: "2026-11-25",
    sha: "0123456789abcdef0123456789abcdef01234567",
    baseRef: "0.4.0",
    repository: "Dreaminko/VRCS",
    commits: [{ sha: "0123456789abcdef", subject: "feat(updates): show real notes" }],
  });
  assert.match(notes, /VRCS 0\.4\.1-nightly\.20261125 Nightly \(2026-11-25, `0123456`\)/);
  assert.match(notes, /\*\*updates\*\*: show real notes/);
  assert.match(notes, /0\.4\.0\.\.\.0123456789abcdef0123456789abcdef01234567/);
});

test("createDmgWithFallback retries transient Resource busy errors and detaches stale volumes", (t) => {
  const root = fixture(t);
  const srcFolder = join(root, "dmg-root");
  const outputDmg = join(root, "VRCS.dmg");
  mkdirSync(srcFolder, { recursive: true });

  const calls = [];
  const sleeps = [];
  let createCalls = 0;
  let volumes = ["Macintosh HD", "VRCS 0.6.3", "VRCS 0.6.3 1", "VRCS 0.6.30"];
  const result = createDmgWithFallback({
    volname: "VRCS 0.6.3",
    srcFolder,
    outputDmg,
    workDir: root,
    readdir: () => volumes,
    sleep: (ms) => sleeps.push(ms),
    exec: (cmd, args) => {
      calls.push([cmd, args]);
      if (cmd === "hdiutil" && args[0] === "detach") {
        volumes = volumes.filter((v) => join("/Volumes", v) !== args[2]);
        return "";
      }
      if (cmd === "hdiutil" && args[0] === "create") {
        createCalls += 1;
        if (createCalls < 3) {
          const err = new Error("Command failed: hdiutil create");
          err.stderr = "hdiutil: create failed - Resource busy\n";
          throw err;
        }
        return "";
      }
      return "";
    },
  });

  assert.deepEqual(result, { method: "direct", attempts: 3 });
  assert.deepEqual(sleeps, [2000, 4000]);
  const detached = calls.filter(([cmd, args]) => cmd === "hdiutil" && args[0] === "detach").map(([, args]) => args[2]);
  assert.deepEqual(detached, ["/Volumes/VRCS 0.6.3", "/Volumes/VRCS 0.6.3 1"]);
  assert.ok(volumes.includes("VRCS 0.6.30"), "should not detach unrelated volume with similar prefix");
});

test("createDmgWithFallback falls back to blank UDRW -> ditto -> detach -> convert UDZO when direct create stays busy", (t) => {
  const root = fixture(t);
  const srcFolder = join(root, "dmg-root");
  const outputDmg = join(root, "VRCS.dmg");
  mkdirSync(srcFolder, { recursive: true });

  const calls = [];
  const sleeps = [];
  let detachAttempts = 0;
  const result = createDmgWithFallback({
    volname: "VRCS 0.6.3",
    srcFolder,
    outputDmg,
    workDir: root,
    maxDirectAttempts: 2,
    readdir: () => [],
    getDirSizeKiB: () => 200 * 1024,
    sleep: (ms) => sleeps.push(ms),
    exec: (cmd, args) => {
      calls.push([cmd, args]);
      if (cmd === "hdiutil" && args[0] === "create" && args.includes("-srcfolder")) {
        const err = new Error("Command failed: hdiutil create");
        err.stderr = "hdiutil: create failed - Resource busy\n";
        throw err;
      }
      if (cmd === "hdiutil" && args[0] === "detach") {
        detachAttempts += 1;
        if (detachAttempts < 3) {
          const err = new Error("Command failed: hdiutil detach");
          err.stderr = "hdiutil: couldn't unmount \"disk4\" - Resource busy\n";
          throw err;
        }
      }
      return "";
    },
  });

  assert.deepEqual(result, { method: "rw-fallback", attempts: 2 });
  assert.ok(calls.some(([cmd, args]) => cmd === "hdiutil" && args[0] === "create" && args.includes("-type") && args.includes("UDIF")));
  assert.ok(calls.some(([cmd, args]) => cmd === "hdiutil" && args[0] === "attach" && args.includes("-nobrowse") && args.includes("-noautoopen")));
  assert.ok(calls.some(([cmd]) => cmd === "ditto"));
  assert.ok(calls.some(([cmd, args]) => cmd === "hdiutil" && args[0] === "detach" && args.includes("-force")));
  assert.ok(calls.some(([cmd, args]) => cmd === "hdiutil" && args[0] === "convert" && args.includes("UDZO")));
  assert.deepEqual(sleeps, [2000, 1500, 2000]);
});

test("createDmgWithFallback fails fast on non-transient hdiutil errors and classifies busy errors", (t) => {
  const root = fixture(t);
  const srcFolder = join(root, "dmg-root");
  const outputDmg = join(root, "VRCS.dmg");
  mkdirSync(srcFolder, { recursive: true });

  assert.equal(isTransientHdiutilError({ stderr: "hdiutil: create failed - Resource busy" }), true);
  assert.equal(isTransientHdiutilError({ stderr: "hdiutil: create failed - No space left on device" }), false);

  let createCalls = 0;
  assert.throws(() => {
    createDmgWithFallback({
      volname: "VRCS 0.6.3",
      srcFolder,
      outputDmg,
      workDir: root,
      readdir: () => [],
      sleep: () => {
        throw new Error("should not sleep on non-transient error");
      },
      exec: (cmd, args) => {
        if (cmd === "hdiutil" && args[0] === "create") {
          createCalls += 1;
          const err = new Error("Command failed: hdiutil create");
          err.stderr = "hdiutil: create failed - No space left on device\n";
          throw err;
        }
        return "";
      },
    });
  }, /Command failed: hdiutil create/);
  assert.equal(createCalls, 1);

  let detachCalls = 0;
  detachMountWithRetry("/tmp/fake-mnt", {
    sleep: () => {},
    exec: () => {
      detachCalls += 1;
      const err = new Error("Command failed: hdiutil detach");
      err.stderr = "hdiutil: detach failed - No such file or directory\n";
      throw err;
    },
  });
  assert.equal(detachCalls, 1);
});
