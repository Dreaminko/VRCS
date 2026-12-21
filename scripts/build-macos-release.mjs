import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, statSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { execFileSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import {
  checkProjectVersion,
  validateMachOArchitectureFile,
  validatePackage,
  writeTargetManifest,
} from "./release-metadata.mjs";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
process.chdir(root);

const arch = { arm64: "aarch64" }[process.arch];
if (process.platform !== "darwin" || !arch) {
  throw new Error("macOS releases currently require native macOS Apple Silicon (arm64)");
}
const triple = `${arch}-apple-darwin`;
const host = execFileSync("rustc", ["-vV"], { encoding: "utf8" }).match(/^host: (.+)$/m)?.[1];
if (host !== triple) {
  throw new Error(`Native Rust host ${triple} required; got ${host}`);
}

const preview = process.argv.includes("--preview");
const skipFrontendBuild = process.argv.includes("--skip-frontend-build");
const skipSelfTest = process.argv.includes("--skip-self-test");
const requireSigned = process.argv.includes("--require-signed");
const requireUpdaterSigned = process.argv.includes("--require-updater-signed");
const updaterSigned = Boolean(process.env.TAURI_SIGNING_PRIVATE_KEY?.trim());
if ((requireUpdaterSigned || updaterSigned) && !process.env.TAURI_UPDATER_PUBLIC_KEY?.trim()) {
  throw new Error("TAURI_UPDATER_PUBLIC_KEY is required for signed updater builds");
}
if (requireUpdaterSigned && !updaterSigned) {
  throw new Error("TAURI_SIGNING_PRIVATE_KEY is required for --require-updater-signed");
}

const signingIdentity = process.env.APPLE_SIGNING_IDENTITY?.trim() || null;
const isDeveloperSigned = Boolean(signingIdentity && signingIdentity !== "-");
if (requireSigned && !isDeveloperSigned) {
  throw new Error("APPLE_SIGNING_IDENTITY (Developer ID Application) is required for --require-signed");
}
if (requireSigned && (!process.env.APPLE_API_KEY?.trim() || !process.env.APPLE_API_ISSUER?.trim())) {
  throw new Error("APPLE_API_KEY and APPLE_API_ISSUER are required for notarized --require-signed builds");
}

const version = JSON.parse(readFileSync("apps/desktop/src-tauri/tauri.conf.json", "utf8")).version;
if (process.env.GITHUB_REF?.startsWith("refs/tags/") && process.env.GITHUB_REF_NAME !== version) {
  throw new Error("Release tag does not match application version");
}
checkProjectVersion(version);

const targetRoot = resolve(process.env.CARGO_TARGET_DIR || ".build");
const profile = preview ? "debug" : "release";
const binaryRoot = join(targetRoot, triple, profile);
const artifactRoot = resolve(preview ? "preview-artifacts" : "release-artifacts");
mkdirSync(artifactRoot, { recursive: true });

const work = mkdtempSync(join(tmpdir(), "vrcs-macos-package-"));
const generatedConfigs = new Set();
const writeGeneratedConfig = (name, value) => {
  const path = join(root, "apps/desktop/src-tauri", name);
  generatedConfigs.add(path);
  writeFileSync(path, JSON.stringify(value));
  return `src-tauri/${name}`;
};

const env = { ...process.env, CARGO_TARGET_DIR: targetRoot };
const run = (command, args, options = {}) =>
  execFileSync(command, args, { cwd: root, env, stdio: "inherit", ...options });
const tauri = (args) =>
  run("npm", ["--workspace", "apps/desktop", "run", "tauri", "--", ...args]);

function hostOs() {
  try {
    const product = execFileSync("sw_vers", ["-productName"], { encoding: "utf8" }).trim();
    const ver = execFileSync("sw_vers", ["-productVersion"], { encoding: "utf8" }).trim();
    if (product && ver) return `${product} ${ver}`;
  } catch {
    /* ignore sw_vers failures */
  }
  return "macOS";
}

function readInfoPlist(appPath) {
  const plistPath = join(appPath, "Contents/Info.plist");
  if (!existsSync(plistPath)) throw new Error(`Missing Info.plist at ${plistPath}`);
  const raw = execFileSync("plutil", ["-convert", "json", "-o", "-", plistPath], {
    encoding: "utf8",
    env,
  });
  return JSON.parse(raw);
}

function verifyAppBundle(appPath) {
  const info = readInfoPlist(appPath);
  const executable = info.CFBundleExecutable;
  if (typeof executable !== "string" || !executable.trim()) {
    throw new Error("Info.plist is missing CFBundleExecutable");
  }
  const executablePath = join(appPath, "Contents/MacOS", executable);
  if (!existsSync(executablePath)) {
    throw new Error(`Missing bundled executable at ${executablePath}`);
  }
  validateMachOArchitectureFile(executablePath, arch);

  if (info.LSMinimumSystemVersion !== "14.2") {
    throw new Error(`Expected LSMinimumSystemVersion 14.2, got ${info.LSMinimumSystemVersion}`);
  }
  for (const key of [
    "NSMicrophoneUsageDescription",
    "NSAudioCaptureUsageDescription",
    "NSScreenCaptureUsageDescription",
    "NSLocalNetworkUsageDescription",
  ]) {
    if (typeof info[key] !== "string" || !info[key].trim()) {
      throw new Error(`Info.plist is missing non-empty ${key}`);
    }
  }
  if (
    !Array.isArray(info.NSBonjourServices)
    || !info.NSBonjourServices.includes("_oscjson._tcp")
    || !info.NSBonjourServices.includes("_vrcs-infer._tcp")
  ) {
    throw new Error("Info.plist NSBonjourServices must include _oscjson._tcp and _vrcs-infer._tcp");
  }

  const iconFile = info.CFBundleIconFile;
  if (typeof iconFile !== "string" || !iconFile.trim()) {
    throw new Error("Info.plist is missing CFBundleIconFile");
  }
  const iconCandidates = [
    join(appPath, "Contents/Resources", iconFile),
    ...(iconFile.endsWith(".icns") ? [] : [join(appPath, "Contents/Resources", `${iconFile}.icns`)]),
  ];
  if (!iconCandidates.some((candidate) => existsSync(candidate))) {
    throw new Error(`App bundle is missing icon resource for CFBundleIconFile=${iconFile}`);
  }

  if (info.CFBundleIconName !== "AppIcon") {
    throw new Error(`Expected CFBundleIconName AppIcon, got ${info.CFBundleIconName}`);
  }
  const assetsCarPath = join(appPath, "Contents/Resources/Assets.car");
  if (!existsSync(assetsCarPath) || statSync(assetsCarPath).size === 0) {
    throw new Error("App bundle is missing non-empty Contents/Resources/Assets.car");
  }

  for (const resource of ["LICENSE", "THIRD_PARTY_NOTICES.md"]) {
    const resourcePath = join(appPath, "Contents/Resources", resource);
    if (!existsSync(resourcePath)) {
      throw new Error(`App bundle is missing resource ${resource}`);
    }
  }
  return { executable, executablePath, info };
}

function signAppBundle(appPath) {
  const entitlements = resolve("packaging/macos/Entitlements.plist");
  if (requireSigned && isDeveloperSigned) {
    run("codesign", [
      "--force",
      "--deep",
      "--options",
      "runtime",
      "--timestamp",
      "--sign",
      signingIdentity,
      "--entitlements",
      entitlements,
      appPath,
    ]);
  } else {
    run("codesign", [
      "--force",
      "--deep",
      "--sign",
      "-",
      "--entitlements",
      entitlements,
      appPath,
    ]);
  }
  run("codesign", ["--verify", "--deep", "--strict", appPath]);
}

function notarizeAndStapleDmg(dmgPath) {
  if (!requireSigned || !isDeveloperSigned) return;
  const notaryArgs = [
    "notarytool",
    "submit",
    dmgPath,
    "--key",
    process.env.APPLE_API_KEY,
    "--key-id",
    process.env.APPLE_API_KEY_ID || "",
    "--issuer",
    process.env.APPLE_API_ISSUER,
    "--wait",
  ];
  run("xcrun", notaryArgs);
  run("xcrun", ["stapler", "staple", dmgPath]);
  run("xcrun", ["stapler", "validate", dmgPath]);
}

function selfTest(executablePath, cwd) {
  run(executablePath, ["--release-self-test"], { cwd, timeout: 180_000 });
}

const README_MACOS = `VRCS ${version} for macOS (Apple Silicon / arm64, macOS 14.2+)

Installation & first-launch authorization (ad-hoc signed build):
1. Drag VRCS.app into /Applications (do not run directly from the DMG).
2. Because this build is not notarized with an Apple Developer ID certificate,
   authorize it once before opening using either method:
   - Terminal: xattr -cr /Applications/VRCS.app
   - Or double-click VRCS.app once, dismiss the warning, then open
     System Settings -> Privacy & Security and click "Open Anyway".
3. Grant Microphone, Screen & System Audio Recording, and Local Network permissions
   when prompted.

Updates:
- Preview builds do not auto-update.
- Official /Applications/VRCS.app releases support signed in-app updates
  (.app.tar.gz). Installs run directly from a DMG or read-only folder update
  manually by downloading a newer VRCS-*-macos-arm64.dmg from GitHub Releases.
- After upgrading an ad-hoc build, macOS may ask you to re-approve Keychain and
  privacy permissions once.
`;

try {
  if (skipFrontendBuild && !existsSync("apps/desktop/dist/index.html")) {
    throw new Error("Missing built frontend at apps/desktop/dist/index.html for --skip-frontend-build");
  }

  const config = JSON.parse(readFileSync("apps/desktop/src-tauri/tauri.macos.release.conf.json", "utf8"));
  config.bundle = {
    ...config.bundle,
    active: true,
    targets: ["app"],
    createUpdaterArtifacts: false,
  };
  if (updaterSigned) {
    config.plugins = {
      updater: {
        pubkey: process.env.TAURI_UPDATER_PUBLIC_KEY,
        endpoints: ["https://github.com/Dreaminko/VRCS/releases/latest/download/latest.json"],
      },
    };
  }
  if (skipFrontendBuild) {
    config.build = { ...config.build, beforeBuildCommand: "" };
  }
  const configArg = writeGeneratedConfig("tauri.macos.generated.conf.json", config);

  tauri([
    "build",
    ...(preview ? ["--debug"] : []),
    "--target",
    triple,
    "--config",
    configArg,
    "--bundles",
    "app",
    "--no-sign",
    "--",
    "--locked",
  ]);

  const builtApp = join(binaryRoot, "bundle/macos/VRCS.app");
  if (!existsSync(builtApp)) {
    throw new Error(`Expected built macOS app bundle at ${builtApp}`);
  }

  const { executable } = verifyAppBundle(builtApp);
  signAppBundle(builtApp);

  const dmgRoot = join(work, "dmg-root");
  mkdirSync(dmgRoot, { recursive: true });
  const stagedApp = join(dmgRoot, "VRCS.app");
  run("ditto", [builtApp, stagedApp]);
  symlinkSync("/Applications", join(dmgRoot, "Applications"));
  if (preview) {
    writeFileSync(join(dmgRoot, "README-macOS.txt"), README_MACOS);
  }

  const dmgName = preview ? "VRCS-preview-macos-arm64.dmg" : `VRCS-${version}-macos-arm64.dmg`;
  const outputDmg = join(artifactRoot, dmgName);
  rmSync(outputDmg, { force: true });
  run("hdiutil", [
    "create",
    "-volname",
    preview ? `VRCS Preview ${version}` : `VRCS ${version}`,
    "-srcfolder",
    dmgRoot,
    "-ov",
    "-format",
    "UDZO",
    outputDmg,
  ]);

  notarizeAndStapleDmg(outputDmg);

  const mountDir = join(work, "mnt");
  mkdirSync(mountDir, { recursive: true });
  let mounted = false;
  try {
    run("hdiutil", ["attach", "-nobrowse", "-readonly", "-mountpoint", mountDir, outputDmg]);
    mounted = true;
    const mountedApp = join(mountDir, "VRCS.app");
    const { executablePath: mountedExecutable } = verifyAppBundle(mountedApp);
    run("codesign", ["--verify", "--deep", "--strict", mountedApp]);
    if (!skipSelfTest) {
      selfTest(mountedExecutable, mountDir);
    }
  } finally {
    if (mounted) {
      try {
        execFileSync("hdiutil", ["detach", "-force", mountDir], { stdio: "inherit", env });
      } catch (error) {
        console.warn(`Warning: failed to detach ${mountDir}: ${error.message}`);
      }
    }
  }

  const report = {
    os: hostOs(),
    arch,
    channel: "dmg",
    host,
    signingMode: requireSigned && isDeveloperSigned ? "developer-id-notarized" : "ad-hoc",
    minSystemVersion: "14.2",
    executable,
    onnx: skipSelfTest ? "skipped" : "Silero-v6.2.1-session-loaded",
  };
  writeFileSync(join(artifactRoot, "macos-aarch64-dmg.runtime.json"), `${JSON.stringify(report, null, 2)}\n`);

  if (preview) {
    validatePackage(outputDmg, { os: "macos", arch, channel: "dmg" });
  } else {
    writeTargetManifest({ root: artifactRoot, version, os: "macos", arch, channel: "dmg" });
    const outputUpdaterArchive = join(artifactRoot, `VRCS-${version}-macos-arm64.app.tar.gz`);
    rmSync(outputUpdaterArchive, { force: true });
    rmSync(`${outputUpdaterArchive}.sig`, { force: true });
    run("tar", ["-czf", outputUpdaterArchive, "-C", dirname(builtApp), "VRCS.app"], {
      env: { ...env, COPYFILE_DISABLE: "1" },
    });
    if (updaterSigned) {
      tauri(["signer", "sign", "--app-version", version, outputUpdaterArchive]);
    }
    writeTargetManifest({ root: artifactRoot, version, os: "macos", arch, channel: "app" });
  }
} finally {
  for (const configPath of generatedConfigs) rmSync(configPath, { force: true });
  rmSync(work, { recursive: true, force: true });
}
