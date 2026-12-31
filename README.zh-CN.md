<p align="center">
    <img src="apps/desktop/public/logos/VRCS_Logo.svg" width="50%" alt="VRCS 标志" />
</p>

<p align="center">
    VRCS 是面向 VRChat 的字幕、翻译、语言学习与 AI 工具。
</p>

<p align="center">
    <a href="https://github.com/Dreaminko/VRCS/releases/latest"><img src="https://img.shields.io/github/v/release/Dreaminko/VRCS" alt="GitHub Release" /></a>
    <a href="LICENSE"><img src="https://img.shields.io/github/license/Dreaminko/VRCS" alt="GitHub License" /></a>
    <a href="https://github.com/Dreaminko/VRCS/stargazers"><img src="https://img.shields.io/github/stars/Dreaminko/VRCS?style=flat" alt="GitHub Repo stars" /></a>
</p>

<p align="center">
    <a href="README.md">English</a> | <strong>简体中文</strong> | <a href="README.zh-Hant.md">繁體中文</a> | <a href="README.ja-JP.md">日本語</a>
</p>

<p align="center">
    <a href="https://github.com/Dreaminko/VRCS/releases/latest">下载</a> · <a href="https://github.com/Dreaminko/VRCS/issues">问题反馈</a> · <a href="docs/CONTRIBUTING.md">参与贡献</a> · <a href="https://discord.gg/aCDnfX7paC">Discord</a> · <a href="https://qm.qq.com/q/i9kOOxFn44">QQ 群</a>
</p>

![VRCS 桌面字幕界面](./screenshots/01.png)

## 安装

- **Windows（`x64`）**：从 [GitHub Releases](https://github.com/Dreaminko/VRCS/releases) 下载 `VRCS-<version>-windows-x64.exe`。需要 Windows 10 / 11 与 [Microsoft Visual C++ v14 Redistributable（x64）](https://aka.ms/vs/17/release/vc_redist.x64.exe)。
- **Linux（`x86_64`）**：从 [GitHub Releases](https://github.com/Dreaminko/VRCS/releases) 下载 `.deb`、`.rpm` 或 `AppImage`，或通过 AUR 安装 [`vrcs-bin`](https://aur.archlinux.org/packages/vrcs-bin)（`yay -S vrcs-bin` / `paru -S vrcs-bin`）。依赖 PipeWire 与 Secret Service；启用 GPU 加速需系统具备 Vulkan 加载器与显卡驱动。
- **macOS（`Apple Silicon / arm64`，macOS 14.2+）**：从 [GitHub Releases](https://github.com/Dreaminko/VRCS/releases) 下载 `VRCS-<version>-macos-arm64.dmg`。支持与 [Obelisk FX](https://github.com/SpecialOperations/Obelisk) 联动的 VRChat 进程音频、日志追踪、OSC 与原生全屏悬浮字幕。当前版本采用 **ad-hoc 签名**（无 Apple Developer ID 公证）：请先将 `VRCS.app` 拖入 `/Applications`（勿直接在 DMG 内运行），首次运行前在终端执行 `xattr -cr /Applications/VRCS.app`，或在首次被拦截后前往「系统设置 → 隐私与安全性」点击「仍要打开」。覆盖升级后，macOS 可能会要求重新确认一次钥匙串（Keychain）与隐私权限（麦克风、录屏与系统录音、本地网络）。
- **软件更新**：Windows、Linux AppImage 与 macOS `/Applications/VRCS.app` 安装均支持签名应用内更新；设置中可选的 Nightly 测试版仅支持 Windows。`.deb`、`.rpm` 与 AUR（`vrcs-bin`）请通过包管理器更新，macOS DMG 或只读安装请手动更新。

## 主要功能

### 实时字幕与翻译

- **双路实时字幕**：同时采集系统或 VRChat 进程音频与麦克风，支持独立音源控制、悬浮字幕窗口（Windows 与 macOS 下支持点击穿透锁定）和本地对话历史。
- **本地与云端语音识别**：支持本地 Qwen3 ASR（CPU / Vulkan / Apple Silicon Metal）、Ollama，以及云端 Qwen3 ASR、Fun-ASR、OpenAI Realtime、Gemini、Groq、OpenRouter、Xiaomi MiMo 与 OpenAI 兼容接口，内置人声检测与智能断句。
- **多语言与实时直译**：每路音源最多可译为三种语言，支持离线本地 PLaMo、自定义本地 GGUF 模型（基于 `llama.cpp`，支持 PLaMo 3、TranslateGemma、Index-Translate、HY-MT 等专用翻译协议）、内置免密钥云端 Index-Translate、DeepL、Microsoft Translator、OpenAI、Gemini、阿里云、DeepSeek、Ollama、LM Studio 及 OpenAI 兼容接口；另支持 Qwen、Gemini、OpenAI Realtime 实时音频直译。
- **上下文与术语管理**：支持自定义提示词、本地与订阅术语表、房间及字幕上下文（可联动 [VRCX-0](https://vrcx-0.dev/) 获取世界与成员信息），以及一键切换语言预设。

### VR 沉浸与视觉 AI

- **VR Overlay**：通过 SteamVR（OpenXR & OpenVR）在头显或手腕面板查看多语言字幕（可选显示离线日语假名注音 / Ruby），可在 VR 布局编辑模式中直接调整面板位置与大小，并在 VR 仪表盘内设置显示、语言与 Chatbox 选项。
- **VRChat OSC Chatbox 与 UniText**：将麦克风字幕与译文发送至 Chatbox（支持快捷输入、翻译预览、静音同步与第三方 OSC 接管），或输出至 Avatar 上的 [UniText](https://github.com/Dreaminko/UniText) 道具。
- **OCR 翻译**：在桌面或 VR 框选文字，使用本地 PP-OCRv6 或多模态视觉模型识别翻译，并显示在窗口、手腕或 VR 原文位置。
- **视觉问答**：对桌面或 VR 框选画面打字或语音提问。*（VR OCR 与 VR 视觉问答目前仅支持 Windows。）*

### 语言学习工作流

- **离线日语假名注音（Ruby）**：使用本地托管的 Sudachi 词典，在桌面字幕、VR 头显与腕部面板、局域网副屏以及 Anki 卡片中离线显示日语注音（支持平假名、片假名或平文式罗马音）。
- **Yomitan 查词、逐词拆解与「问 AI」**：导入 Yomitan 词典，在字幕中直接查词、触发内联逐词拆解与句型解析，或「问 AI」进行多轮追问与会话回顾。
- **Anki 制卡导出**：自定义卡片模板与解析块，制作词汇、句型、逐词拆解或完形填空卡片（可选附带日语假名注音），通过 AnkiConnect 直接发送至 Anki。
- **对话历史管理**：本地搜索过往字幕对话，并可按需使用 AI 生成对话摘要标题。

### 自动化与全局搜索 AI

- **自动化工作区与 VR 腕部菜单固定**：通过快捷指令风格的触发器、条件与动作积木编排自动化流程，支持 AI 辅助编排、跨平台原生系统通知，并可将常用自动化直接固定到 VR 腕部快捷菜单。
- **全局搜索 AI**：在全局搜索中直接发起自然语言 AI 指令与多轮对话，用于查询状态、跳转页面或安全修改应用设置。

### MCP 服务

- **内置 MCP 服务**：通过 Streamable HTTP/SSE 或 `--mcp-stdio` 接入外部 AI 客户端，读取房间上下文、字幕与词典/翻译工具，调用自动化工具、资源与提示词进行规则编排与干跑测试，或按权限修改应用设置。

### 局域网推理共享

- **内置局域网推理服务**：通过 TLS 证书固定（TLS-pinned）的 HTTPS 将本机语音识别（Qwen3 ASR）、本地翻译（PLaMo）与自定义本地 GGUF 模型共享给同一局域网内的其他 VRCS 设备，支持 mDNS 自动发现设备、6 位 PIN 码快速配对以及实时活跃请求状态显示。

### 局域网副屏

- **内置局域网副屏服务**：通过手机、平板或同一局域网内的其他浏览器实时查看多语言字幕（可选显示离线日语假名注音 / Ruby）、撰写并发送 VRChat Chatbox 消息以及快捷切换翻译语言，支持二维码或 6 位访问码验证。

### 实验性 VRChat 网络采集

- **分玩家独立音轨**：为每位玩家单独识别与翻译，支持筛选处理对象（可选优先处理视野内玩家），并在桌面与 VR 字幕中显示说话人。
- **接收并翻译 Chatbox**：采集并翻译其他玩家的 Chatbox 消息，支持关闭音频与麦克风进入纯文字模式，且不会通过 OSC 回传。

<details>
<summary>实验性网络采集的系统要求与注意事项</summary>

- 以上两项功能共用实验性的 **VRChat 网络采集** 后端。
- **Windows**：需以管理员权限运行 VRCS、选择实际分页文件所在磁盘，并关闭系统内存压缩（修改后需重启电脑）。针对进程模式游戏加速器，可选启用**增强捕获模式**，在已安装 Npcap 时仅从 Windows `System32` 目录（`<System32>\Npcap\wpcap.dll` 或 `<System32>\wpcap.dll`）动态加载严格只读的 `wpcap.dll`。
- **Linux（`x86_64`）**：需通过系统包安装（`.deb`、`.rpm` 或 AUR `vrcs-bin`，提供 `/usr/bin/vrcs-desktop` 与 polkit 策略），确保图形会话中运行着 polkit 认证代理，并安装系统 Opus 库（`libopus0` / `opus`）。AppImage 不包含系统二进制与策略文件，请改用系统包或参考 [CONTRIBUTING.md](docs/CONTRIBUTING.md#linux-development-initial-adaptation) 手动配置。
- **macOS（`aarch64`）**：启动网络采集时会通过 `/usr/bin/osascript` 弹出管理员授权提示，以拉起会话级特权助手。
- 开启前请仔细阅读应用内的服务条款、隐私与账号风险提示。

</details>

## 隐私

VRCS 不会保存原始音频；字幕历史、学习项目、词典与设置默认保存在本机，本地语音识别、本地大模型／翻译、本地 OCR 与离线日语假名注音（Ruby）均在设备上完成。

<details>
<summary>云端服务与数据处理详情</summary>

VRCS 不保存原始音频，字幕历史、学习项目、词典和设置默认保存在本机。本地 Qwen ASR、本地 PLaMo 与自定义本地 GGUF 模型、本地 OCR 以及离线日语假名注音（基于本地 Sudachi 词典）均在设备上完成语音、文本和图像处理；云端语音识别会将语音片段发送给所选服务商。

云端翻译、学习分析和「问 AI」会将相关文本、明确选择的上下文及提交的问题发送给对应服务。本地识别后的文本是否会上传云端，取决于你选择的翻译和 AI 服务（若选用本地 PLaMo 或自定义本地 GGUF 模型，文本同样保留在本机）。

对话标题生成会将当前会话的部分或全部字幕原文发送给所选模型服务（可能产生费用），不发送译文、原始音频或其他会话；长会话会自动采样，也不会自动对旧历史批量生成标题。

桌面和 VR 下的 OCR 与视觉问答仅处理你框选的区域。视觉问答会将选区图片和问题文本发送给所选模型服务；若问题通过云端语音识别输入，对应的语音也会发送给语音识别服务。图片和问答默认不会写入磁盘或问答历史，语音识别与图像请求可能分别计费。

</details>

## 开发

开发环境需要 Windows 10 / 11、Linux `x86_64` 或 macOS（`Apple Silicon / arm64`，macOS 14.2+）、Node.js 24+、Rustup（版本与组件见 `rust-toolchain.toml`）、已加入 `PATH` 的 CMake，以及 Windows 下的 Visual Studio Build Tools（「使用 C++ 的桌面开发」工作负载）或 macOS 下的 Xcode Command Line Tools。

在仓库根目录的 PowerShell（Windows）中运行：

```powershell
npm install
npm run dev
```

默认构建使用 CPU 运行本地 `llama.cpp` 推理；如需 Vulkan GPU 加速（支持本地 Qwen ASR、PLaMo 与自定义 GGUF 模型），可使用 `npm run dev:vulkan`，它会传入 `--features vulkan` 并使用系统 Vulkan 加载器，无需安装 GPU SDK 或着色器编译器。本地运行组件、模型下载与 GPU 选择可在「设置 → API 与模型 → 本地模型」中管理。独立后端开发见 [Core README](core/README.md)。

在 Linux（`x86_64`）上开发时，可先运行 `bash scripts/install-linux-deps.sh` 安装系统依赖，再执行 `npm ci` 与 `npm run dev`（或 `npm run dev:vulkan`）。完整的 Linux 构建条件及网络采集开发配置说明见 [CONTRIBUTING.md](docs/CONTRIBUTING.md#linux-development-initial-adaptation)。

在 macOS（`Apple Silicon / arm64`，macOS 14.2+）上开发时，安装 Xcode Command Line Tools、Node.js 24+、Rustup 与 CMake 后，运行 `npm ci` 与 `npm run dev`（本地 `llama.cpp` 默认启用 Metal 加速）；构建 ad-hoc 预览 DMG 可运行 `node scripts/build-macos-release.mjs --preview`。详情见 [CONTRIBUTING.md](docs/CONTRIBUTING.md#macos-development)。

按改动范围运行检查：

```powershell
npm run check:i18n
npm run check:boundaries
npm run check:styles
npm --workspace apps/desktop test
npm run build:frontend
.\scripts\check-rust.ps1
```

Rust 脚本会在 Windows 上对工作区所有 crate 执行格式检查、Clippy 和测试；涉及 Vulkan 改动时请附加 `-Vulkan`。在 macOS 上请运行 `cargo clippy --workspace --all-targets --locked -- -D warnings` 与 `cargo test --workspace --locked`（Linux 与 macOS 完整命令见 [CONTRIBUTING.md](docs/CONTRIBUTING.md#running-checks-and-tests)）。

构建同时支持 CPU 与 Vulkan 的 Windows 安装包：

```powershell
npm run build
```

配置说明（`config.json`、环境变量与 CLI 模式）见 [CONFIGURATION.md](docs/CONFIGURATION.md)，贡献规范见 [CONTRIBUTING.md](docs/CONTRIBUTING.md)，界面翻译指南见 [LOCALIZATION.md](docs/LOCALIZATION.md)。

## 许可证

[GNU Affero General Public License v3.0](LICENSE)（`AGPL-3.0-only`）。第三方许可见 [THIRD_PARTY_NOTICES.md](docs/THIRD_PARTY_NOTICES.md)。
