<p align="center">
    <img src="apps/desktop/public/logos/VRCS_Logo.svg" width="50%" alt="VRCS 標誌" />
</p>

<p align="center">
    VRCS 是專為 VRChat 打造的字幕、翻譯、語言學習與 AI 工具。
</p>

<p align="center">
    <a href="https://github.com/Dreaminko/VRCS/releases/latest"><img src="https://img.shields.io/github/v/release/Dreaminko/VRCS" alt="GitHub Release" /></a>
    <a href="LICENSE"><img src="https://img.shields.io/github/license/Dreaminko/VRCS" alt="GitHub License" /></a>
    <a href="https://github.com/Dreaminko/VRCS/stargazers"><img src="https://img.shields.io/github/stars/Dreaminko/VRCS?style=flat" alt="GitHub Repo stars" /></a>
</p>

<p align="center">
    <a href="README.md">English</a> | <a href="README.zh-CN.md">简体中文</a> | <strong>繁體中文</strong> | <a href="README.ja-JP.md">日本語</a>
</p>

<p align="center">
    <a href="https://github.com/Dreaminko/VRCS/releases/latest">下載</a> · <a href="https://github.com/Dreaminko/VRCS/issues">回報問題</a> · <a href="docs/CONTRIBUTING.md">參與貢獻</a> · <a href="https://discord.gg/aCDnfX7paC">Discord</a> · <a href="https://qm.qq.com/q/i9kOOxFn44">QQ 群組</a>
</p>

![VRCS 桌面字幕介面](./screenshots/01.png)

## 安裝

- **Windows（`x64`）**：從 [GitHub Releases](https://github.com/Dreaminko/VRCS/releases) 下載 `VRCS-<version>-windows-x64.exe`。需要 Windows 10 / 11 與 [Microsoft Visual C++ v14 Redistributable（x64）](https://aka.ms/vs/17/release/vc_redist.x64.exe)。
- **Linux（`x86_64`）**：從 [GitHub Releases](https://github.com/Dreaminko/VRCS/releases) 下載 `.deb`、`.rpm` 或 `AppImage`，或透過 AUR 安裝 [`vrcs-bin`](https://aur.archlinux.org/packages/vrcs-bin)（`yay -S vrcs-bin` / `paru -S vrcs-bin`）。相依於 PipeWire 與 Secret Service；啟用 GPU 加速需系統具備 Vulkan 載入器與顯示卡驅動程式。
- **macOS（`Apple Silicon / arm64`，macOS 14.2+）**：從 [GitHub Releases](https://github.com/Dreaminko/VRCS/releases) 下載 `VRCS-<version>-macos-arm64.dmg`。支援與 [Obelisk FX](https://github.com/SpecialOperations/Obelisk) 聯動的 VRChat 程序音訊、記錄檔追蹤、OSC 與原生全螢幕懸浮字幕。目前版本採用 **ad-hoc 簽章**（無 Apple Developer ID 公證）：請先將 `VRCS.app` 拖入 `/Applications`（勿直接於 DMG 內執行），首次執行前在終端機執行 `xattr -cr /Applications/VRCS.app`，或在首次被攔截後前往「系統設定 → 隱私權與安全性」點擊「仍要打開」。覆蓋升級後，macOS 可能會要求重新確認一次鑰匙圈（Keychain）與隱私權限（麥克風、螢幕與系統音訊錄製、區域網路）。
- **軟體更新**：Windows、Linux AppImage 與 macOS `/Applications/VRCS.app` 安裝均支援簽章應用程式內更新；設定中可選的 Nightly 測試版僅支援 Windows。`.deb`、`.rpm` 與 AUR（`vrcs-bin`）請透過套件管理員更新，macOS DMG 或唯讀安裝請手動更新。

## 主要功能

### 即時字幕與翻譯

- **雙串流即時字幕**：同時擷取系統或 VRChat 程序音訊與麥克風，支援獨立音源控制、懸浮字幕視窗（Windows 與 macOS 下支援滑鼠穿透鎖定）與本機對話記錄。
- **本機與雲端語音辨識**：支援本機 Qwen3 ASR（CPU / Vulkan / Apple Silicon Metal）、Ollama，以及雲端 Qwen3 ASR、Fun-ASR、OpenAI Realtime、Gemini、Groq、OpenRouter、Xiaomi MiMo 與 OpenAI 相容 API，內建人聲偵測與智慧斷句。
- **多語與即時直譯**：每路音源最多可譯為三種語言，支援離線本機 PLaMo、自訂本機 GGUF 模型（透過 `llama.cpp`，支援 PLaMo 3、TranslateGemma、Index-Translate、HY-MT 等專用翻譯協定）、內建免金鑰雲端 Index-Translate、DeepL、Microsoft Translator、OpenAI、Gemini、阿里雲、DeepSeek、Ollama、LM Studio 及 OpenAI 相容 API；另支援 Qwen、Gemini、OpenAI Realtime 即時音訊直譯。
- **上下文與術語管理**：支援自訂提示詞、本機與訂閱術語表、房間及字幕上下文（可串接 [VRCX-0](https://vrcx-0.dev/) 取得世界與成員資訊），以及一鍵切換語言預設。

### VR 沉浸與視覺 AI

- **VR Overlay**：透過 SteamVR（OpenXR & OpenVR）在頭戴裝置或手腕面板查看多語言字幕（可選顯示離線日語假名注音 / Ruby），可在 VR 版面編輯模式中直接調整面板位置與大小，並在 VR 儀表板設定顯示、語言與 Chatbox 選項。
- **VRChat OSC Chatbox 與 UniText**：將麥克風字幕與譯文傳送至 Chatbox（支援快速輸入、翻譯預覽、靜音同步與第三方 OSC 接管），或輸出至 Avatar 上的 [UniText](https://github.com/Dreaminko/UniText) 道具。
- **OCR 翻譯**：在桌面或 VR 框選文字，使用本機 PP-OCRv6 或多模態視覺模型辨識翻譯，並顯示於視窗、手腕或 VR 原文位置。
- **視覺問答**：針對桌面或 VR 框選畫面打字或語音提問。*（VR OCR 與 VR 視覺問答目前僅支援 Windows。）*

### 語言學習工作流程

- **離線日語假名注音（Ruby）**：使用本機託管的 Sudachi 辭典，在桌面字幕、VR 頭戴裝置與手腕面板、區域網路副螢幕以及 Anki 卡片中離線顯示日語注音（支援平假名、片假名或平文式羅馬音）。
- **Yomitan 查詞、逐詞拆解與「問 AI」**：匯入 Yomitan 辭典，在字幕中直接查詞、觸發內嵌逐詞拆解與句型分析，或「問 AI」進行多輪追問與對話回顧。
- **Anki 製卡匯出**：自訂卡片範本與解析區塊，製作詞彙、句型、逐詞拆解或填空卡片（可選附帶日語假名注音），透過 AnkiConnect 直接傳送至 Anki。
- **對話記錄管理**：本機搜尋過往字幕對話，並可依需求使用 AI 產生對話摘要標題。

### 自動化與全域搜尋 AI

- **自動化工作區與 VR 手腕選單釘選**：透過捷徑風格的觸發條件、判斷與動作積木編排自動化流程，支援 AI 輔助編排、跨平台原生系統通知，並可將常用自動化直接釘選至 VR 手腕快捷選單。
- **全域搜尋 AI**：在全域搜尋中直接下達自然語言 AI 指令與進行多輪對話，用於查詢狀態、切換頁面或安全調整應用程式設定。

### MCP 服務

- **內建 MCP 服務**：透過 Streamable HTTP/SSE 或 `--mcp-stdio` 連接外部 AI 用戶端，讀取房間上下文、字幕與辭典／翻譯工具，透過 MCP 自動化工具、資源與提示詞管理與模擬執行規則，或依權限修改應用程式設定。

### 區域網路推論共享

- **內建區域網路推論服務**：透過 TLS 憑證釘選（TLS-pinned）HTTPS 將本機語音辨識（Qwen3 ASR）、本機翻譯（PLaMo）與自訂本機 GGUF 模型共享給同一區域網路內的其他 VRCS 裝置，支援 mDNS 自動探索裝置、6 位數 PIN 碼快速配對以及即時進行中請求狀態顯示。

### 區域網路副螢幕

- **內建區域網路副螢幕服務**：透過手機、平板或同一區域網路內的其他瀏覽器即時查看多語言字幕（可選顯示離線日語假名注音 / Ruby）、撰寫並傳送 VRChat Chatbox 訊息以及快速切換翻譯語言，支援 QR Code 或 6 位數存取碼驗證。

### 實驗性 VRChat 網路擷取

- **分玩家獨立音軌**：為每位玩家個別辨識與翻譯，支援篩選處理對象（可選優先處理視野內玩家），並在桌面與 VR 字幕中顯示發話者名稱。
- **接收並翻譯 Chatbox**：擷取並翻譯其他玩家的 Chatbox 訊息，支援停用音訊與麥克風進入純文字模式，且不會透過 OSC 回傳。

<details>
<summary>實驗性網路擷取的系統需求與注意事項</summary>

- 上述兩項功能共用實驗性的 **VRChat 網路擷取** 後端。
- **Windows**：須以系統管理員身分執行 VRCS、選擇實際分頁檔案所在磁碟機，並關閉系統記憶體壓縮（變更後須重新啟動電腦）。針對程序模式遊戲加速器，可選用**增強擷取模式**，在已安裝 Npcap 時僅從 Windows `System32` 目錄（`<System32>\Npcap\wpcap.dll` 或 `<System32>\wpcap.dll`）動態載入嚴格唯讀的 `wpcap.dll`。
- **Linux（`x86_64`）**：須透過系統套件安裝（`.deb`、`.rpm` 或 AUR `vrcs-bin`，提供 `/usr/bin/vrcs-desktop` 與 polkit 原則），確保圖形工作階段中正執行 polkit 認證代理，並安裝系統 Opus 函式庫（`libopus0` / `opus`）。AppImage 不包含系統二進位檔與原則檔案，請改用系統套件或參考 [CONTRIBUTING.md](docs/CONTRIBUTING.md#linux-development-initial-adaptation) 手動設定。
- **macOS（`aarch64`）**：啟動網路擷取時會透過 `/usr/bin/osascript` 顯示系統管理員授權提示，以啟動工作階段層級的特權助手。
- 啟用前請先閱讀應用程式內的服務條款、隱私與帳號風險說明。

</details>

## 隱私

VRCS 不會儲存原始音訊；字幕記錄、學習項目、辭典與設定預設皆儲存在本機，本機語音辨識、本機大型語言模型／翻譯、本機 OCR 與離線日語假名注音（Ruby）均於裝置端完成。

<details>
<summary>雲端服務與資料處理詳情</summary>

VRCS 不會儲存原始音訊，字幕記錄、學習項目、辭典與設定預設皆儲存在本機。本機 Qwen ASR、本機 PLaMo 與自訂本機 GGUF 模型、本機 OCR 以及離線日語假名注音（基於本機 Sudachi 辭典）均於裝置端處理語音、文字與影像；雲端語音辨識則會將語音片段傳送給所選供應商。

雲端翻譯、學習分析與「問 AI」會將相關文字、明確選取的上下文及提交的問題傳送至設定的服務。本機辨識後的文字是否上傳雲端，取決於你選用的翻譯與 AI 服務（若採用本機 PLaMo 或自訂本機 GGUF 模型，文字同樣保留於本機）。

對話標題產生會將該對話的部分或全部字幕原文傳送至所選模型服務（可能產生費用），不會傳送譯文、原始音訊或其他對話；長對話會進行取樣，也不會自動批次為舊歷史產生標題。

桌面與 VR 下的 OCR 及視覺問答僅處理所框選的區域。視覺問答會將選區圖片與問題文字傳送至設定的模型服務；若以雲端語音辨識提問，語音也會傳送至語音辨識服務。圖片與問答預設不會儲存至磁碟或問答記錄，語音辨識與圖片請求可能分別計費。

</details>

## 開發

開發環境需要 Windows 10 / 11、Linux `x86_64` 或 macOS（`Apple Silicon / arm64`，macOS 14.2+）、Node.js 24+、Rustup（版本與元件見 `rust-toolchain.toml`）、已加入 `PATH` 的 CMake，以及 Windows 下的 Visual Studio Build Tools（「使用 C++ 的桌面開發」工作負載）或 macOS 下的 Xcode Command Line Tools。

在儲存庫根目錄的 PowerShell（Windows）中執行：

```powershell
npm install
npm run dev
```

預設建置以 CPU 執行本機 `llama.cpp` 推論；如需 Vulkan GPU 加速（支援本機 Qwen ASR、PLaMo 與自訂 GGUF 模型）可使用 `npm run dev:vulkan`，它會傳入 `--features vulkan` 並使用系統 Vulkan 載入器，不需安裝 GPU SDK 或著色器編譯器。本機執行階段、模型下載與 GPU 選擇可於「設定 → API 與模型 → 本機模型」管理。獨立後端開發請見 [Core README](core/README.md)。

在 Linux（`x86_64`）上開發時，可先執行 `bash scripts/install-linux-deps.sh` 安裝系統相依套件，再執行 `npm ci` 與 `npm run dev`（或 `npm run dev:vulkan`）。完整的 Linux 建置條件及網路擷取開發說明請見 [CONTRIBUTING.md](docs/CONTRIBUTING.md#linux-development-initial-adaptation)。

在 macOS（`Apple Silicon / arm64`，macOS 14.2+）上開發時，安裝 Xcode Command Line Tools、Node.js 24+、Rustup 與 CMake 後，執行 `npm ci` 與 `npm run dev`（本機 `llama.cpp` 預設啟用 Metal 加速）；建置 ad-hoc 預覽 DMG 可執行 `node scripts/build-macos-release.mjs --preview`。詳情請見 [CONTRIBUTING.md](docs/CONTRIBUTING.md#macos-development)。

依變更範圍執行檢查：

```powershell
npm run check:i18n
npm run check:boundaries
npm run check:styles
npm --workspace apps/desktop test
npm run build:frontend
.\scripts\check-rust.ps1
```

Rust 指令碼會在 Windows 上對工作區所有 crate 執行格式檢查、Clippy 與測試；涉及 Vulkan 變更時請加上 `-Vulkan`。在 macOS 上請執行 `cargo clippy --workspace --all-targets --locked -- -D warnings` 與 `cargo test --workspace --locked`（Linux 與 macOS 完整命令請見 [CONTRIBUTING.md](docs/CONTRIBUTING.md#running-checks-and-tests)）。

建置同時支援 CPU 與 Vulkan 的 Windows 安裝程式：

```powershell
npm run build
```

設定說明（`config.json`、環境變數與 CLI 模式）見 [CONFIGURATION.md](docs/CONFIGURATION.md)，貢獻指南見 [CONTRIBUTING.md](docs/CONTRIBUTING.md)，介面翻譯指南見 [LOCALIZATION.md](docs/LOCALIZATION.md)。

## 授權

[GNU Affero General Public License v3.0](LICENSE)（`AGPL-3.0-only`）。第三方授權見 [THIRD_PARTY_NOTICES.md](docs/THIRD_PARTY_NOTICES.md)。
