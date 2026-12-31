<p align="center">
    <img src="apps/desktop/public/logos/VRCS_Logo.svg" width="50%" alt="VRCS logo" />
</p>

<p align="center">
    VRCS is a subtitle, translation, language learning, and AI tool for VRChat.
</p>

<p align="center">
    <a href="https://github.com/Dreaminko/VRCS/releases/latest"><img src="https://img.shields.io/github/v/release/Dreaminko/VRCS" alt="GitHub Release" /></a>
    <a href="LICENSE"><img src="https://img.shields.io/github/license/Dreaminko/VRCS" alt="GitHub License" /></a>
    <a href="https://github.com/Dreaminko/VRCS/stargazers"><img src="https://img.shields.io/github/stars/Dreaminko/VRCS?style=flat" alt="GitHub Repo stars" /></a>
</p>

<p align="center">
    <strong>English</strong> | <a href="README.zh-CN.md">简体中文</a> | <a href="README.zh-Hant.md">繁體中文</a> | <a href="README.ja-JP.md">日本語</a>
</p>

<p align="center">
    <a href="https://github.com/Dreaminko/VRCS/releases/latest">Download</a> · <a href="https://github.com/Dreaminko/VRCS/issues">Report an issue</a> · <a href="docs/CONTRIBUTING.md">Contribute</a> · <a href="https://discord.gg/aCDnfX7paC">Discord</a> · <a href="https://qm.qq.com/q/i9kOOxFn44">QQ Group</a>
</p>

![VRCS desktop subtitle interface](./screenshots/01.png)

## Installation

- **Windows (`x64`)**: Download `VRCS-<version>-windows-x64.exe` from [GitHub Releases](https://github.com/Dreaminko/VRCS/releases). Requires Windows 10 or 11 and [Microsoft Visual C++ v14 Redistributable (x64)](https://aka.ms/vs/17/release/vc_redist.x64.exe).
- **Linux (`x86_64`)**: Download `.deb`, `.rpm`, or `AppImage` from [GitHub Releases](https://github.com/Dreaminko/VRCS/releases), or install [`vrcs-bin`](https://aur.archlinux.org/packages/vrcs-bin) from the AUR (`yay -S vrcs-bin` / `paru -S vrcs-bin`). Requires PipeWire and Secret Service, plus a system Vulkan loader and GPU driver for GPU acceleration.
- **macOS (`Apple Silicon / arm64`, macOS 14.2+)**: Download `VRCS-<version>-macos-arm64.dmg` from [GitHub Releases](https://github.com/Dreaminko/VRCS/releases). Compatible with [Obelisk FX](https://github.com/SpecialOperations/Obelisk) for VRChat audio, log tracking, OSC, and fullscreen overlays. This build is **ad-hoc signed** (not notarized with an Apple Developer ID): drag `VRCS.app` into `/Applications` first (do not launch from the DMG), then authorize it once by running `xattr -cr /Applications/VRCS.app` in Terminal or opening **System Settings → Privacy & Security → Open Anyway** after the first blocked launch. After replacing an ad-hoc build during an upgrade, macOS may prompt you to re-approve Keychain and privacy permissions (Microphone, Screen & System Audio Recording, Local Network) once.
- **Updates**: Windows, Linux AppImage, and macOS `/Applications/VRCS.app` installs support signed in-app updates; optional Nightly builds in Settings are available on Windows only. `.deb`, `.rpm`, and AUR (`vrcs-bin`) update through your package manager, while macOS DMG or read-only installs update manually.

## Features

### Real-time Subtitles & Translation

- **Dual-stream subtitles**: Capture system or VRChat process audio alongside your microphone with independent controls, a floating subtitle window with click-through lock on Windows and macOS, and local session history.
- **Local & cloud speech recognition**: Run local Qwen3 ASR (CPU, Vulkan, or Metal on Apple Silicon), Ollama, or cloud providers (Qwen3 ASR, Fun-ASR, OpenAI Realtime, Gemini, Groq, OpenRouter, Xiaomi MiMo, and OpenAI-compatible endpoints) with built-in voice activity and turn detection.
- **Flexible & live translation**: Translate each stream into up to three languages using offline local PLaMo, custom local GGUF models (via `llama.cpp`, including dedicated translation protocols for PLaMo 3, TranslateGemma, Index-Translate, and HY-MT), built-in keyless Index-Translate, DeepL, Microsoft Translator, OpenAI, Gemini, Alibaba Cloud, DeepSeek, Ollama, LM Studio, or OpenAI-compatible APIs—or use direct live audio translation via Qwen, Gemini, or OpenAI Realtime.
- **Context & terminology**: Improve accuracy with custom prompts, local or subscribed glossaries, room and subtitle context (with optional [VRCX-0](https://vrcx-0.dev/) integration), and one-click language presets.

### VR Immersion & Visual AI

- **VR Overlay**: View multilingual subtitles (with optional offline Japanese Ruby / furigana annotations) in your headset or on your wrist via SteamVR (OpenXR & OpenVR), reposition overlays in VR layout edit mode, and adjust display, languages, and Chatbox settings directly from the VR dashboard.
- **VRChat OSC Chatbox & UniText**: Send mic captions and translations to the Chatbox (with quick input, translation preview, mute sync, and OSC inbound relay), or display captions on an avatar-mounted [UniText](https://github.com/Dreaminko/UniText) prop.
- **OCR translation**: Select text on desktop or in VR using local PP-OCRv6 or a multimodal vision model, and view translations in a window, on your wrist, or overlaid on the source text in VR.
- **Visual Q&A**: Ask questions about selected desktop or VR regions by typing or voice. *(VR OCR and Visual Q&A are currently Windows-only.)*

### Language Learning Workflow

- **Offline Japanese Ruby (furigana) annotations**: Render on-device phonetic readings (hiragana, katakana, or Hepburn romaji) above Japanese text across desktop subtitles, VR headset and wrist overlays, LAN secondary display, and Anki cards using a managed local Sudachi dictionary.
- **Yomitan, word breakdown & Ask AI**: Import Yomitan dictionaries to look up words, trigger inline word-for-word breakdown and sentence analysis from subtitles, or Ask AI for multi-turn explanations and session reviews.
- **Anki export**: Customize card templates and analysis blocks, create vocabulary, sentence-pattern, word-breakdown, or interactive fill-in-the-blank cards (with optional Japanese Ruby / furigana annotations), and export them straight to Anki via AnkiConnect.
- **Conversation history**: Search past sessions locally and optionally generate AI summary titles.

### Automation & Global Search AI

- **Automation workspace & wrist menu pinning**: Build Shortcuts-style automation workflows with triggers, conditions, and actions, get AI authoring assistance, send native cross-platform system notifications, and pin favorite automations directly to the VR wrist menu.
- **Global Search AI**: Run natural-language AI commands and multi-turn follow-up chat directly from Global Search to query status, navigate views, or update settings safely.

### MCP Server

- **Built-in MCP server**: Connect external AI clients over Streamable HTTP/SSE or `--mcp-stdio` to read room context, subtitles, and dictionary/translation tools, manage and dry-run automations via MCP tools, resources, and prompts, or apply permission-scoped settings updates.

### LAN Inference Sharing

- **Built-in LAN inference server**: Share local speech recognition (Qwen3 ASR), local translation (PLaMo), and custom local GGUF models with other VRCS devices on the same network over TLS-pinned HTTPS, with automatic mDNS device discovery, 6-digit PIN quick pairing, and real-time active request status.

### LAN Secondary Display

- **Built-in LAN secondary display server**: View live multilingual subtitles (with optional offline Japanese Ruby / furigana annotations), compose and send VRChat Chatbox messages, and switch translation languages from phones, tablets, or secondary browsers on your LAN with QR code or 6-digit PIN authentication.

### Experimental VRChat Network Capture

- **Per-player independent tracks**: Recognize and translate each player separately, filter who to process (with optional view-priority), and display speaker names on desktop and in VR.
- **Receive & translate Chatbox**: Capture and translate incoming Chatbox messages—supports text-only mode without ASR or VAD, and never echoes received messages back via OSC.

<details>
<summary>System requirements & notices for experimental network capture</summary>

- Both features share the experimental **VRChat network capture** backend.
- **Windows**: Requires administrator privileges, selecting the active pagefile drive, and disabling Windows Memory Compression (requires a PC restart). For process-mode game accelerators, optional **Enhanced Capture Mode** dynamically loads strictly read-only Npcap (`wpcap.dll`) exclusively from Windows `System32` (`<System32>\Npcap\wpcap.dll` or `<System32>\wpcap.dll`) when installed.
- **Linux (`x86_64`)**: Requires a system package installation (`.deb`, `.rpm`, or AUR `vrcs-bin`, which provides `/usr/bin/vrcs-desktop` and its polkit policy), a running polkit authentication agent in your graphical session, and system Opus (`libopus0` / `opus`) for per-player audio. AppImage does not include the system binary or polkit policy; use a system package or follow [CONTRIBUTING.md](docs/CONTRIBUTING.md#linux-development-initial-adaptation).
- **macOS (`aarch64`)**: Launches a session-scoped privileged helper via `/usr/bin/osascript` and prompts for administrator authentication when starting network capture.
- Please review the in-app terms, privacy, and account-risk notice before enabling.

</details>

## Privacy

VRCS never saves raw audio; subtitle history, learning items, dictionaries, and settings stay local by default, and local ASR, local LLMs/translation, local OCR, and offline Japanese Ruby (furigana) annotations run fully on your device.

<details>
<summary>Details on cloud services & data handling</summary>

VRCS does not save raw audio. Subtitle history, learning items, dictionaries, and settings are stored locally by default. Local Qwen ASR, local PLaMo and custom GGUF models, local OCR, and offline Japanese Ruby annotations (powered by a local Sudachi dictionary) process audio, text, and images on your device; cloud speech recognition sends speech segments to the selected provider.

Cloud translation, learning analysis, and Ask AI send relevant text, explicitly selected context, and submitted questions to the configured service. Whether locally recognized text stays on-device or leaves your machine depends on the translation and AI services you choose (if you use local PLaMo or a custom local GGUF model, text also stays on your device).

Conversation title generation sends part or all of a conversation's original transcript to the selected model service (provider charges may apply). Translations, raw audio, and other conversations are excluded; long transcripts are sampled, and existing history is never batch-processed automatically.

OCR and Visual Q&A on desktop or in VR process only the selected region. Visual Q&A sends the captured image and question text to the configured model service (and sends spoken audio to cloud ASR if cloud speech recognition is used). Images and Q&A exchanges are not saved to disk or history by default, and speech recognition and image requests may incur separate charges.

</details>

## Development

Requirements: Windows 10 or 11, Linux `x86_64`, or macOS (`Apple Silicon / arm64`, macOS 14.2+), Node.js 24+, Rustup with the toolchain and components in `rust-toolchain.toml`, and CMake on `PATH` (plus Visual Studio Build Tools with **Desktop development with C++** on Windows, or Xcode Command Line Tools on macOS).

Run from the repository root in PowerShell (Windows):

```powershell
npm install
npm run dev
```

The default build uses CPU for local `llama.cpp` inference. Use `npm run dev:vulkan` for Vulkan GPU acceleration (supporting local Qwen ASR, PLaMo, and custom GGUF models); it passes `--features vulkan` and uses the system Vulkan loader with no GPU SDK or shader compiler required. Download local runtimes and models, and configure GPU selection, inside **Settings → API and models → Local models**. For standalone backend development, see [Core README](core/README.md).

On Linux (`x86_64`), install system build dependencies with `bash scripts/install-linux-deps.sh`, run `npm ci`, and start with `npm run dev` or `npm run dev:vulkan`. See [CONTRIBUTING.md](docs/CONTRIBUTING.md#linux-development-initial-adaptation) for Linux build prerequisites and network-capture development details.

On macOS (`Apple Silicon / arm64`, macOS 14.2+), install Xcode Command Line Tools, Node.js 24+, Rustup, and CMake, then run `npm ci` and start with `npm run dev` (local `llama.cpp` uses Metal automatically). Build an ad-hoc preview DMG with `node scripts/build-macos-release.mjs --preview`. See [CONTRIBUTING.md](docs/CONTRIBUTING.md#macos-development) for details.

Run the checks relevant to your changes:

```powershell
npm run check:i18n
npm run check:boundaries
npm run check:styles
npm --workspace apps/desktop test
npm run build:frontend
.\scripts\check-rust.ps1
```

The Rust script runs formatting, Clippy, and tests across all workspace crates on Windows; add `-Vulkan` for Vulkan-related changes. On macOS, run `cargo clippy --workspace --all-targets --locked -- -D warnings` and `cargo test --workspace --locked` (see [CONTRIBUTING.md](docs/CONTRIBUTING.md#running-checks-and-tests) for Linux and macOS commands).

Build the Windows installer with CPU and Vulkan support:

```powershell
npm run build
```

See [CONFIGURATION.md](docs/CONFIGURATION.md) for `config.json`, environment variables, and CLI modes, [CONTRIBUTING.md](docs/CONTRIBUTING.md) for contribution guidelines, and [LOCALIZATION.md](docs/LOCALIZATION.md) for interface translations.

## License

[GNU Affero General Public License v3.0](LICENSE) (`AGPL-3.0-only`). Third-party licenses are listed in [THIRD_PARTY_NOTICES.md](docs/THIRD_PARTY_NOTICES.md).
