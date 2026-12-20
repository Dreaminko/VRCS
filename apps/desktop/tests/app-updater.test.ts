import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

import {
  isDevelopmentBuild,
  resolveManualUpdatesKey,
  resolveUpdateStatusKey,
  updaterErrorCode,
} from "../src/updates/app-updater.ts";
import {
  extractNotesPreview,
  formatBytes,
  formatDownloadSpeed,
  formatPublishDate,
  isNightlyVersion,
  mergeChangelogEntries,
  parseChangelogDocument,
  parseLocalizedReleaseNotes,
  resolveReleaseNotesLocale,
  resolveUpdateErrorKey,
  stripPlatformNotesSection,
} from "../src/updates/update-notes.ts";

test("classifies macOS, development, and unconfigured build update states accurately", () => {
  const macosApp = {
    version: "0.5.6",
    variant: "standard" as const,
    os: "macos",
    arch: "aarch64",
    packageChannel: "app" as const,
    updaterAvailable: true,
    canInstall: true,
  };
  assert.equal(isDevelopmentBuild(macosApp), false);
  assert.equal(resolveUpdateStatusKey("idle", macosApp, null), "updates.status.ready");
  assert.equal(resolveUpdateStatusKey("upToDate", macosApp, null), "updates.status.upToDate");
  assert.equal(resolveUpdateStatusKey("available", macosApp, null), "updates.status.available");
  assert.equal(resolveManualUpdatesKey(macosApp), null);

  const macosReadOnlyApp = { ...macosApp, canInstall: false };
  assert.equal(resolveManualUpdatesKey(macosReadOnlyApp), "platform.manual_updates_macos");

  for (const channel of ["dmg", "translocated"] as const) {
    const info = { ...macosApp, packageChannel: channel, canInstall: false };
    assert.equal(isDevelopmentBuild(info), false);
    assert.equal(resolveUpdateStatusKey("idle", info, null), "updates.status.ready");
    assert.equal(resolveManualUpdatesKey(info), "platform.manual_updates_macos");
  }

  const macosDev = {
    version: "0.5.6",
    variant: "standard" as const,
    os: "macos",
    arch: "aarch64",
    packageChannel: "development" as const,
    updaterAvailable: false,
    canInstall: false,
  };
  assert.equal(isDevelopmentBuild(macosDev), true);
  assert.equal(resolveUpdateStatusKey("idle", macosDev, null), "updates.status.unavailable");
  assert.equal(resolveManualUpdatesKey(macosDev), null);

  const browserDev = {
    version: "development",
    variant: "standard" as const,
    updaterAvailable: false,
    canInstall: false,
  };
  assert.equal(isDevelopmentBuild(browserDev), true);
  assert.equal(resolveUpdateStatusKey("idle", browserDev, null), "updates.status.unavailable");
  assert.equal(resolveManualUpdatesKey(browserDev), null);

  const unconfiguredRelease = {
    version: "0.5.6",
    variant: "standard" as const,
    os: "windows",
    arch: "x86_64",
    packageChannel: "installer" as const,
    updaterAvailable: false,
    canInstall: false,
  };
  assert.equal(isDevelopmentBuild(unconfiguredRelease), false);
  assert.equal(resolveUpdateStatusKey("idle", unconfiguredRelease, null), "updates.status.unconfigured");
  assert.equal(resolveManualUpdatesKey(unconfiguredRelease), null);

  assert.equal(resolveUpdateStatusKey("idle", null, null), "updates.status.ready");
  assert.equal(resolveManualUpdatesKey(null), null);

  const linuxDeb = {
    version: "0.5.6",
    variant: "standard" as const,
    os: "linux",
    arch: "x86_64",
    packageChannel: "deb" as const,
    updaterAvailable: true,
    canInstall: false,
  };
  assert.equal(resolveManualUpdatesKey(linuxDeb), "platform.manual_updates");

  const linuxAppImage = {
    ...linuxDeb,
    packageChannel: "appimage" as const,
    canInstall: true,
  };
  assert.equal(resolveManualUpdatesKey(linuxAppImage), null);
});

test("normalizes native updater errors to localization keys", () => {
  assert.equal(updaterErrorCode("update.no_pending"), "no_pending");
  assert.equal(updaterErrorCode("update.timeout"), "timeout");
  assert.equal(updaterErrorCode("update.download_failed"), "download_failed");
  assert.equal(updaterErrorCode("update.signature_invalid"), "signature_invalid");
  assert.equal(updaterErrorCode("update.install_failed"), "install_failed");
  assert.equal(updaterErrorCode("update.unknown_code"), "failed");
  assert.equal(updaterErrorCode(new Error("network failed")), "failed");
  assert.equal(resolveUpdateErrorKey("signature_invalid"), "signature_invalid");
  assert.equal(resolveUpdateErrorKey("bogus"), "failed");
});

test("strips automated platform appendix and nightly footer from release notes", () => {
  const source = [
    "### Features",
    "- Added rich update details dialog.",
    "",
    "<!-- vrcs-platform-notes-start -->",
    "<details>",
    "<summary>Platform &amp; Installation Notes</summary>",
    "Boilerplate",
    "</details>",
    "<!-- vrcs-platform-notes-end -->",
  ].join("\n");
  assert.equal(
    stripPlatformNotesSection(source),
    "### Features\n- Added rich update details dialog.",
  );

  const nightlyBody = [
    "VRCS 0.4.1-nightly.20261125 Nightly",
    "",
    "### Fixes",
    "- Fixed subtitle scroll.",
    "",
    "---",
    "",
    "Build date: 2026-11-25 (Beijing time)",
    "Source commit: `abc1234`",
  ].join("\n");
  assert.equal(
    stripPlatformNotesSection(nightlyBody),
    "VRCS 0.4.1-nightly.20261125 Nightly\n\n### Fixes\n- Fixed subtitle scroll.",
  );
});

test("extracts clean preview bullet points from markdown release notes", () => {
  const notes = [
    "### Features",
    "- **Updater**: Show [release notes](https://github.com/Dreaminko/VRCS/releases) inside the toast.",
    "- Support `skipVersion` persistence.",
    "",
    "### Fixes",
    "- Keep pending update on retry.",
    "- Fourth item should be omitted.",
  ].join("\n");

  assert.deepEqual(extractNotesPreview(notes, 3), [
    "Updater: Show release notes inside the toast.",
    "Support skipVersion persistence.",
    "Keep pending update on retry.",
  ]);
  assert.deepEqual(extractNotesPreview("", 3), []);
});

test("formats bytes, speeds, publish dates, and nightly versions", () => {
  assert.equal(formatBytes(0), "0 B");
  assert.equal(formatBytes(512), "512 B");
  assert.equal(formatBytes(1536), "2 KB");
  assert.equal(formatBytes(5 * 1024 * 1024), "5.0 MB");
  assert.equal(formatDownloadSpeed(2.5 * 1024 * 1024), "2.5 MB/s");
  assert.equal(formatDownloadSpeed(0), null);
  assert.ok(formatPublishDate("2026-11-25T08:00:00Z", "en-US"));
  assert.equal(formatPublishDate("not-a-date", "en-US"), null);
  assert.equal(isNightlyVersion("0.4.1-nightly.20261125"), true);
  assert.equal(isNightlyVersion("0.4.1"), false);
});

test("heuristically splits bilingual release notes and strips compare footer", () => {
  const bilingual = [
    "#### Features & Improvements",
    "",
    "- **Native GPU UI renderer for VR overlays**: Replaced `WebView2/WGC` with `vr_overlay::gpu_ui`.",
    "- **Interactive VR layout edit mode**: Added Layout Edit Mode and 6DoF wrist placement.",
    "",
    "#### Bug Fixes & Improvements",
    "",
    "- **GPU UI CJK font consistency**: Stabilized font family selection.",
    "",
    "---",
    "",
    "#### 新功能与体验优化",
    "",
    "- **VR 覆盖层原生 GPU UI 渲染器**：使用直接 GPU 渲染器（`vr_overlay::gpu_ui`，基于 `taffy`、`cosmic-text`）取代 WebView2/WGC。",
    "- **VR 交互式布局编辑模式**：新增 6DoF 手腕菜单定位与交互编辑。",
    "",
    "#### 问题修复与体验改进",
    "",
    "- **GPU UI 中日韩字体一致性**：修复文本引擎字重对齐问题。",
    "",
    "**Full Changelog / 完整变更** · [0.4.3...0.4.4](https://github.com/Dreaminko/VRCS/compare/0.4.3...0.4.4)",
  ].join("\n");

  const parsed = parseLocalizedReleaseNotes(bilingual);
  assert.equal(parsed.sections.length, 2);
  assert.deepEqual(
    parsed.sections.map((section) => ({ code: section.code, label: section.label })),
    [
      { code: "en", label: "English" },
      { code: "zh", label: "中文" },
    ],
  );

  const enSection = parsed.sections[0].markdown;
  assert.match(enSection, /#### Features & Improvements/);
  assert.doesNotMatch(enSection, /新功能与体验优化/);
  assert.doesNotMatch(enSection, /Full Changelog|完整[变變]更|\/compare\//i);

  const zhSection = parsed.sections[1].markdown;
  assert.match(zhSection, /#### 新功能与体验优化/);
  assert.doesNotMatch(zhSection, /Features & Improvements/);
  assert.doesNotMatch(zhSection, /Full Changelog|完整[变變]更|\/compare\//i);
});

test("parses explicit vrcs-lang markers with native labels and strips compare footer", () => {
  const marked = [
    "<!-- vrcs-lang:en -->",
    "### Features",
    "- Added multi-language release notes viewer.",
    "",
    "---",
    "",
    "<!-- vrcs-lang:zh-CN -->",
    "### 新功能",
    "- 新增多语言更新说明切换。",
    "",
    "---",
    "",
    "<!-- vrcs-lang:ja-JP -->",
    "### 新機能",
    "- 多言語リリースノート切り替えを追加しました。",
    "",
    "<!-- vrcs-lang:common -->",
    "Shared notice for all languages.",
    "",
    "**Full Changelog / 完整变更** · [0.4.4...0.4.5](https://github.com/Dreaminko/VRCS/compare/0.4.4...0.4.5)",
  ].join("\n");

  const parsed = parseLocalizedReleaseNotes(marked);
  assert.deepEqual(
    parsed.sections.map((section) => ({ code: section.code, label: section.label })),
    [
      { code: "en", label: "English" },
      { code: "zh-CN", label: "简体中文" },
      { code: "ja-JP", label: "日本語" },
    ],
  );

  for (const section of parsed.sections) {
    assert.match(section.markdown, /Shared notice for all languages\./);
    assert.doesNotMatch(section.markdown, /Full Changelog|完整[变變]更|変更履歴|\/compare\//i);
    assert.doesNotMatch(section.markdown, /---/);
  }
});

test("keeps single-language, nightly, and code-fenced horizontal rules unsplit", () => {
  const singleWithHrAndFence = [
    "#### Features & Improvements",
    "",
    "- **UniText**: Added UniText avatar prop OSC output integration.",
    "",
    "---",
    "",
    "#### Bug Fixes & Improvements",
    "",
    "- **Linux VR**: Retained the last surface frame across short GPU stalls.",
    "",
    "```markdown",
    "---",
    "#### 中文示例在代码块内",
    "- 不应触发多语言拆分",
    "**Full Changelog / 完整变更** · [0.4.3...0.4.4](https://github.com/Dreaminko/VRCS/compare/0.4.3...0.4.4)",
    "```",
  ].join("\n");

  const parsedSingle = parseLocalizedReleaseNotes(singleWithHrAndFence);
  assert.equal(parsedSingle.sections.length, 1);
  assert.equal(parsedSingle.sections[0].code, "en");
  assert.match(parsedSingle.sections[0].markdown, /Bug Fixes & Improvements/);
  assert.match(parsedSingle.sections[0].markdown, /中文示例在代码块内/);
  assert.match(parsedSingle.sections[0].markdown, /\*\*Full Changelog \/ 完整变更\*\*/);

  const nightly = [
    "VRCS 0.4.5-nightly.20261129 Nightly (2026-11-29, `abc1234`)",
    "",
    "### Features",
    "- **desktop**: improve changelog language selector (`abc1234`)",
    "",
    "[Full Changelog](https://github.com/Dreaminko/VRCS/compare/0.4.4...abc1234)",
  ].join("\n");

  const parsedNightly = parseLocalizedReleaseNotes(nightly);
  assert.equal(parsedNightly.sections.length, 1);
  assert.equal(resolveReleaseNotesLocale(parsedNightly, "zh-CN"), parsedNightly.sections[0].code);
  assert.doesNotMatch(parsedNightly.sections[0].markdown, /Full Changelog|\/compare\//i);

  const localizedCompare = [
    "### 更新内容",
    "- 修复若干问题。",
    "",
    "**完整变更对比**：https://github.com/Dreaminko/VRCS/compare/0.4.3...0.4.4",
  ].join("\n");
  const parsedLocalizedCompare = parseLocalizedReleaseNotes(localizedCompare);
  assert.equal(parsedLocalizedCompare.sections.length, 1);
  assert.doesNotMatch(parsedLocalizedCompare.sections[0].markdown, /完整变更对比|\/compare\//i);
});

test("resolves preferred UI locale and extracts localized preview bullets", () => {
  const bilingual = [
    "#### Features & Improvements",
    "- **Renderer**: Direct GPU UI overlay pipeline.",
    "- **Layout**: Interactive 6DoF edit mode.",
    "",
    "---",
    "",
    "#### 新功能与体验优化",
    "- **渲染器**：原生 GPU UI 覆盖层管线。",
    "- **布局**：交互式 6DoF 编辑模式。",
    "",
    "**Full Changelog / 完整变更** · [0.4.3...0.4.4](https://github.com/Dreaminko/VRCS/compare/0.4.3...0.4.4)",
  ].join("\n");

  const parsedBilingual = parseLocalizedReleaseNotes(bilingual);
  assert.equal(resolveReleaseNotesLocale(parsedBilingual, "zh-CN"), "zh");
  assert.equal(resolveReleaseNotesLocale(parsedBilingual, "zh-Hant"), "zh");
  assert.equal(resolveReleaseNotesLocale(parsedBilingual, "en-US"), "en");
  assert.equal(resolveReleaseNotesLocale(parsedBilingual, "ja-JP"), "en");

  const explicitWithJaAndHant = parseLocalizedReleaseNotes([
    "<!-- vrcs-lang:en -->",
    "- English item",
    "<!-- vrcs-lang:zh-CN -->",
    "- 简体中文条目",
    "<!-- vrcs-lang:zh-Hant -->",
    "- 繁體中文條目",
    "<!-- vrcs-lang:ja-JP -->",
    "- 日本語項目",
  ].join("\n"));

  assert.equal(resolveReleaseNotesLocale(explicitWithJaAndHant, "zh-Hant"), "zh-Hant");
  assert.equal(resolveReleaseNotesLocale(explicitWithJaAndHant, "ja-JP"), "ja-JP");
  assert.equal(resolveReleaseNotesLocale(explicitWithJaAndHant, "zh-CN"), "zh-CN");

  assert.deepEqual(extractNotesPreview(bilingual, 2, "zh-CN"), [
    "渲染器：原生 GPU UI 覆盖层管线。",
    "布局：交互式 6DoF 编辑模式。",
  ]);
  assert.deepEqual(extractNotesPreview(bilingual, 2, "en-US"), [
    "Renderer: Direct GPU UI overlay pipeline.",
    "Layout: Interactive 6DoF edit mode.",
  ]);

  const footerOnly = "**Full Changelog / 完整变更** · [0.4.3...0.4.4](https://github.com/Dreaminko/VRCS/compare/0.4.3...0.4.4)";
  assert.deepEqual(extractNotesPreview(footerOnly, 2, "zh-CN"), []);
});

test("parses docs/CHANGELOG.md into versioned entries and splits multilingual notes", () => {
  const changelog = readFileSync(new URL("../../../docs/CHANGELOG.md", import.meta.url), "utf8");
  const entries = parseChangelogDocument(changelog);
  assert.ok(entries.length >= 5);

  for (const entry of entries) {
    const localized = parseLocalizedReleaseNotes(entry.notes);
    assert.deepEqual(
      localized.sections.map((section) => ({ code: section.code, label: section.label })),
      [
        { code: "en", label: "English" },
        { code: "zh", label: "中文" },
        { code: "ja-JP", label: "日本語" },
      ],
      `Expected English, Chinese, and Japanese sections for ${entry.version}`,
    );
  }

  const v044 = entries.find((entry) => entry.version === "0.4.4");
  assert.ok(v044);
  assert.equal(v044.publishedAt, "2026-11-28");
  assert.equal(v044.channel, "stable");
  assert.equal(v044.releaseUrl, "https://github.com/Dreaminko/VRCS/releases/tag/0.4.4");

  const localized = parseLocalizedReleaseNotes(v044.notes);
  assert.match(localized.sections[2].markdown, /#### 新機能と改善/);
  for (const section of localized.sections) {
    assert.doesNotMatch(section.markdown, /Full Changelog|完整[变變]更|変更履歴|\/compare\//i);
  }
  assert.equal(resolveReleaseNotesLocale(localized, "ja-JP"), "ja-JP");
  assert.ok(extractNotesPreview(v044.notes, 2, "ja-JP")[0]?.includes("GPU UI"));
  assert.equal(formatPublishDate(v044.publishedAt, "en-US"), "Nov 28, 2026");
});

test("merges bundled, remote, and pending update changelogs in semver order", () => {
  const bundled = parseChangelogDocument([
    "## [0.4.4] - 2026-11-28",
    "- Bundled 0.4.4 notes.",
    "",
    "## [0.4.3] - 2026-11-26",
    "- Bundled 0.4.3 notes.",
  ].join("\n"));

  const remote = [
    {
      version: "0.4.5",
      publishedAt: "2026-11-30T10:00:00Z",
      channel: "stable" as const,
      notes: "Remote 0.4.5 stable notes.",
      releaseUrl: "https://github.com/Dreaminko/VRCS/releases/tag/0.4.5",
    },
    {
      version: "0.4.5-nightly.20261129",
      publishedAt: "2026-11-29T08:00:00Z",
      channel: "nightly" as const,
      notes: "Remote nightly notes.",
      releaseUrl: "https://github.com/Dreaminko/VRCS/releases/tag/nightly-20261129",
    },
    {
      version: "0.4.4",
      publishedAt: "2026-11-28T12:00:00Z",
      channel: "stable" as const,
      notes: "",
      releaseUrl: "https://github.com/Dreaminko/VRCS/releases/tag/0.4.4",
    },
  ];

  // Without includeNightly, unrelated nightly prereleases are hidden unless matching current or availableUpdate.
  const stableOnly = mergeChangelogEntries({
    bundled,
    remote,
    currentVersion: "0.4.4",
    includeNightly: false,
  });
  assert.deepEqual(stableOnly.map((entry) => entry.version), ["0.4.5", "0.4.4", "0.4.3"]);
  assert.equal(stableOnly[1].notes, "- Bundled 0.4.4 notes.");

  // With includeNightly or matching currentVersion/availableUpdate, nightlies sort beneath their stable core version.
  const withNightly = mergeChangelogEntries({
    bundled,
    remote,
    availableUpdate: {
      version: "0.4.5-nightly.20261130",
      notes: "Pending nightly notes.",
      publishedAt: "2026-11-30T01:00:00Z",
      channel: "nightly",
      releaseUrl: "https://github.com/Dreaminko/VRCS/releases/tag/nightly-20261130",
    },
    currentVersion: "0.4.5-nightly.20261129",
    includeNightly: false,
  });
  assert.deepEqual(
    withNightly.map((entry) => entry.version),
    ["0.4.5", "0.4.5-nightly.20261130", "0.4.5-nightly.20261129", "0.4.4", "0.4.3"],
  );
});
