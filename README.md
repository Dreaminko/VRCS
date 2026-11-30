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
- **Updates**: Windows and AppImage support in-app updates, with optional Nightly builds available in Settings. `.deb`, `.rpm`, and AUR (`vrcs-bin`) update through your package manager.

## Features

### Real-time Subtitles & Translation

- **Dual-stream subtitles**: Capture system or VRChat process audio alongside your microphone with independent controls, a compact overlay, and local session history.
- **Local & cloud speech recognition**: Run local Qwen3 ASR (CPU or Vulkan) or cloud providers (Qwen3 ASR, Fun-ASR, OpenAI Realtime, Gemini, Groq, OpenRouter, Xiaomi MiMo) with built-in voice activity and turn detection.
- **Flexible & live translation**: Translate each stream into up to three languages using offline local PLaMo, DeepL, Microsoft Translator, OpenAI, Gemini, Alibaba Cloud, DeepSeek, Ollama, LM Studio, or OpenAI-compatible APIs—or use direct live audio translation via Qwen, Gemini, or OpenAI Realtime.
- **Context & terminology**: Improve accuracy with custom prompts, local or subscribed glossaries, room and subtitle context (with optional [VRCX-0](https://vrcx-0.dev/) integration), and one-click language presets.

### VR Immersion & Visual AI

- **VR overlay**: View multilingual subtitles in your headset or on your wrist via SteamVR (OpenXR & OpenVR), and adjust layout, languages, and Chatbox settings directly from the VR dashboard.
- **VRChat OSC Chatbox & UniText**: Send mic captions and translations to the Chatbox (with quick input, translation preview, mute sync, and third-party OSC relay), or display captions on an avatar-mounted [UniText](https://github.com/Dreaminko/UniText) prop.
- **Local OCR translation**: Select text on desktop or in VR using local PP-OCRv6 and view translations in a window, on your wrist, or overlaid on the source text in VR.
- **Visual Q&A**: Ask questions about selected desktop or VR regions by typing or voice. *(VR OCR and Visual Q&A are currently Windows-only.)*

### Language Learning Workflow

- **Yomitan & Ask AI**: Import Yomitan dictionaries to look up words or Ask AI directly from subtitles for definitions, sentence patterns, and session reviews.
- **Anki export**: Edit vocabulary, sentence-pattern, or cloze cards and export them straight to Anki via AnkiConnect.
- **Conversation history**: Search past sessions locally and optionally generate AI summary titles.

### Experimental VRChat Network Capture

- **Per-player independent tracks**: Recognize and translate each player separately, filter who to process (with optional view-priority), and display speaker names on desktop and in VR.
- **Receive & translate Chatbox**: Capture and translate incoming Chatbox messages—supports text-only mode without ASR or VAD, and never echoes received messages back via OSC.

<details>
<summary>System requirements & notices for experimental network capture</summary>

- Both features share the experimental **VRChat network capture** backend.
- **Windows**: Requires administrator privileges, selecting the active pagefile drive, and disabling Windows Memory Compression (requires a PC restart).
- **Linux (`x86_64`)**: Requires a system package installation (`.deb`, `.rpm`, or AUR `vrcs-bin`, which provides `/usr/bin/vrcs-desktop` and its polkit policy), a running polkit authentication agent in your graphical session, and system Opus (`libopus0` / `opus`) for per-player audio. AppImage does not include the system binary or polkit policy; use a system package or follow [CONTRIBUTING.md](docs/CONTRIBUTING.md#linux-development-initial-adaptation).
- Please review the in-app terms, privacy, and account-risk notice before enabling.

</details>

## Privacy

VRCS never saves raw audio; subtitle history, learning items, dictionaries, and settings stay local by default, and local ASR, translation, and OCR run fully on your device.

<details>
<summary>Details on cloud services & data handling</summary>

VRCS does not save raw audio. Subtitle history, learning items, dictionaries, and settings are stored locally by default. Local Qwen ASR, local PLaMo translation, and local OCR process audio, text, and images on your device; cloud speech recognition sends speech segments to the selected provider.

Cloud translation, learning analysis, and Ask AI send relevant text, explicitly selected context, and submitted questions to the configured service. Whether locally recognized text stays on-device or leaves your machine depends on the translation and AI services you choose (if you use local PLaMo for translation, translated text also stays on your device).

Conversation title generation sends part or all of a conversation's original transcript to the selected model service (provider charges may apply). Translations, raw audio, and other conversations are excluded; long transcripts are sampled, and existing history is never batch-processed automatically.

Desktop OCR and visual Q&A process only the selected region. Visual Q&A sends the captured image and question text to the configured model service (and sends spoken audio to cloud ASR if cloud speech recognition is used). Images and Q&A exchanges are not saved to disk or history by default, and speech recognition and image requests may incur separate charges.

</details>

## Development

Requirements: Windows 10 or 11 (or Linux `x86_64`), Node.js 24+, Rustup with the toolchain and components in `rust-toolchain.toml`, and CMake on `PATH` (plus Visual Studio Build Tools with **Desktop development with C++** on Windows).

Run from the repository root in PowerShell (Windows):

```powershell
npm install
npm run dev
```

The default build uses CPU for local Qwen ASR. Use `npm run dev:vulkan` for Vulkan acceleration; the loader is prepared automatically with no GPU SDK or shader compiler required. Download local runtimes and models inside **Settings › API and models › Local models**. For standalone backend development, see [Core README](core/README.md).

On Linux (`x86_64`), install system build dependencies with `bash scripts/install-linux-deps.sh`, run `npm ci`, and start with `npm run dev` or `npm run dev:vulkan`. See [CONTRIBUTING.md](docs/CONTRIBUTING.md#linux-development-initial-adaptation) for Linux build prerequisites and network-capture development details.

Run the checks relevant to your changes:

```powershell
npm run check:i18n
npm --workspace apps/desktop test
npm run build:frontend
.\scripts\check-rust.ps1
```

The Rust script runs formatting, Clippy, and tests across all workspace crates; add `-Vulkan` for Vulkan-related changes.

Build the Windows installer with CPU and Vulkan support:

```powershell
npm run build
```

See [CONTRIBUTING.md](docs/CONTRIBUTING.md) for contribution guidelines and [LOCALIZATION.md](docs/LOCALIZATION.md) for interface translations.

## License

[GNU Affero General Public License v3.0](LICENSE) (`AGPL-3.0-only`). Third-party licenses are listed in [THIRD_PARTY_NOTICES.md](docs/THIRD_PARTY_NOTICES.md).
