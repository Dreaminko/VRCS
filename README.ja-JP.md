<p align="center">
    <img src="apps/desktop/public/logos/VRCS_Logo.svg" width="50%" alt="VRCS ロゴ" />
</p>

<p align="center">
    VRCS は VRChat 向けの字幕・翻訳・言語学習・AI ツールです。
</p>

<p align="center">
    <a href="https://github.com/Dreaminko/VRCS/releases/latest"><img src="https://img.shields.io/github/v/release/Dreaminko/VRCS" alt="GitHub Release" /></a>
    <a href="LICENSE"><img src="https://img.shields.io/github/license/Dreaminko/VRCS" alt="GitHub License" /></a>
    <a href="https://github.com/Dreaminko/VRCS/stargazers"><img src="https://img.shields.io/github/stars/Dreaminko/VRCS?style=flat" alt="GitHub Repo stars" /></a>
</p>

<p align="center">
    <a href="README.md">English</a> | <a href="README.zh-CN.md">简体中文</a> | <a href="README.zh-Hant.md">繁體中文</a> | <strong>日本語</strong>
</p>

<p align="center">
    <a href="https://github.com/Dreaminko/VRCS/releases/latest">ダウンロード</a> · <a href="https://github.com/Dreaminko/VRCS/issues">問題を報告</a> · <a href="docs/CONTRIBUTING.md">コントリビュート</a> · <a href="https://discord.gg/aCDnfX7paC">Discord</a> · <a href="https://qm.qq.com/q/i9kOOxFn44">QQ グループ</a>
</p>

![VRCS デスクトップ字幕画面](./screenshots/01.png)

## インストール

- **Windows（`x64`）**：[GitHub Releases](https://github.com/Dreaminko/VRCS/releases) から `VRCS-<version>-windows-x64.exe` をダウンロードします。Windows 10 / 11 と [Microsoft Visual C++ v14 Redistributable（x64）](https://aka.ms/vs/17/release/vc_redist.x64.exe) が必要です。
- **Linux（`x86_64`）**：[GitHub Releases](https://github.com/Dreaminko/VRCS/releases) から `.deb`、`.rpm`、または `AppImage` を入手するか、AUR から [`vrcs-bin`](https://aur.archlinux.org/packages/vrcs-bin)（`yay -S vrcs-bin` / `paru -S vrcs-bin`）をインストールします。PipeWire と Secret Service、GPU アクセラレーションにはシステムの Vulkan ローダーとドライバーが必要です。
- **macOS（`Apple Silicon / arm64`、macOS 14.2+）**：[GitHub Releases](https://github.com/Dreaminko/VRCS/releases) から `VRCS-<version>-macos-arm64.dmg` をダウンロードします。[Obelisk FX](https://github.com/SpecialOperations/Obelisk) との連携（VRChat プロセス音声・ログ追跡・OSC・フルスクリーン重畳字幕）に対応しています。このビルドは **ad-hoc 署名**（Apple Developer ID による公証なし）のため、まず `VRCS.app` を `/Applications` にドラッグして移動し（DMG から直接起動しないでください）、初回起動前にターミナルで `xattr -cr /Applications/VRCS.app` を実行するか、初回ブロック後に「システム設定 → プライバシーとセキュリティ → このまま開く」を選択してください。上書き更新後は、キーチェーンやプライバシー権限（マイク・画面収録とシステムオーディオ録音・ローカルネットワーク）の再承認を求められる場合があります。
- **アップデート**：Windows、Linux AppImage、および macOS の `/Applications/VRCS.app` インストールは署名済みアプリ内アップデートに対応しています（設定から有効にできる Nightly 版は Windows のみ対応）。`.deb`、`.rpm`、AUR（`vrcs-bin`）はパッケージマネージャーから更新し、macOS の DMG や読み取り専用インストールは手動で更新してください。

## 主な機能

### リアルタイム字幕・翻訳

- **2 系統のリアルタイム字幕**：システム音声または VRChat プロセス音声とマイク音声を同時に取り込み、個別制御、フローティング字幕ウィンドウ（Windows・macOS ではクリックスルーロック対応）、ローカル履歴に対応します。
- **ローカル・クラウド音声認識**：ローカル Qwen3 ASR（CPU / Vulkan / Apple Silicon Metal）、Ollama、およびクラウド各社（Qwen3 ASR、Fun-ASR、OpenAI Realtime、Gemini、Groq、OpenRouter、Xiaomi MiMo、OpenAI 互換エンドポイント）に対応し、発話区間・ターン検出を備えています。
- **多言語翻訳と音声直接翻訳**：音声ごとに最大 3 言語へ翻訳でき、オフラインのローカル PLaMo、カスタムローカル GGUF モデル（`llama.cpp` 経由、PLaMo 3・TranslateGemma・Index-Translate・HY-MT などの翻訳専用プロトコルに対応）、内蔵の API キー不要クラウド翻訳 Index-Translate、DeepL、Microsoft Translator、OpenAI、Gemini、Alibaba Cloud、DeepSeek、Ollama、LM Studio、OpenAI 互換 API に対応。Qwen・Gemini・OpenAI Realtime によるライブ音声直接翻訳も利用できます。
- **コンテキストと用語管理**：カスタムプロンプト、ローカル／購読用語集、ルームや字幕のコンテキスト（[VRCX-0](https://vrcx-0.dev/) 連携に対応）、言語プリセットによる一括切り替えに対応します。

### VR Overlay・視覚 AI

- **VR Overlay**：SteamVR（OpenXR & OpenVR）上でヘッドセットや手首に多言語字幕（オフラインの日本語ルビ／ふりがな表示に対応）を表示し、VR レイアウト編集モードで配置を調整できるほか、VR ダッシュボードから表示・言語・Chatbox 設定を直接操作できます。
- **VRChat OSC Chatbox・UniText**：マイク字幕や訳文を Chatbox へ送信（クイック入力、翻訳プレビュー、ミュート同期、サードパーティ OSC リレー対応）したり、アバターの [UniText](https://github.com/Dreaminko/UniText) プロップに表示したりできます。
- **OCR 翻訳**：デスクトップや VR で範囲選択した文字をローカル PP-OCRv6 またはマルチモーダル視覚モデルで認識・翻訳し、ウィンドウ・手首・VR 内の原文位置に表示します。
- **画像質問応答**：デスクトップや VR で選択した画像領域について文字または音声で質問できます。*（VR OCR と VR 画像質問応答は現在 Windows のみ対応しています。）*

### 語学学習ワークフロー

- **オフライン日本語ルビ（ふりがな）表示**：ローカル管理の Sudachi 辞書を使用し、デスクトップ字幕、VR ヘッドセット／手首パネル、LAN セカンダリディスプレイ、Anki カード上に日本語の読み（ひらがな・カタカナ・ヘボン式ローマ字）をオフラインで表示します。
- **Yomitan 辞書・逐語解説・AI に質問**：Yomitan 辞書を取り込み、字幕から直接の辞書引きやインライン逐語解説・文型分析、マルチターンの「AI に質問」や会話レビューを行えます。
- **Anki カード作成**：カードテンプレートや解析ブロックをカスタマイズし、単語・文型・逐語解説・インタラクティブな穴埋めカード（日本語ルビ／ふりがな付き出力に対応）を作成して AnkiConnect 経由で直接 Anki へ送信できます。
- **会話履歴管理**：過去の会話をローカルで検索でき、必要に応じて AI 要約タイトルを生成できます。

### オートメーション・グローバル検索 AI

- **オートメーションワークスペースと VR リストメニュー固定**：ショートカット風のトリガー・条件・アクションブロックで自動化ワークフローを作成でき、AI 作成支援、クロスプラットフォームのネイティブシステム通知、VR リストメニューへのピン留めに対応しています。
- **グローバル検索 AI**：グローバル検索から自然言語の AI コマンドやマルチターン対話を直接実行し、状態確認、画面遷移、安全な設定変更を行えます。

### MCP サーバー

- **内蔵 MCP サーバー**：Streamable HTTP/SSE または `--mcp-stdio` で外部 AI クライアントを接続し、ルーム状況・字幕・辞書／翻訳ツールへのアクセス、MCP のオートメーションツール・リソース・プロンプトによるルール管理とドライラン、権限範囲内の設定更新を行えます。

### LAN 推論共有

- **内蔵 LAN 推論サーバー**：ローカル音声認識（Qwen3 ASR）、ローカル翻訳（PLaMo）、カスタムローカル GGUF モデルを TLS 証明書ピン留め HTTPS 経由で同一ネットワーク上の他の VRCS 端末と共有できます。mDNS による自動端末検出、6 桁 PIN によるクイックペアリング、リアルタイムの処理中リクエスト状況表示に対応しています。

### LAN セカンダリディスプレイ

- **内蔵 LAN セカンダリディスプレイサーバー**：同一 LAN 上のスマートフォン、タブレット、または別ブラウザーから多言語字幕（オフラインの日本語ルビ／ふりがな表示に対応）のリアルタイム閲覧、VRChat Chatbox メッセージの作成・送信、翻訳言語のクイック切り替えを行えます。QR コードまたは 6 桁 PIN による認証に対応しています。

### 実験的な VRChat ネットワークキャプチャ

- **プレイヤー別独立音声トラック**：プレイヤーごとに音声認識・翻訳を行い、処理対象の絞り込み（視界内のプレイヤー優先に対応）や発話者名の表示を行えます。
- **Chatbox の受信・翻訳**：他プレイヤーの Chatbox メッセージを受信して翻訳します。相手の音声とマイクを無効にしたテキスト専用モードにも対応し、受信内容が OSC で送り返されることはありません。

<details>
<summary>実験的ネットワークキャプチャの動作要件と注意事項</summary>

- 上記 2 機能は実験的な **VRChat ネットワークキャプチャ** バックエンドを共有しています。
- **Windows**：管理者権限での実行、ページファイルのあるドライブの選択、Windows メモリ圧縮の無効化（設定後に再起動が必要）が求められます。プロセスモードのゲームブースター環境では、任意の**拡張キャプチャモード**を有効にすることで、インストール済みの Npcap（`wpcap.dll`）を Windows の `System32`（`<System32>\Npcap\wpcap.dll` または `<System32>\wpcap.dll`）からのみ厳密な読み取り専用モードで動的に読み込みます。
- **Linux（`x86_64`）**：システムパッケージ（`.deb`、`.rpm`、AUR `vrcs-bin` など、`/usr/bin/vrcs-desktop` と polkit ポリシーを含むもの）の導入、グラフィカルセッション内の polkit 認証エージェント、システム Opus（`libopus0` / `opus`）が必要です。AppImage には含まれないため、システムパッケージを使うか [CONTRIBUTING.md](docs/CONTRIBUTING.md#linux-development-initial-adaptation) を参照してください。
- **macOS（`aarch64`）**：ネットワークキャプチャの開始時に `/usr/bin/osascript` 経由で管理者認証プロンプトが表示され、セッションスコープの特権ヘルパーが起動されます。
- 有効化する前に、アプリ内の利用規約・プライバシー・アカウントリスクに関する案内をご確認ください。

</details>

## プライバシー

VRCS は元の音声を保存しません。字幕履歴、学習項目、辞書、設定はデフォルトでローカルに保存され、ローカル音声認識・ローカル LLM／翻訳・ローカル OCR・オフライン日本語ルビ（ふりがな）処理は端末内で完結します。

<details>
<summary>クラウドサービスとデータ取り扱いの詳細</summary>

VRCS は元の音声を保存しません。字幕履歴、学習項目、辞書、設定はデフォルトでローカルに保存されます。ローカル Qwen ASR、ローカル PLaMo およびカスタムローカル GGUF モデル、ローカル OCR、ローカル Sudachi 辞書によるオフライン日本語ルビ処理は音声・テキスト・画像を端末内で処理します。クラウド音声認識は音声区間を選択したプロバイダーに送信します。

クラウド翻訳、学習分析、「AI に質問」では、関連テキスト、明示的に選択したコンテキスト、および送信した質問が設定済みのサービスへ送信されます。ローカル認識後のテキストが外部に送信されるかどうかは、選択した翻訳・AI サービスに依存します（ローカル PLaMo またはカスタムローカル GGUF モデルを選んだ場合、テキストも端末内で完結します）。

会話タイトルの生成では、対象の会話の字幕原文の一部または全部を選択したモデルサービスへ送信します（利用料金が発生する場合があります）。訳文、元の音声、他の会話は送信されません。長い会話はサンプリングされ、過去の履歴を自動で一括処理することはありません。

デスクトップと VR の OCR および画像質問応答は選択範囲のみを処理します。画像質問応答は選択した画像と質問文を設定済みのモデルサービスに送信し、質問入力にクラウド音声認識を使う場合は音声も認識サービスへ送信されます。画像や質問・回答の内容はデフォルトでディスクや履歴に保存されず、音声認識と画像リクエストは個別に課金される場合があります。

</details>

## 開発

Windows 10 / 11、Linux `x86_64`、または macOS（`Apple Silicon / arm64`、macOS 14.2+）、Node.js 24+、Rustup（バージョンとコンポーネントは `rust-toolchain.toml` を参照）、`PATH` に追加した CMake、および Windows 環境では Visual Studio Build Tools の「C++ によるデスクトップ開発」ワークロード（macOS では Xcode Command Line Tools）が必要です。

リポジトリのルートで PowerShell（Windows）を開き、実行します。

```powershell
npm install
npm run dev
```

デフォルトのビルドはローカル `llama.cpp` 推論に CPU を使用します。Vulkan GPU アクセラレーション（ローカル Qwen ASR・PLaMo・カスタム GGUF モデル対応）を使う場合は `npm run dev:vulkan` を実行してください。`--features vulkan` を渡してシステムの Vulkan ローダーを使用するため、GPU SDK やシェーダーコンパイラーは不要です。ローカルのランタイム・モデル管理と GPU 選択は「設定 → API とモデル → ローカルモデル」から行います。独立したバックエンドの開発は [Core README](core/README.md) を参照してください。

Linux（`x86_64`）で開発する場合は、`bash scripts/install-linux-deps.sh` でシステム依存パッケージを導入した上で `npm ci` を実行し、`npm run dev` または `npm run dev:vulkan` で起動してください。Linux ビルドの詳細とネットワークキャプチャ開発手順は [CONTRIBUTING.md](docs/CONTRIBUTING.md#linux-development-initial-adaptation) を参照してください。

macOS（`Apple Silicon / arm64`、macOS 14.2+）で開発する場合は、Xcode Command Line Tools・Node.js 24+・Rustup・CMake を用意した上で `npm ci` と `npm run dev` を実行します（ローカル `llama.cpp` は Metal を自動使用）。ad-hoc プレビュー DMG は `node scripts/build-macos-release.mjs --preview` でビルドできます。詳細は [CONTRIBUTING.md](docs/CONTRIBUTING.md#macos-development) を参照してください。

変更に応じたチェックを実行します。

```powershell
npm run check:i18n
npm run check:boundaries
npm run check:styles
npm --workspace apps/desktop test
npm run build:frontend
.\scripts\check-rust.ps1
```

Rust スクリプトは Windows 上でワークスペース内の全 crate に対してフォーマット確認、Clippy、テストを実行します。Vulkan 関連の変更には `-Vulkan` を付けてください。macOS では `cargo clippy --workspace --all-targets --locked -- -D warnings` と `cargo test --workspace --locked` を実行します（Linux・macOS の詳細は [CONTRIBUTING.md](docs/CONTRIBUTING.md#running-checks-and-tests) を参照してください）。

CPU と Vulkan の両方に対応した Windows インストーラーをビルドします。

```powershell
npm run build
```

`config.json`・環境変数・CLI モードについては [CONFIGURATION.md](docs/CONFIGURATION.md)、コントリビュートの詳細は [CONTRIBUTING.md](docs/CONTRIBUTING.md)、UI の翻訳については [LOCALIZATION.md](docs/LOCALIZATION.md) を参照してください。

## ライセンス

[GNU Affero General Public License v3.0](LICENSE)（`AGPL-3.0-only`）。サードパーティのライセンスは [THIRD_PARTY_NOTICES.md](docs/THIRD_PARTY_NOTICES.md) を参照してください。
