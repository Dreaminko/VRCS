# Contributing to VRCS

Thank you for helping improve VRCS.

By contributing, you agree that your contributions are licensed under the
[GNU Affero General Public License v3.0](../LICENSE) (`AGPL-3.0-only`).

## Contents

- [Project layout](#project-layout)
- [Contribution workflow](#contribution-workflow)
- [Localization](#localization)
- [Development setup](#development-setup)
- [Linux development](#linux-development)
- [macOS development](#macos-development)
- [Running checks and tests](#running-checks-and-tests)
- [Local Qwen runtime and Vulkan builds](#local-qwen-runtime-and-vulkan-builds)
- [Experimental player audio and network capture](#experimental-player-audio-and-network-capture)
- [CI, preview builds, and releases](#ci-preview-builds-and-releases)

## Project layout

| Path | Responsibility |
| --- | --- |
| `core/` | Rust backend (`vrcs-core`): audio capture, VAD, local/cloud ASR, translation, OCR/VQA, Automation engine, Global Search AI, SQLite history, dictionaries, Ruby annotations, AnkiConnect, OSC, MCP, LAN inference server, LAN secondary display (`core/src/lan_display/`), and HTTP/WebSocket API. |
| `apps/desktop/` | React + TypeScript + Vite desktop frontend, localization files (`src/i18n/locales/`), and unit/browser tests (`tests/`). |
| `apps/desktop/src-tauri/` | Tauri shell (`vrcs-desktop`), native desktop/VR integration, embedded Core lifecycle, and Linux/macOS `--network-helper` entry point. |
| `crates/player-audio-scan/` | Rust crate for experimental VRChat network-capture key scanning and packet authentication. |
| `packaging/` | Linux polkit policy, macOS `Info.plist` / `Entitlements.plist`, and distribution packaging files. |
| `scripts/` | Build, CI change-detection, localization, release metadata, and verification scripts. |
| `docs/` | Tracked contributor guides, configuration reference ([CONFIGURATION.md](CONFIGURATION.md)), localization guide, changelog, and third-party notices. |

## Contribution workflow

- **Discuss major changes first**: Open an issue before starting large architectural changes, new platform integrations, or breaking configuration changes.
- **Keep commits and PRs focused**: Follow the repository's Conventional Commits style (for example, `feat(desktop): ...`, `fix(ocr): ...`, `perf(core): ...`, `docs: ...`) and avoid mixing unrelated refactors.
- **Do not commit generated artifacts**: Keep build outputs (`dist/`, `target/`, `.build/`, `release-artifacts/`), local configs, databases, downloaded models, and capture dumps out of version control.
- **Protect privacy in tests and fixtures**: Always use synthetic text, audio, player identities, packets, and loopback mocks with fake credentials. Never commit real conversation transcripts, private screenshots, live captures, or session keys.
- **Preserve updater and config compatibility**: Changes to release metadata, application identifiers, or updater signing must remain compatible with existing installations. Keep versioned config migration backups (`*.v*.backup.json`) intact when working on schema migrations.

## Localization

Adding a language is a file-only contribution: generate a locale JSON file, translate it, and submit it with localization checks passing. Valid locale files are discovered automatically.

See [LOCALIZATION.md](LOCALIZATION.md) for the generator command (`npm run i18n:new`), locale contract, validation (`npm run check:i18n`), and in-app review checklist.

## Development setup

### Common prerequisites

- **Node.js 24+** (`npm`)
- **Rustup**: Rust uses the version and components pinned in [`rust-toolchain.toml`](../rust-toolchain.toml) (`rustfmt`, `clippy`). Rustup installs them automatically when running any Cargo command in this repository. Only bump the pinned toolchain after Windows, Linux, and `macos (aarch64)` CI checks pass with the new version.
- **CMake** on `PATH`

CPU and Vulkan builds do **not** require a GPU SDK or shader compiler.

### Windows (`x64`)

Install [Visual Studio Build Tools](https://visualstudio.microsoft.com/downloads/) with the **Desktop development with C++** workload in addition to the common prerequisites.

Run from the repository root in PowerShell:

```powershell
npm install
```

Common startup commands (see also [README.md](../README.md#development) and [core/README.md](../core/README.md)):

| Command | Purpose |
| --- | --- |
| `npm run dev` | Start the Tauri desktop app (CPU local Qwen ASR by default; suitable for UI, cloud ASR/translation, and general development). |
| `npm run dev:vulkan` | Start the desktop app with the `vulkan` feature enabled for GPU-accelerated local Qwen ASR. |
| `npm run dev:core` | Run standalone `vrcs-core` backend (`127.0.0.1:8766`) for backend/API debugging. |
| `npm run dev:vr -- [--live \| --capture-smoke]` | Launch the isolated VR preview harness (starts a local Vite server and temporary Tauri preview config). |
| `npm run build` | Build the Windows `x64` release installer with CPU and Vulkan support. |

<a id="linux-development-initial-adaptation"></a>
## Linux development

VRCS publishes native Linux `x86_64` desktop packages (`.deb`, `.rpm`, and `AppImage`) targeting the **Ubuntu 24.04 (`glibc 2.39+`)** ABI baseline (also compatible with Ubuntu 24.04+ and Debian 13+ derivatives). Linux `ARM64` remains deferred.

### Linux setup

After installing Node.js 24+ and Rustup, run from the repository root inside a graphical user session:

```sh
bash scripts/install-linux-deps.sh
npm ci
npm run dev
```

- `scripts/install-linux-deps.sh` installs WebKitGTK 4.1 / GTK3, PipeWire/SPA, D-Bus, AppIndicator, native build tools, RPM inspection/packaging tools (`rpm`, `rpm2cpio`, `cpio`), CJK fonts, `libopus0`, `pkexec`, and `polkitd`. Treat it as a build prerequisite list rather than a cross-distro portability guarantee.
- Use `npm run dev:vulkan` to enable Vulkan Qwen acceleration. This requires the system Vulkan loader (`libvulkan1` on Debian/Ubuntu/openSUSE, `vulkan-loader` on Fedora) and a compatible GPU driver—not a GPU SDK.
- `npm run dev` and `npm run dev:vulkan` dispatch through `scripts/run-tauri.mjs` (`npm run build` remains the Windows installer script; see [Linux packaging](#linux-packaging) for Linux bundles).

### Linux network capture helper setup

Experimental per-player audio and Chatbox network reception on Linux require:

1. `/usr/bin/vrcs-desktop` (with built-in `--network-helper` support) and its polkit policy at `/usr/share/polkit-1/actions/app.vrcs.network-capture.policy`.
2. A running polkit authentication agent in the graphical session (start your compositor's agent on minimal Wayland setups).
3. System Opus (`libopus0` on Debian/Ubuntu/openSUSE; `opus` on Fedora/Arch).

`.deb` and `.rpm` packages install both the binary and policy automatically. `AppImage` and `npm run dev` intentionally do **not** install or elevate a user-writable checkout binary via `pkexec`, and there is no standalone helper package.

For Arch Linux (`x86_64`) or manual source-tree installation after setting up Rust:

```sh
sudo pacman -S --needed polkit opus
npm ci
npm run build:frontend
cargo build --locked -p vrcs-desktop --target-dir .build
sudo install -d -o root -g root -m 0755 /usr/bin /usr/share/polkit-1/actions
sudo install -o root -g root -m 0755 .build/debug/vrcs-desktop /usr/bin/vrcs-desktop
sudo install -o root -g root -m 0644 packaging/linux/app.vrcs.network-capture.policy /usr/share/polkit-1/actions/app.vrcs.network-capture.policy
```

Security and maintenance rules:

- Always install to the canonical `/usr/bin/vrcs-desktop` path authorized by the polkit policy (`vrcs-desktop` refuses to run under `pkexec` without `--network-helper`).
- Keep the binary and its parent directories root-owned and not writable by group or others. Never symlink it into a user-writable checkout or set the setuid bit.
- Run VRCS as your normal user and authorize the first capture through your session's polkit agent.
- To update a manual install, stop capture and repeat the build and `install` commands from the matching revision. To uninstall:

```sh
sudo rm -f /usr/bin/vrcs-desktop /usr/share/polkit-1/actions/app.vrcs.network-capture.policy
```

For `.deb` or `.rpm` installations, upgrade or remove through your system package manager instead.

### Linux packaging

Build native Linux packages with Qwen Vulkan support using:

```sh
node scripts/build-linux-release.mjs
```

Useful flags:

- `--deb-only`, `--rpm-only`, `--appimage-only`: limit local packaging to a single format.
- `--preview`: stage an unsigned preview directory with the same inference support.
- `--verify-packages`: additionally verify `.deb`/`.rpm` packaging in preview mode.
- `--max-glibc 2.39`: enforce the ELF glibc version ceiling.

Packaging notes:

- Runtime dependencies include managed `llama.cpp` system requirements (`libgomp1`, `libssl3`/`libssl3t64`/`libssl.so.3`, `libstdc++6`, `libgcc-s1`, Opus, and the Vulkan loader), not all of which appear directly in `vrcs-desktop`'s ELF `DT_NEEDED` list.
- `.rpm` packages declare cross-distro SONAME and `/usr/bin/pkexec` dependencies so one package covers Fedora, Nobara, Bazzite, RHEL-family 10, openSUSE Tumbleweed, and Mageia.
- `.deb`, `.rpm`, and dev builds cannot self-update in-app (system packages check for updates and guide package-manager updates). Writable `AppImage` builds support signed in-app updates when updater signing keys are configured.

### PipeWire isolated audio test fixture

`core/tests/pipewire-smoke.conf` provides a repeatable headless PipeWire fixture for the ignored `isolated_pipewire_captures_both_sources_and_stops_without_audio` test:

- **Never run this test against your live user audio session**—it destroys its test source.
- Run it only inside a private `PIPEWIRE_RUNTIME_DIR` with `PIPEWIRE_REMOTE=vrcs-test-pipewire`, a private WirePlumber policy instance, and source-to-sink FL/FR links. The non-live source follows a shared graph driver to avoid virtual-source timer starvation.

### Linux platform boundaries

| Area | Implemented boundary |
| --- | --- |
| Capabilities API | Authenticated `GET /api/capabilities` and Tauri `platform_capabilities` report `supported`, `available`, and `reason_code`; presence of runtime/model files alone is not treated as feature availability. |
| PipeWire audio | Native PipeWire microphone, sink-monitor, and VRChat process capture use stable device keys. Missing/imported devices require reselection (never silently fall back). Running default-device capture recovers across device loss, stream disconnect, or PipeWire restarts while keeping its PCM channel (waits stay cancellable; explicit device loss and permanent errors still fail). Virtual microphones are selectable; visual-question audio taps are isolated from transcription PCM queue backpressure. |
| Credentials | Secret Service stores profile-isolated credentials with environment-variable precedence and no plaintext fallback. Async callers offload keyring I/O; matching entries are unlocked and snapshotted before mutation, with explicit error reporting if rollback cannot be confirmed. |
| Local Qwen & PLaMo | Managed Qwen CPU/Vulkan uses pinned `llama.cpp` `b13801` assets with size/SHA-256 verification, ELF architecture checks, bounded extraction, staged activation, and child-process cleanup. Switching from CPU to Vulkan downloads the Vulkan runtime (including CPU backends) without re-downloading ASR models. Local PLaMo on Linux `x86_64` defaults to CPU and supports Vulkan GPU acceleration via a separate authenticated loopback process sharing the verified runtime, with independent model and license consent. |
| VR & desktop vision | Linux `x86_64` VR subtitles, wrist overlays, dashboard, and controller input (OpenXR/OpenVR) are enabled by default using the native GPU UI renderer (`vr_overlay::gpu_ui`). VR scene capture (`vr.scene_capture`, used by VR OCR and VR VQA) remains disabled (`vr.scene_capture_unavailable`) pending upstream OpenXR/Monado APIs. Desktop OCR and VQA via `org.freedesktop.portal.Screenshot` remain available, and OSC sending is independent. |
| Shortcuts, storage & UI | X11 global shortcuts use native XCB key grabs; Wayland uses opt-in GlobalShortcuts Portal bindings (config changes or closing the Portal session invalidate authorization and require rebinding). Data stays in Tauri's private local data directory (`.vrcs`) with owner-only permissions on configs, backups, and databases; logs go to `$XDG_STATE_HOME/vrcs/logs` (default `$HOME/.local/state/vrcs/logs`). Wayland compact subtitles do not guarantee global stacking; tray failure falls back to close-to-exit. |
| Network capture & logs | Standalone VRChat log watcher locates the Wine/Proton prefix and shares its snapshot with world markers and network capture without triggering polkit. Candidate network packets require fresh inode/endpoint/target-fd confirmation (stale packets are discarded on inventory change; ambiguous IPv6 sockets are rejected conservatively; `/proc` reads are not atomic with packet arrival). Confirmed game exit returns capture to waiting; startup/auth failures hand off child reaping. |

<details>
<summary>Linux acceptance status, measured evidence, and milestone gates (M0–M5)</summary>

CI checks, ONNX load verification, and container install tests do not replace real desktop-session or VR hardware acceptance. No milestone's complete exit condition is claimed until hardware and desktop verification finishes.

**Measured evidence** (2026-11-10 unless noted; `x86_64` Xeon E3-1245 v6, Arch / niri Wayland unless stated otherwise):

| Boundary | Exercised result | Not yet established |
| --- | --- | --- |
| Native desktop | WebKitGTK onboarding, settings, and compact-window interaction; Core startup and config migration | GNOME/KDE sessions, Windows regression |
| PipeWire 1.6.10 / WirePlumber 0.5.18 | Disposable graph at 48 kHz and 44.1 kHz; mic & monitor each delivered 24x512 finite nonzero mono 16 kHz samples; stop 23/28 ms; missing/numeric IDs and destroyed source rejected | Physical devices, hotplug/default switching, 30-minute run, Ubuntu PipeWire baseline |
| PipeWire default recovery (2026-11-11) | Disposable graph: default source removal/recreation and live PipeWire restart resumed mic/monitor PCM; explicit source loss failed; captures stopped within 1 s while defaults were absent | Physical unplug/replug, desktop audio-service integration |
| Secret Service | Disposable D-Bus/GNOME keyring: two profiles, reconnect reads, update, idempotent delete passed | Real user unlock/cancel UI, desktop restart persistence |
| Qwen CPU | Pinned download/install/launch; 0.6B Q8 transcribed fixed JFK sample on both channels; forced-exit recovery passed (104.52 s full lifecycle) | Sustained real-time performance |
| Qwen Vulkan (`x86_64`) | Pinned Vulkan runtime download/verify/install/enumerate passed; Intel HD P630 / Mesa 26.2.6 transcribed JFK sample on both channels and recovered after forced exit (45.15 s combined CPU/GPU lifecycle) | AMD/NVIDIA drivers, sustained performance, GPU-startup fallback hardware acceptance |
| PLaMo CPU (`x86_64`) | Revision-bound license consent, 573 MB SHA-verified download, preview API (en->ja 3.262 s cold, ja->en 0.189 s, zh-Hans->zh-Hant 0.408 s), 16 concurrent translations with Qwen recovery (max 0.421 s), unload/reload, SIGKILL recovery, migration/rollback, and Core shutdown reaping passed | Other CPUs, long-text throughput |
| ONNX CPU | Silero v6.2.1, Smart Turn prediction, PP-OCR multilingual two-image inference (cold 3.413 s / warm 1.617 s) | Broader CPU performance |
| Ubuntu 24.04 `x86_64` deb / AppImage | Native packages built, extracted, deps resolved, first-start Silero self-test passed; unsigned metadata rejection tests 10/10 passed | Clean-machine graphical install/upgrade, signed publication (`GLIBC_2.39` ceiling applies to AppImage too) |
| ScreenCast Portal / niri 26.04 | Source authorization, linear DMA-BUF freeze, in-app region selection, local OCR (2.560 s incl. 2.005 s model load), and cancellation recovery passed | Cloud VQA response, GNOME/KDE sessions, mixed displays/rotation |
| GlobalShortcuts Portal / niri | Interface v2 detected; authorization returned unavailable, UI reported limitation and screenshot buttons stayed usable | Real binding/activation/replacement on a supported backend |

**Remaining milestone acceptance gates** (missing prerequisites: real SteamVR/OpenXR headset & controllers, configured cloud provider credentials, and real VRChat/Proton traffic):

| Milestone | Remaining acceptance |
| --- | --- |
| M0 | Real SteamVR/OpenXR static and dynamic headset submission. |
| M1 | Clean `x86_64` `.deb`/`.rpm` install, real dual-source / cloud ASR / translation / subtitle / VRChat OSC loop, restart persistence, GNOME X11/Wayland, and long-running device tests. |
| M2 | Broader `x86_64` GPU-driver and sustained local-inference acceptance. |
| M3 | Real-headset acceptance for Linux `x86_64` subtitles, wrist overlays, dashboard, controller input, and runtime/host recovery. |
| M4 | End-to-end Portal desktop selection/OCR/VQA and cancellation across target desktops; real global-shortcut binding/activation. |
| M5 | Linux `x86_64` `AppImage`/`.deb`/`.rpm` install/upgrade, signed-update rejection, offline restart, read-only installation, and KDE Wayland verification. |

When rolling back older installations (for example across schema 41/42/43 device-key and per-account policy migrations), keep the versioned backup alongside its matching binary; do not delete history, models, or keyring entries to roll back.

</details>

<a id="macos-development"></a>
## macOS development

VRCS targets **Apple Silicon (`aarch64-apple-darwin`) + macOS 14.2 (Sonoma) or newer**, with full desktop support (Core Audio Process Taps, Keychain, Metal `llama.cpp` inference, Carbon global shortcuts, `ScreenCaptureKit` OCR/VQA, Obelisk FX integration, and experimental VRChat network capture via a session-scoped privileged `--network-helper` using BPF, read-only Mach VM scanning, and `libopus` such as Homebrew `opus` for voice decoding). VR Overlay remains unsupported on macOS.

### macOS setup

Install Xcode Command Line Tools, Node.js 24+, Rustup (toolchain pinned in `rust-toolchain.toml`), and CMake, then run:

```sh
npm ci
npm run dev
```

### macOS packaging (ad-hoc signed DMG and updater archive)

Release and preview builds do not require an Apple Developer ID certificate or notarization Secrets:

```sh
node scripts/build-macos-release.mjs --preview
node scripts/build-macos-release.mjs
```

- `build-macos-release.mjs` builds `VRCS.app`, verifies Mach-O `arm64` architecture, `Info.plist` usage descriptions / Bonjour `_oscjson._tcp` and `_vrcs-infer._tcp`, and bundled notices, applies ad-hoc signing (`codesign --force --deep --sign - --entitlements packaging/macos/Entitlements.plist`), creates a compressed `.dmg` via `hdiutil`, mounts it read-only, and runs `--release-self-test`.
- Non-preview release builds also package `VRCS-<version>-macos-arm64.app.tar.gz` (and its `.sig` signature when updater signing keys are configured) alongside the `.dmg`, enabling signed in-app updates for `/Applications/VRCS.app` installs (preview, DMG, and read-only installs update manually).
- Supported CLI flags: `--preview` (debug preview DMG), `--require-updater-signed` (requires `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_UPDATER_PUBLIC_KEY` to sign `.app.tar.gz`), `--skip-frontend-build` (reuses an existing `apps/desktop/dist/index.html`), `--skip-self-test` (skips running `--release-self-test` against the mounted DMG), and `--require-signed` (with `APPLE_SIGNING_IDENTITY`, `APPLE_API_KEY`, `APPLE_API_KEY_ID`, and `APPLE_API_ISSUER` to enable Developer ID Hardened Runtime signing and notarization in the future).
- **First-launch self-authorization**: Drag `VRCS.app` to `/Applications` (never run directly from the DMG), then run `xattr -cr /Applications/VRCS.app` or use **System Settings → Privacy & Security → Open Anyway**. Upgrading an ad-hoc build may require re-approving Keychain and TCC privacy permissions once.

## Running checks and tests

Run the checks relevant to your change from the repository root before opening a pull request.

### Frontend and localization

```powershell
npm audit --audit-level=moderate
npm run check:i18n
npm run check:boundaries
node --test scripts/check-frontend-boundaries.test.mjs
npm run check:styles
node --test scripts/test-check-styles.mjs
npm --workspace apps/desktop test
node --test scripts/dev-vr.test.mjs
npm run build:frontend
```

Desktop stylesheets under `apps/desktop/src/` are validated by `scripts/check-styles.mjs`: define semantic color and shadow/ring tokens in `:root` / `:root[data-theme="dark"]` blocks inside `apps/desktop/src/styles/base.css` instead of raw color literals or literal-color `box-shadow` values elsewhere (outside the tightly scoped theme-invariant allowlist), use the canonical typography scale tokens (`--type-*`, `--weight-*`, `--leading-*`, and `--measure-*`) from `apps/desktop/src/styles/base.css` for font sizes, weights, line heights, and line measures, and use `--z-*` tokens from `base.css` or local stacking integers (`-1` to `6`) for `z-index`. Open [`apps/desktop/style-review.html`](../apps/desktop/style-review.html) to inspect live desktop stylesheets in the interactive style review handbook.

### Rust (Windows)

```powershell
.\scripts\check-rust.ps1
```

`check-rust.ps1` runs `cargo fmt --all -- --check`, strict Clippy (`-D warnings` across all workspace targets plus `vrcs-desktop`'s `vr-preview` feature), and workspace tests (`core`, `apps/desktop/src-tauri`, and `crates/player-audio-scan`).

- For Vulkan-related changes, also run `.\scripts\check-rust.ps1 -Vulkan` (checks `vrcs-core` and `vrcs-desktop` with `--features vulkan`, plus `player-audio-scan`).
- Run a single stage with `-Check format`, `-Check clippy`, or `-Check test`.
- Mirror the Windows CI sequence with `.\scripts\check-rust.ps1 -Ci`.
- Run Rust checks on Windows before submitting desktop capture or Windows overlay changes.

### Rust (Linux)

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo clippy -p vrcs-core -p vrcs-desktop --no-deps --all-targets --locked --features vulkan,vrcs-desktop/vr-preview -- -D warnings
dbus-run-session -- xvfb-run -a cargo test --workspace --locked
cargo test -p vrcs-core --locked --features vulkan asr::qwen_runtime::tests::
```

### Rust (macOS)

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
```

When changing Rust dependencies (`Cargo.toml` / `Cargo.lock`) or `deny.toml`, also run `cargo deny check advisories` locally to match the `cargo-deny` CI job.

### CI and release scripts

To validate CI/build scripts without compiling Rust or downloading runtimes:

```powershell
.\scripts\test-check-rust.ps1
.\scripts\test-release-metadata.ps1
node --test scripts/test-ci-changes.mjs scripts/test-release-ci.mjs scripts/test-release-metadata.mjs
```

### Browser UI fixtures

UI behavior suites (`apps/desktop/tests/*.browser.mjs`) are opt-in local regression tests that run against an installed Chrome or Edge executable with simulated native APIs (they are not wired into `npm test` or CI, and do not require Playwright). Run them sequentially through the `test:browser` script—for example, to run the player-audio and memory-compression suites:

```powershell
npm --workspace apps/desktop run test:browser -- tests/player-audio.browser.mjs tests/player-audio-start.browser.mjs tests/player-controls.browser.mjs tests/memory-compression.browser.mjs
```

Running `npm --workspace apps/desktop run test:browser` with no file arguments executes all `apps/desktop/tests/*.browser.mjs` files sequentially (`--test-concurrency=1`).

## Local Qwen runtime and Vulkan builds

Development builds default to CPU recognition. The `vulkan` Cargo feature controls whether the independently downloaded `llama.cpp` runtime can use Vulkan GPU acceleration—it does not compile GPU shaders in VRCS or modify the Windows registry or `PATH`.

- **Desktop with Vulkan**: `npm run dev:vulkan`
- **Standalone Core with Vulkan**:
  ```powershell
  cargo run --manifest-path core/Cargo.toml --features vulkan
  ```
- **Standalone Core CPU-only**:
  ```powershell
  cargo run --manifest-path core/Cargo.toml --no-default-features
  ```

Device selection behavior:

- Without `vulkan`, automatic mode runs on CPU and explicit GPU selection reports that the Vulkan backend is unavailable.
- With `vulkan`, automatic mode prefers a compatible GPU (using the system Vulkan loader and GPU driver) and falls back to CPU if GPU startup fails; explicit GPU selection reports failure rather than silently falling back.

The desktop app downloads the managed Qwen runtime on demand through Settings. Standalone Core developers who need managed Qwen on Windows can prepare it first via:

```powershell
& .\scripts\prepare-qwen-runtime.ps1
```

## Experimental player audio and network capture

Experimental per-player audio capture and Chatbox network reception share `core/src/player_audio/` and `crates/player-audio-scan/`. The capture module emits independent 16 kHz mono PCM streams, each entering the shared recognition and translation pipeline with its own identity and lifecycle.

Standard unit tests use synthetic packets and local service mocks. Live capture, pagefile access, and local capture replay are opt-in `#[ignore]` tests whose prerequisites are documented on each test.

### Local capture replay

Replay a local capture with its matching session key and an installed Opus library. Each input line has three comma-separated fields: direction (`S` for incoming traffic), capture metadata, and the hexadecimal encrypted packet. Keep captures and keys outside version control and pass them through process-local environment variables:

```powershell
$env:VRCS_TEST_CAPTURE = '<absolute path to a local capture>'
$env:VRCS_TEST_PHOTON_KEY = '<matching 64-character hexadecimal key>'
$env:VRCS_TEST_OPUS_DLL = '<absolute path to opus.dll>'
try {
    cargo test --manifest-path core/Cargo.toml replay_local_capture -- --ignored --nocapture
} finally {
    Remove-Item Env:VRCS_TEST_CAPTURE, Env:VRCS_TEST_PHOTON_KEY, Env:VRCS_TEST_OPUS_DLL -ErrorAction SilentlyContinue
}
```

The replay outputs packet and player-frame counts, identity mappings, and PCM SHA-256 digests without writing raw audio. Optional flags:

- `VRCS_TEST_REQUIRE_VOICE=1`: require incoming voice frames.
- `VRCS_TEST_REQUIRE_NAMES=1`: require identity coverage for every speaking actor.

### Scan benchmarks and `/health` diagnostics

Run synthetic scan benchmarks (no real pagefile access):

```powershell
cargo test --manifest-path crates/player-audio-scan/Cargo.toml benchmark_scan_8455_mib -- --ignored --nocapture
cargo test --manifest-path core/Cargo.toml benchmark_parallel_pagefile_8455_mib -- --ignored --nocapture
```

The scan-crate benchmark measures search and authentication; the Core benchmark adds parallel synthetic-volume reads and buffer cleanup. Neither measures physical disk I/O or Windows paging, so timings do not reflect end-to-end key acquisition in a live game.

At runtime, `/health` exposes `player_audio` counters (`authenticated packets`, directional packet counters `captured_inbound_packets` / `captured_outbound_packets` / `decrypted_inbound_packets` / `decrypted_outbound_packets`, `PCM blocks`, `dropped frames`, `decode errors`), optional Windows capture backend fields (`capture_backend`, `capture_backend_note`), and a `key_scan` object (`stage`, `elapsed_ms`, `scan_elapsed_ms`, `scanned bytes`, `candidate count`, `worker count`):

- `elapsed_ms` covers key acquisition or cached-key authentication; `scan_elapsed_ms` covers the scan pass itself (waiting for the game, world, or network samples is excluded).
- The `streaming` stage indicates the key is authenticated and capture is ready; verify PCM and subtitle output separately.

## CI, preview builds, and releases

### Continuous Integration (`.github/workflows/ci.yml`)

- **`changes`**: Classifies changed paths via `scripts/ci-changes.mjs` (including `packaging/linux/`, `packaging/macos/`, lockfiles/`deny.toml`, docs-drift files, and release scripts) to select required jobs.
- **`ci-scripts`**: Always runs fast CI/release script tests (`test-ci-changes.mjs`, `test-release-ci.mjs`, `test-release-metadata.ps1`) and verifies manifest version consistency; installs packaging inspection tools (`squashfs-tools`, `rpm`, `rpm2cpio`, `cpio`) and runs `test-release-metadata.mjs` on pushes, `workflow_call`, or packaging/script changes.
- **`frontend`**: Runs `npm audit --audit-level=moderate` (when `package-lock.json` or `ci.yml` changes, or on full checks), `npm run check:i18n`, `npm run check:boundaries`, `node --test scripts/check-frontend-boundaries.test.mjs`, `npm run check:styles`, `node --test scripts/test-check-styles.mjs`, desktop tests, `scripts/dev-vr.test.mjs`, and `npm run build:frontend`, uploading `apps/desktop/dist` for Rust jobs so the frontend is built once.
- **`docs-drift`**: Runs `cargo test -p vrcs-core --locked --lib config::docs_drift_tests::` on `ubuntu-24.04` for documentation-only changes (`docs/CONFIGURATION.md`, `docs/CONTRIBUTING.md`) without triggering full cross-platform Rust builds.
- **`cargo-deny`**: Runs `EmbarkStudios/cargo-deny-action@v2` (`check advisories`) against `deny.toml` when `Cargo.lock`, `deny.toml`, or `ci.yml` changes (or on full checks); periodic advisory checks run in `security-audit.yml`.
- **`rust`**: Downloads the built frontend artifact and runs `test-check-rust.ps1`, Clippy, and tests on Windows for both CPU and Vulkan builds.
- **`linux (x86_64)`**: Runs on `ubuntu-24.04` (`glibc 2.39`), checking Rust formatting (`cargo fmt --all -- --check`), CPU/Vulkan Clippy, and workspace + Vulkan runtime tests using the built frontend artifact; runs preview package verification on pushes, `workflow_call`, or packaging changes.
- **`macos (aarch64)`**: Runs on `macos-15`, checking Clippy and workspace tests using the built frontend artifact; builds and verifies the ad-hoc preview DMG (`--release-self-test`) on pushes, `workflow_call`, or packaging changes.
- **`gate`**: Enforces that every required job succeeded. Only pushes to `main` save Rust caches.

### Preview builds (`.github/workflows/preview.yml`)

Trigger the **Preview** workflow manually from GitHub Actions on any branch and choose `platform` (`all`, `windows`, `linux`, or `macos`). Artifacts expire after 7 days and do not sign binaries with release certificates, publish releases, or enable automatic updates.

- **Windows (`VRCS-preview-windows-x64-<commit>`)**: Unsigned debug build with CPU and Vulkan support (`VRCS-preview.exe`, runtime DLLs, notices, and commit metadata). Extract the entire folder before running. Requires Windows 10/11 `x64`, WebView2 Runtime, and Microsoft Visual C++ `x64` Runtime. **Close VRCS first**, as the preview shares your existing VRCS data directory. Passes `--release-self-test` before upload.
- **Linux (`VRCS-preview-linux-x86_64-<commit>`)**: Unsigned `x86_64` preview (`glibc <= 2.39`) with ONNX runtime load verification.
- **macOS (`VRCS-preview-macos-arm64-<commit>`)**: Ad-hoc signed Apple Silicon `.dmg` (`VRCS-preview-macos-arm64.dmg`) with `Info.plist`, Mach-O `arm64`, and `--release-self-test` verification.

### Release workflow (`.github/workflows/release.yml`)

- **Same-commit CI reuse**: Release tags (`X.Y.Z`) reuse the latest `main` CI run for the exact commit only if it completed successfully with every required job passing. Partial, failed, cancelled, or missing CI records trigger a full `ci.yml` validation run before packaging starts.
- **Packaging and verification**: Builds signed Windows `x64`, Linux `x86_64` (`.deb`, `.rpm`, signed `AppImage`), and ad-hoc signed macOS `arm64` (`.dmg` plus signed `.app.tar.gz` updater archive, no Apple Secrets required) artifacts. Linux packages undergo container install checks (`scripts/verify-linux-package.sh`) on Ubuntu 24.04, Fedora, and openSUSE Tumbleweed.
- **Draft publication**: The `publish` job verifies every package, architecture, checksum, and updater signature before generating `latest.json` (covering Windows, AppImage, and `macos-aarch64-standard`) and uploading assets to a **draft** GitHub release (refusing to modify an already-published release).
- **Cache warming**: Relevant dependency/packaging pushes to `main` warm the Windows, Linux, and macOS release Rust caches when no exact cache hit exists, without signing or publishing.

### Nightly releases (`.github/workflows/nightly.yml`)

- Runs daily at **00:17 Beijing time** (`16:17 UTC`), building the last commit on `main` from the preceding Beijing calendar day when any changes landed.
- Builds and signs the Windows `x64` installer using the release signing secrets, publishes a `nightly-YYYYMMDD` pre-release, and commits its updater manifest to `nightly-updates`.
- **Ref creation permissions**: Creating a ref for an older commit may require Workflows write permission on GitHub ([docs](https://docs.github.com/en/rest/git/refs#create-a-reference)). Configure the `NIGHTLY_REF_TOKEN` Actions secret as a repository-scoped fine-grained token with **Contents** and **Workflows** write permissions (used only when creating refs).
- **Manual recovery**: Run **Nightly** via `workflow_dispatch` from `main` with a completed Beijing date (`YYYY-MM-DD`) to recover a missed or failed build or finish publishing a manifest for an existing release.

### Security audits (`.github/workflows/security-audit.yml`)

- Runs weekly every **Monday at 09:00 UTC** (`0 9 * * 1`) and on manual `workflow_dispatch`.
- Executes two jobs in parallel:
  - **`cargo-deny`**: Runs `EmbarkStudios/cargo-deny-action` (`check advisories`) against `deny.toml`.
  - **`npm-audit`**: Runs `npm ci` followed by `npm audit --audit-level=moderate`.

### Dependency updates (`.github/dependabot.yml`)

- Runs weekly every **Monday at 09:00 UTC** with `open-pull-requests-limit: 5` per ecosystem, grouping minor and patch updates for `cargo`, `npm`, and `github-actions`.
- Ignores `windows-core` major and minor updates so Cargo stays on `0.62.x` for compatibility with `webview2-com` (`=0.39.1`, via Tauri/Wry).
