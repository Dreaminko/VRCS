<!--
  VRCS Release Changelog
  Use headings in the format: ## [x.y.z] - YYYY-MM-DD
  The release pipeline extracts the matching ## [x.y.z] section for latest.json and GitHub Release notes.
  In-app viewer splits bilingual `---` sections automatically, or you can wrap sections with
  optional HTML comment markers (vrcs-lang:en, vrcs-lang:zh-CN, vrcs-lang:ja-JP, vrcs-lang:common).
-->

# Changelog

## [0.7.7] - 2026-12-31

#### Features & Improvements

- **Ollama ASR**: Added Ollama speech recognition support and improved endpoint adaptation.
- **LAN secondary display**: Improved error feedback, panel locking, and unsaved draft protection.
- **Scrollbars & desktop UI**: Refined scrollbar hover and hit-target interactions, and updated disabled and busy control cursors.

#### Bug Fixes & Reliability

- **Subtitles & layout**: Fixed scroll jitter in subtitle history, rendered Ruby annotations outside word frames, and enabled scrolling for height-constrained Popconfirm dialogs.
- **Global Search & dependencies**: Preserved AI conversation state across popover closes and updated `flate2` to `1.2.0`.

---

#### 新功能与体验优化

- **Ollama 语音识别**：新增 Ollama 语音识别（ASR）支持，并改进端点适配。
- **局域网副屏**：完善错误提示、面板锁定与未保存草稿保护体验。
- **滚动条与界面交互**：优化滚动条悬停动画与点击热区，并统一禁用与忙碌状态的鼠标指针。

#### 问题修复与稳定性

- **字幕与排版**：修复历史字幕回看时的滚动抖动问题，将假名注音移出分词边框，并支持受限高度 Popconfirm 弹窗内部滚动。
- **全局搜索与依赖**：关闭弹窗后保留全局搜索 AI 对话状态，并将 `flate2` 依赖更新至 `1.2.0`。

---

#### 新機能と改善

- **Ollama 音声認識**: Ollama の音声認識（ASR）に対応し、エンドポイント適合性を改善しました。
- **LAN サブディスプレイ**: エラー通知、パネルロック、および未保存ドラフトの保護を強化しました。
- **スクロールバーと UI 操作**: スクロールバーのホバーアニメーションとクリック領域を改善し、無効・処理中コントロールのカーソル表示を統一しました。

#### 不具合修正と安定性

- **字幕とレイアウト**: 字幕履歴のスクロール時のガタつきを修正し、ルビ注釈を単語枠の外側に描画するよう調整したほか、高さ制限時の Popconfirm スクロールに対応しました。
- **グローバル検索と依存関係**: ポップオーバーを閉じても AI 会話状態を保持するようにし、`flate2` 依存関係を `1.2.0` に更新しました。

**Full Changelog / 完整变更 / 変更履歴** · [0.7.6...0.7.7](https://github.com/Dreaminko/VRCS/compare/0.7.6...0.7.7)

## [0.7.6] - 2026-12-30

#### Features & Improvements

- **LAN secondary display & network endpoints**: Rebuilt the LAN secondary display with improved localization and responsive styling, refined pairing QR display, and allowed LAN/private-network HTTP API endpoints with Bearer authentication.
- **Desktop UI & floating layers**: Upgraded popovers, dropdown menus, and hover cards for smoother positioning and dismissal, and unified server port settings controls.

#### Bug Fixes & Reliability

- **Local GPU detection & core services**: Fixed Vulkan GPU probe caching so GPU availability refreshes after installing the local runtime, preserved configured server ports, and improved Linux player-audio logging.
- **Search, automation & security**: Fixed stale state in Global Search, smoothed Automation page transitions, and updated audio and Linux D-Bus dependencies for security and stability.

---

#### 新功能与体验优化

- **局域网副屏与网络端点**：重构局域网副屏前端并优化多语言标签、响应式样式与配对二维码展示，同时支持使用 Bearer 认证的局域网/内网 HTTP API 端点。
- **桌面界面与浮层交互**：升级浮层弹窗、下拉菜单与悬浮卡片的定位与关闭体验，并统一设置中的服务端口输入与提示交互。

#### 问题修复与稳定性

- **本地 GPU 检测与核心服务**：修复安装本地运行时后的 Vulkan GPU 检测缓存刷新问题，修正服务端口配置保留逻辑并改进 Linux 玩家音频日志输出。
- **搜索、自动化与安全性**：修复全局搜索状态残留与自动化页面切换跳动问题，并更新音频及 Linux D-Bus 依赖以提升安全性与稳定性。

---

#### 新機能と改善

- **LAN サブディスプレイとネットワーク接続**: LAN サブディスプレイのフロントエンドを刷新し、言語表示・レスポンシブスタイル・ペアリング QR 表示を改善するとともに、Bearer 認証付きの LAN／プライベートネットワーク HTTP API エンドポイントに対応しました。
- **デスクトップ UI とフローティング表示**: ポップオーバー、ドロップダウンメニュー、ホバーカードの配置と閉じる挙動を改善し、設定画面のサーバーポート入力 UI を統一しました。

#### 不具合修正と安定性

- **ローカル GPU 検出とコアサービス**: ローカルランタイム導入後に Vulkan GPU の検出キャッシュが更新されるよう修正し、サーバーポート設定の保持と Linux プレイヤー音声のログ出力を改善しました。
- **検索・オートメーション・セキュリティ**: グローバル検索の古い状態が残る不具合やオートメーション画面の遷移時のガタつきを修正し、安全性と安定性向上のためオーディオおよび Linux D-Bus 依存関係を更新しました。

**Full Changelog / 完整变更 / 変更履歴** · [0.7.5...0.7.6](https://github.com/Dreaminko/VRCS/compare/0.7.5...0.7.6)

## [0.7.5] - 2026-12-29

#### Features & Improvements

- **Performance & memory**: Reduced memory footprint and improved rendering smoothness across desktop views, conversation lists, and the LAN secondary display.
- **Desktop UI & interactions**: Refined local model management, settings controls, button feedback, live subtitle scrolling, and added right-click long-press quick analysis.

#### Bug Fixes & Reliability

- **Local ASR & translation**: Updated the local runtime to improve Qwen3-ASR language selection and refined Index-Translate behavior.
- **Player audio & stability**: Improved Windows pagefile discovery and scanning, and fixed issues in VR overlay layout, Ruby annotations, learning tools, and automation feedback.

---

#### 新功能与体验优化

- **性能与内存优化**：降低桌面端、对话列表与局域网副屏的内存占用，并提升整体渲染流畅度。
- **界面与交互体验**：优化本地模型管理、设置控件、按钮反馈与实时字幕滚动体验，并新增右键长按快速解析交互。

#### 问题修复与稳定性

- **本地识别与翻译**：更新本地推理运行时以改进 Qwen3-ASR 语言选择，并优化 Index-Translate 翻译表现。
- **玩家音频与稳定性**：改进 Windows 页面文件发现与扫描兼容性，修复 VR 覆盖层排版、日语假名注音、语言学习与自动化提示等相关问题。

---

#### 新機能と改善

- **パフォーマンスとメモリ最適化**: デスクトップ画面、会話リスト、および LAN サブディスプレイのメモリ使用量を抑え、描画の滑らかさを向上しました。
- **UI と操作性の改善**: ローカルモデル管理、設定コントロール、ボタンの操作感、リアルタイム字幕のスクロールを改善し、右クリック長押しによるクイック解析を追加しました。

#### 不具合修正と安定性

- **ローカル音声認識と翻訳**: ローカルランタイムを更新して Qwen3-ASR の言語選択を改善し、Index-Translate の挙動を調整しました。
- **プレイヤー音声と安定性**: Windows のページファイル検出・スキャン互換性を向上させ、VR オーバーレイのレイアウト、ルビ表示、学習機能、オートメーションの通知に関する不具合を修正しました。

**Full Changelog / 完整变更 / 変更履歴** · [0.7.4...0.7.5](https://github.com/Dreaminko/VRCS/compare/0.7.4...0.7.5)

## [0.7.4] - 2026-12-29

#### Bug Fixes & Reliability

- **LAN secondary display auto-scroll**: Stabilized live subtitle auto-scrolling and return-to-bottom behavior across standard and landscape compact modes.
- **Player audio capture**: Improved Windows pagefile scanning compatibility on fragmented NTFS drives.

---

#### 问题修复与稳定性

- **局域网副屏自动滚动**：优化标准模式与横屏紧凑模式下的实时字幕自动滚动与回到底部体验。
- **玩家音频捕获**：提升 Windows 下碎片化 NTFS 磁盘的页面文件扫描兼容性。

---

#### 不具合修正と安定性

- **LAN サブディスプレイの自動スクロール**: 通常モードおよび横向きコンパクトモードにおけるリアルタイム字幕の自動スクロールと最下部追従の安定性を向上しました。
- **プレイヤー音声キャプチャ**: Windows の断片化した NTFS ドライブにおけるページファイルスキャンの互換性を改善しました。

**Full Changelog / 完整变更 / 変更履歴** · [0.7.3...0.7.4](https://github.com/Dreaminko/VRCS/compare/0.7.3...0.7.4)

## [0.7.3] - 2026-12-29

#### Features & Improvements

- **LAN secondary display**: Added a LAN browser companion view for phones, tablets, and secondary screens, featuring live subtitles, inline Chatbox messaging, and a landscape fullscreen compact subtitle mode.
- **LLM translation prompt cache optimization**: Improved LLM translation prompt cache hit rates and added a cache optimization toggle in settings (special thanks to [@sakanamaru](https://github.com/sakanamaru) in [#207](https://github.com/Dreaminko/VRCS/issues/207)).

#### Bug Fixes & Reliability

- **Onboarding & connection settings**: Improved ASR error feedback, catalog retry, and microphone step skipping during onboarding, and fixed error disclosures and token status sync in connection settings cards.

---

#### 新功能与体验优化

- **局域网副屏显示**：新增局域网浏览器副屏页面，支持在手机、平板或副屏设备上实时查看字幕、内联发送 Chatbox 消息，并提供横屏全屏紧凑字幕模式。
- **LLM 翻译缓存优化**：优化 LLM 翻译提示词缓存命中率，并在设置中新增缓存优化开关（特别感谢 [@sakanamaru](https://github.com/sakanamaru) 在 [#207](https://github.com/Dreaminko/VRCS/issues/207) 中的建议）。

#### 问题修复与稳定性

- **初始引导与连接设置**：完善初始引导中的语音识别错误提示、模型目录重试与麦克风跳过流程，并修复连接设置卡片的错误详情展开与令牌状态同步问题。

---

#### 新機能と改善

- **LAN サブディスプレイ表示**: スマートフォン、タブレット、サブ画面などのブラウザから利用できる LAN サブディスプレイ画面を追加し、リアルタイム字幕表示、インライン Chatbox 送信、および横向きフルスクリーンのコンパクト字幕モードに対応しました。
- **LLM 翻訳のプロンプトキャッシュ最適化**: LLM 翻訳のプロンプトキャッシュヒット率を改善し、設定にキャッシュ最適化スイッチを追加しました（[#207](https://github.com/Dreaminko/VRCS/issues/207) でご提案いただいた [@sakanamaru](https://github.com/sakanamaru) に特別感謝いたします）。

#### 不具合修正と安定性

- **初期セットアップと接続設定**: オンボーディングにおける音声認識エラー表示、モデル一覧の再試行、マイク設定スキップを改善し、接続設定カードのエラー詳細表示とトークン状態の同期を修正しました。

**Full Changelog / 完整变更 / 変更履歴** · [0.7.2...0.7.3](https://github.com/Dreaminko/VRCS/compare/0.7.2...0.7.3)

## [0.7.2] - 2026-12-28

#### Features & Improvements

- **Japanese Ruby annotations**: Added offline Japanese Ruby (furigana) annotations across desktop subtitles, VR headset and wrist overlays, and exported Anki cards, with dictionary management in settings.
- **Automation editor**: Added unsaved-change confirmation prompts, editor undo history, and persistent AI chat state.
- **Desktop UI & interaction**: Refined popconfirm dialogs, text truncation, AI streaming output, and settings layout and scrollbars.

#### Bug Fixes & Reliability

- **Model switching & connection diagnostics**: Rejected invalid model switches atomically, prevented API connection tests from silently falling back to other models, and displayed the tested model ([@icrazt](https://github.com/icrazt), [#190](https://github.com/Dreaminko/VRCS/pull/190), [#191](https://github.com/Dreaminko/VRCS/pull/191)).
- **Linux D-Bus dependencies**: Updated Linux D-Bus dependencies to address a security advisory ([@icrazt](https://github.com/icrazt), [#190](https://github.com/Dreaminko/VRCS/pull/190)).
- **Architecture & maintenance**: Streamlined core, desktop, and VR overlay state management, and improved CI and dependency checks.

---

#### 新功能与体验优化

- **日语假名注音（Ruby）**：新增离线日语假名注音功能，支持桌面端字幕、VR 头显与腕部面板显示、Anki 导卡注音及设置内词典管理。
- **自动化编辑器**：新增未保存更改确认提示、编辑器撤销历史与 AI 对话状态保留。
- **桌面界面与交互优化**：优化气泡确认框、文本省略显示、AI 流式输出及设置界面排版与滚动条体验。

#### 问题修复与稳定性

- **模型切换与连接诊断**：拦截无效的模型切换，防止 API 连接测试静默回退至其他模型，并展示通过测试的模型（[@icrazt](https://github.com/icrazt)，[#190](https://github.com/Dreaminko/VRCS/pull/190)、[#191](https://github.com/Dreaminko/VRCS/pull/191)）。
- **Linux D-Bus 依赖更新**：更新 Linux D-Bus 相关依赖以修复安全通告问题（[@icrazt](https://github.com/icrazt)，[#190](https://github.com/Dreaminko/VRCS/pull/190)）。
- **架构与稳定性维护**：精简核心服务、桌面端与 VR 覆盖层的状态管理，并完善 CI 与依赖检查。

---

#### 新機能と改善

- **日本語ルビ（ふりがな）表示**: オフラインの日本語ルビ注音機能を追加し、デスクトップ字幕、VR ヘッドセット／リストパネル表示、Anki カード出力、および設定内の辞書管理に対応しました。
- **オートメーションエディター**: 未保存変更の確認プロンプト、編集の元に戻す（Undo）履歴、および AI チャット履歴の保持を追加しました。
- **デスクトップ UI と操作性**: ポップコンファーム、テキスト省略表示、AI ストリーミング出力、および設定画面のレイアウトとスクロールバーを改善しました。

#### 不具合修正と安定性

- **モデル切り替えと接続診断**: 無効なモデル切り替えを拒否し、API 接続テスト時の別モデルへの暗黙的なフォールバックを防止するとともに、テストを通過したモデルを表示するようにしました（[@icrazt](https://github.com/icrazt)、[#190](https://github.com/Dreaminko/VRCS/pull/190)、[#191](https://github.com/Dreaminko/VRCS/pull/191)）。
- **Linux D-Bus 依存関係の更新**: セキュリティ勧告に対応するため Linux D-Bus 関連の依存関係を更新しました（[@icrazt](https://github.com/icrazt)、[#190](https://github.com/Dreaminko/VRCS/pull/190)）。
- **内部設計と保守性の改善**: コア、デスクトップ、および VR オーバーレイの状態管理を整理し、CI と依存関係チェックを改善しました。

**Full Changelog / 完整变更 / 変更履歴** · [0.7.1...0.7.2](https://github.com/Dreaminko/VRCS/compare/0.7.1...0.7.2)

## [0.7.1] - 2026-12-26

#### Bug Fixes & Reliability

- **Anki setup & localized defaults**: Changed default Anki deck, note type, and field mappings to empty values so fresh or non-English Anki installations report `unconfigured` instead of missing `Basic`/`VRCS` errors; added field placeholders, inline warning tooltips, invalid states, and automatic prefilling of localized note fields.
- **Fill-in-the-blank language accuracy**: Prevented learning/native language inversion by ignoring stale `source_language` after edits or unambiguous script mismatches, upgraded fill-blank prompting to `fill-blank-v3`, and rejected native-language or wrong-script distractors and glosses (with trailing-gloss cleanup on repair).
- **Global Search AI**: Normalized `update_settings` patch variants (lifted top-level `patch`, unwrapped settings keys, alias wrappers, and stringified JSON) and treated explicit empty `patch: {}` responses with an explanatory reply as safe no-ops.
- **Automation editor layout**: Improved header auto-sizing and narrow-viewport wrapping, two-row condition cards, control alignment in override/OSC/glossary blocks, truncation with tooltips for long titles and live context pills, drawer header single-line layout, and inert hiding of the library sidebar behind open drawers.

---

#### 问题修复与稳定性

- **Anki 配置引导与本地化默认字段**：将 Anki 默认牌组、笔记类型及正背面字段改为空值，避免新装或非英文 Anki 环境误报缺少 `Basic`/`VRCS` 而改为返回未配置状态；新增字段占位提示、内联警告气泡、错误态校验，并在连接后自动预填本地化字段。
- **填空卡片语言准确性**：在编辑原文或文字体系明显不匹配时忽略过期的 `source_language` 以防止学习语言与母语颠倒；将填空提示词升级至 `fill-blank-v3`，拦截母语/错误文字体系干扰项及释义附注（并在修复重试时清理残留尾注）。
- **全局搜索 AI**：兼容并归一化多种 `update_settings` 补丁格式（顶层 `patch`、未包裹的配置键、常见别名字段及字符串化 JSON），并将附带说明回复的空 `patch: {}` 安全降级为纯回复操作。
- **自动化编辑器布局**：优化标题自适应宽度与窄屏换行、条件卡片双行排版、语言覆盖/OSC/术语表积木控件对齐、长标题/撤销按钮/实时状态胶囊的截断提示，保证抽屉标题与模型徽标单行显示，并在打开 AI 或历史抽屉时隐藏并禁用底层积木库。

---

#### 不具合修正と安定性

- **Anki 設定ガイドとローカライズ済みフィールド**: Anki の既定デッキ・ノートタイプ・表面／裏面フィールドを空値に変更し、新規環境や非英語の Anki で `Basic`/`VRCS` が見つからないと誤報する代わりに未設定状態を返すようにしました。あわせてプレースホルダー、インライン警告ツールチップ、無効状態表示、およびローカライズ済みフィールドの自動入力を追加しました。
- **穴埋めカードの言語精度**: 原文編集後や文字体系が明確に一致しない場合に古い `source_language` を無視して学習言語と母語の反転を防止し、穴埋めプロンプトを `fill-blank-v3` に更新するとともに、母語・異文字体系の誤答候補や注釈付き候補を拒否（再試行時の末尾注釈除去を含む）するようにしました。
- **グローバル検索 AI**: `update_settings` の多様なパッチ形式（トップレベルの `patch`、ラップなしのキー、別名ラッパー、文字列化された JSON）を正規化し、説明付きの空 `patch: {}` を安全な返信のみとして処理するようにしました。
- **オートメーションエディターのレイアウト**: タイトル入力欄の自動幅調整と狭い画面での折り返し、条件カードの 2 行構成、言語上書き／OSC／用語集ブロックの整列、長いタイトルやライブコンテキストチップの省略表示とツールチップ、ドロワー見出しの 1 行維持、およびドロワー表示時の背面ライブラリの非表示・無効化を改善しました。

**Full Changelog / 完整变更 / 変更履歴** · [0.7.0...0.7.1](https://github.com/Dreaminko/VRCS/compare/0.7.0...0.7.1)

## [0.7.0] - 2026-12-26

#### Features & Improvements

- **Automation**: Added a Shortcuts-style Automation workspace and runtime engine, with AI authoring assistance, MCP support, and VR wrist menu pinning.
- **Global Search AI**: Added natural-language AI commands and follow-up chat to Global Search, and improved popover opening responsiveness.
- **System notifications**: Added native cross-platform system notifications and notification controls for automations.
- **Desktop UI**: Refined scrollbars, segmented control animations, and typography consistency.

#### Bug Fixes & Reliability

- **Security & consistency**: Hardened Windows `wpcap.dll` loading for Enhanced Capture Mode and unified UniText status selection across desktop views.

---

#### 新功能与体验优化

- **自动化**：新增快捷指令风格的自动化工作区与运行引擎，支持 AI 辅助编排、MCP 集成及 VR 腕部快捷菜单固定。
- **全局搜索 AI**：全局搜索新增自然语言 AI 指令与多轮对话能力，并优化弹窗打开流畅度。
- **系统通知**：新增跨平台原生系统通知支持及自动化通知设置。
- **桌面界面优化**：优化滚动条、分段切换动画与全局字体层级。

#### 问题修复与稳定性

- **安全与一致性**：加固增强捕获模式下 Windows `wpcap.dll` 的加载安全，并统一桌面端各视图的 UniText 状态判断。

---

#### 新機能と改善

- **オートメーション**: ショートカット風のオートメーションワークスペースと実行エンジンを追加し、AI 作成支援、MCP 連携、VR リストメニューへのピン留めに対応しました。
- **グローバル検索 AI**: グローバル検索に自然言語の AI コマンド実行とフォローアップチャットを追加し、ポップオーバーの表示レスポンスを改善しました。
- **システム通知**: クロスプラットフォームのネイティブシステム通知と、オートメーション向けの通知設定を追加しました。
- **デスクトップ UI**: スクロールバー、セグメント切替アニメーション、タイポグラフィの統一感を改善しました。

#### 不具合修正と安定性

- **セキュリティと一貫性**: 拡張キャプチャモードにおける Windows の `wpcap.dll` 読み込みを強化し、デスクトップ各画面での UniText 状態判定を統一しました。

**Full Changelog / 完整变更 / 変更履歴** · [0.6.5...0.7.0](https://github.com/Dreaminko/VRCS/compare/0.6.5...0.7.0)

## [0.6.5] - 2026-12-24

#### Features & Improvements

- **Enhanced capture mode**: Added an opt-in Enhanced Capture Mode (Npcap) for player audio capture, with clearer network diagnostics.
- **LLM thinking mode**: Added an explicit thinking mode setting for OpenAI-compatible profiles.
- **Compact mode & OSC**: Moved the transcription button to the header, improved the error banner, and added local OSCQuery fallback discovery.

#### Bug Fixes & Reliability

- **Streaming & capture stability**: Fixed SSE timeouts for OpenAI-compatible profiles and improved player audio capture stability.

---

#### 新功能与体验优化

- **增强捕获模式**：玩家音频新增可选的增强捕获模式（Npcap），并完善网络诊断提示。
- **LLM 思考模式**：OpenAI 兼容配置新增显式的思考模式设置。
- **紧凑模式与 OSC**：转录按钮移至顶部，优化错误横幅，并新增本地 OSCQuery 回退发现。

#### 问题修复与稳定性

- **流式与捕获稳定性**：修复 OpenAI 兼容配置的 SSE 超时问题，并提升玩家音频捕获稳定性。

---

#### 新機能と改善

- **拡張キャプチャモード**: プレイヤー音声に任意の拡張キャプチャモード（Npcap）を追加し、ネットワーク診断表示を改善しました。
- **LLM 思考モード**: OpenAI 互換プロファイルに思考モードの明示設定を追加しました。
- **コンパクトモードと OSC**: 文字起こしボタンをヘッダーへ移動し、エラーバナーを改善、ローカル OSCQuery のフォールバック検出を追加しました。

#### 不具合修正と安定性

- **ストリーミングとキャプチャの安定性**: OpenAI 互換プロファイルの SSE タイムアウトを修正し、プレイヤー音声キャプチャの安定性を向上しました。

**Full Changelog / 完整变更 / 変更履歴** · [0.6.4...0.6.5](https://github.com/Dreaminko/VRCS/compare/0.6.4...0.6.5)

## [0.6.4] - 2026-12-23

#### Features & Improvements

- **Connection & feature settings UX**: Added dynamic bottom ordering and collapsible cards for Connection settings, redesigned custom feature selection into icon-badged enabled/hidden capsules, and added OSC inbound relay and UniText to optional feature toggles.
- **Proxy & network support**: Added cross-platform system and environment HTTP proxy support (including app updates), improved player audio capture reliability under proxies and complex network environments, and added proxy/accelerator diagnostic hints.

#### Bug Fixes & Reliability

- **API profile recovery & IME input**: Restored retry and edit actions for API profiles in credential-error states, and unified IME composition handling across desktop input fields.

---

#### 新功能与体验优化

- **连接与功能设置体验优化**：连接设置新增未启用功能动态置底与卡片折叠功能；自定义功能模式升级为带图标的“已启用 / 隐藏”双区胶囊选择，并将第三方 OSC 接管与 UniText 纳入功能开关。
- **代理与网络支持增强**：新增跨平台系统与环境变量代理支持（含应用更新请求），增强代理与复杂网络环境下的玩家音频采集兼容性，并补充代理与加速器诊断提示。

#### 问题修复与稳定性

- **API 配置恢复与输入法兼容**：修复凭据异常状态 API 配置的重试与编辑入口，并统一桌面端输入框的输入法组合键处理。

---

#### 新機能と改善

- **接続・機能設定の使い勝手向上**: 接続設定に無効項目の自動下部移動とカード折りたたみ機能を追加し、カスタム機能モードをアイコン付きの「有効 / 非表示」カプセル選択へ刷新するとともに、OSC 入力リレーと UniText を機能スイッチに追加しました。
- **プロキシ・ネットワーク対応の強化**: クロスプラットフォームのシステム／環境変数プロキシ対応（アプリ更新を含む）を追加し、プロキシや複雑なネットワーク環境下でのプレイヤー音声キャプチャの互換性と診断ヒントを強化しました。

#### 不具合修正と安定性

- **API プロファイル復旧と IME 入力**: 認証エラー状態の API プロファイルにおける再試行・編集操作を復旧し、デスクトップ入力欄全体で IME 変換中のキー処理を統一しました。

**Full Changelog / 完整变更 / 変更履歴** · [0.6.3...0.6.4](https://github.com/Dreaminko/VRCS/compare/0.6.3...0.6.4)

## [0.6.3] - 2026-12-23

#### Features & Improvements

- **Conversation export (TXT & JSON)**: Added support for exporting non-empty conversations from the sidebar conversation menu as plain text (`.txt`) or structured JSON (`.json`).
- **Core & translation architecture cleanup**: Refactored core modules, desktop backend dependencies, and translation service structure to improve maintainability and enforce stricter module boundaries.

#### Bug Fixes & Reliability

- **Virtual list scroll & measurement stability**: Improved row height measurement and scroll synchronization across the Learning Inbox, Learning Materials, and live subtitle lists to prevent layout jitter and scroll oscillation.

---

#### 新功能与体验优化

- **会话导出（TXT 与 JSON）**：支持从侧边栏会话操作菜单将非空会话导出为纯文本（`.txt`）或结构化 JSON（`.json`）文件。
- **核心与翻译架构整理**：重构核心模块、桌面端后端依赖及翻译服务结构，进一步理顺模块边界并提升可维护性。

#### 问题修复与稳定性

- **虚拟列表滚动与测量稳定性**：优化学习收件箱、学习素材及实时字幕列表的行高测量与滚动同步机制，减少布局抖动与滚动异常。

---

#### 新機能と改善

- **会話エクスポート（TXT / JSON）**: サイドバーの会話メニューから、履歴のある会話をプレーンテキスト（`.txt`）または構造化 JSON（`.json`）として保存できるようになりました。
- **コアおよび翻訳サービスの構成整理**: コアモジュール、デスクトップバックエンドの依存関係、および翻訳サービスの構造を整理し、モジュール境界の明確化と保守性を向上させました。

#### 不具合修正と安定性

- **仮想リストのスクロールと計測の安定化**: 学習受信トレイ・学習素材・ライブ字幕リストの行高計測とスクロール同期を改善し、レイアウトの揺れやスクロールの振動を抑えました。

**Full Changelog / 完整变更 / 変更履歴** · [0.6.2...0.6.3](https://github.com/Dreaminko/VRCS/compare/0.6.2...0.6.3)

## [0.6.2] - 2026-12-22

#### Features & Improvements

- **Qwen-Audio 3.1 ASR, Qwen 3.8 LiveTranslate & expanded Alibaba regions**: Added `qwen-audio-3.1-asr-flash-streaming` and `qwen-audio-3.1-asr-flash-message` ASR support (with duplex `continue-task` context updates, VAD/heartbeat/hotword parameters, and intermediate results), hardened `qwen3.8-livetranslate-flash-realtime` session setup (explicit PCM audio format, clamped VAD silence duration, and legacy model rejection), and expanded Alibaba Cloud regions with Germany (Frankfurt) for Model Studio and Singapore for Token Plan.
- **Localized Settings error banners & collapsible technical details**: Routed desktop Settings panel errors (Local Llama, OCR, local ASR, External API, LAN Server, MCP, and VRCX-0 integration) through localized error mapping with redesigned collapsible technical details (`ErrorDetailDisclosure`) aligned with the VRCS design system.
- **Inline OCR readiness diagnostics & setup links**: Added inline readiness checks in OCR settings that diagnose missing, downloading, or failed local PP-OCRv6 small models and unconfigured vision profiles/models, with download progress and direct links to setup.
- **Responsive anchored popover positioning**: Unified resize-tracking popover placement across selection and subtitle analysis popovers via a shared `useAnchoredPopover` hook.

#### Bug Fixes & Reliability

- **MCP server stop hang with connected clients**: Stopped the MCP server without waiting indefinitely for connected clients to disconnect by closing active SSE streams on stop, bounding in-flight request cancellation, and holding the capture lock during MCP token updates so settings saves, capture toggles, and Core shutdown no longer block.
- **Global Search filters, pagination retry & clipboard feedback**: Scoped Global Search subtitle filters properly, added inline retry when loading more subtitle results fails, and awaited clipboard copy operations with localized error feedback.
- **Desktop overlay layering, glossary dialog scrolling & language picker guards**: Reordered shared z-index tokens and dismissed the mobile chatbox when opening the conversation drawer, switched the local glossary dialog body to a scrollable flex column for compact viewports, and added duplicate-language exclusions to `LanguagePicker` with index-safe translation route updates.
- **Undo toast clearance & live subtitle scroll stability**: Offset the `UndoToast` viewport above the floating bottom dock to prevent overlap, and eliminated unintended scroll focus resets and virtual subtitle window bottom-anchor side effects.

---

#### 新功能与体验优化

- **Qwen-Audio 3.1 ASR、Qwen 3.8 同声传译加固与阿里云区域扩展**：新增 `qwen-audio-3.1-asr-flash-streaming` 与 `qwen-audio-3.1-asr-flash-message` 语音识别支持（支持 `continue-task` 上下文更新、VAD/心跳/热词参数与中间结果）；加固 `qwen3.8-livetranslate-flash-realtime` 会话配置（显式 PCM 音频格式、VAD 静音时长约束及旧版模型拦截）；为阿里云 Model Studio 新增德国（法兰克福）区域支持（含 Workspace ID 校验），并为阿里云 Token Plan 新增新加坡区域。
- **设置面板错误本地化与可折叠技术详情**：将桌面端设置面板（本地 Llama、OCR、本地语音识别、外部 API、局域网服务、MCP 与 VRCX-0 集成）的错误提示统一接入本地化错误映射，并提供契合 VRCS 设计系统的可折叠技术详情（`ErrorDetailDisclosure`）。
- **OCR 就绪状态内联诊断与快捷配置入口**：在 OCR 设置中新增内联就绪诊断，可识别本地 PP-OCRv6 小模型缺失、下载中或下载失败以及视觉模型/配置未完成等问题，并展示下载进度与快捷跳转入口。
- **锚定浮层尺寸响应定位**：通过共享的 `useAnchoredPopover` Hook 统一划词与字幕解析浮层的窗口缩放追踪与定位逻辑。

#### 问题修复与稳定性

- **修复 MCP 客户端连接时停止服务卡死**：停止 MCP 服务时主动结束已打开的 SSE 流，对超时未完成的请求限时取消，并在替换 MCP 令牌期间持有采集锁，避免在客户端在线时修改 MCP 设置、启停采集或退出 Core 发生阻塞。
- **全局搜索筛选、分页重试与剪贴板反馈**：修正全局搜索的字幕筛选作用域，为加载更多字幕失败提供内联重试，并等待剪贴板复制结果以展示本地化失败提示。
- **桌面浮层层级、术语表弹窗滚动与语言选择器防护**：重新整理共享 z-index 层级并在窄屏打开会话抽屉时自动关闭移动端输入框，将本地术语表编辑弹窗改为可滚动弹性列布局以适配紧凑视口，并为 `LanguagePicker` 新增重复语言排除及按索引安全的翻译路由更新。
- **撤销提示避让底部工具栏与实时字幕滚动稳定性**：将 `UndoToast` 显示位置上移以避让悬浮底部工具栏，并修复切换页面或未跟随底部时虚拟字幕窗口的意外滚动聚焦与吸底副作用。

---

#### 新機能と改善

- **Qwen-Audio 3.1 ASR・Qwen 3.8 LiveTranslate の強化と Alibaba リージョン拡張**: `qwen-audio-3.1-asr-flash-streaming` および `qwen-audio-3.1-asr-flash-message` に対応（`continue-task` によるコンテキスト更新、VAD・ハートビート・ホットワード設定、中間結果出力をサポート）し、`qwen3.8-livetranslate-flash-realtime` のセッション設定を堅牢化（PCM オーディオ形式の明示、VAD 無音時間のクランプ、旧モデルの拒否）しました。あわせて Alibaba Model Studio にドイツ（フランクフルト）リージョン、Alibaba Cloud Token Plan にシンガポールリージョンを追加しました。
- **設定パネルのエラー多言語化と折りたたみ式技術詳細**: デスクトップ設定パネル（ローカル Llama、OCR、ローカル音声認識、外部 API、LAN サーバー、MCP、VRCX-0 連携）のエラー表示をローカライズされたエラーマッピングに統一し、VRCS デザインシステムに沿った折りたたみ式の技術詳細（`ErrorDetailDisclosure`）を追加しました。
- **OCR 準備状況のインライン診断と設定リンク**: OCR 設定にインラインの準備状況診断を追加し、ローカル PP-OCRv6 small モデルの未取得・ダウンロード中・失敗や、ビジョンプロファイル／モデル未設定を検知して進捗表示や設定画面への直接リンクを提供するようにしました。
- **アンカー付きポップオーバーのリサイズ追従改善**: 選択ポップオーバーおよび字幕解析ポップオーバーの配置・リサイズ追従ロジックを共通の `useAnchoredPopover` フックへ統合しました。

#### 不具合修正と安定性

- **クライアント接続中の MCP サーバー停止ハングを修正**: MCP サーバー停止時に開いている SSE ストリームを終了し、実行中リクエストのキャンセル時間を上限内に収め、MCP トークン更新時にキャプチャロックを保持するようにすることで、クライアント接続中に設定保存・キャプチャ切替・Core 終了がブロックされる問題を解消しました。
- **グローバル検索のフィルター・ページネーション再試行・クリップボード処理**: グローバル検索の字幕フィルター適用範囲を修正し、字幕の追加読み込み失敗時のインライン再試行と、クリップボードコピー待機およびエラー時のローカライズ通知を追加しました。
- **デスクトップの重なり順・用語集ダイアログのスクロール・言語ピッカー重複防止**: 共通 z-index トークンを再整理してモバイル幅で会話ドロワーを開く際にチャットボックスを自動で閉じるようにし、ローカル用語集ダイアログをスクロール可能なフレックス列レイアウトへ変更しました。また、`LanguagePicker` に重複言語の除外機能を追加し、翻訳ルートの更新・削除をインデックス安全化しました。
- **Undo トーストのドック重なり解消とライブ字幕スクロールの安定化**: `UndoToast` の表示位置をフローティングボトムドックの上へオフセットして重なりを防ぎ、仮想字幕ウィンドウにおける意図しないスクロールフォーカスや最下部固定の副作用を修正しました。

**Full Changelog / 完整变更 / 変更履歴** · [0.6.1...0.6.2](https://github.com/Dreaminko/VRCS/compare/0.6.1...0.6.2)

## [0.6.1] - 2026-12-21

#### Features & Improvements

- **Secondary window error recovery, localization & responsive layout**: Added inline error recovery, responsive layouts, and full localization across secondary desktop windows (Desktop OCR, VR Preview, and Runtime Update Notice).
- **Confirmation, discard & undo guards**: Wired unsaved-change discard prompts, destructive action confirmations, and undo support into six additional desktop flows (learning language presets, global search recents, model selection, glossary entries, wrist menu customization, and translation enhancement settings).
- **Stacked desktop notices & localized dropdown copy**: Stacked concurrent desktop notifications (such as update alerts and LAN pairing PIN prompts) cleanly without overlap, localized `DropdownField` default placeholders and caller labels, and synced LAN inference documentation with expanded config drift checks.

#### Bug Fixes & Reliability

- **LAN pairing, validation & token management**: Hardened LAN pairing PIN actions, fixed PIN pairing race conditions, resolved missing LAN validation message keys, and fixed error states and paired token deletion in LAN Server and API Profile settings.
- **Desktop settings & onboarding reliability**: Fixed error states, input validation, and busy-state guards across desktop settings panels (API management, capture, connection, external API, MCP, LAN server, and local ASR/OCR/translation model panels); unblocked onboarding continuation for keyless cloud ASR providers and guarded audio device rescanning.
- **Learning authoring & live subtitle stability**: Fixed manual input in the fill-in-the-blank card builder, improved card template drag-and-drop hit-testing, fixed AI breakdown language handling, and prevented live subtitle list flicker when returning from other pages.

---

#### 新功能与体验优化

- **辅助窗口错误恢复、本地化与响应式布局**：为桌面 OCR、VR 预览与运行时更新提示等辅助窗口补齐错误恢复机制、多语言本地化与响应式布局适配。
- **操作确认、未保存放弃与撤销保护扩展**：在学习语言预设、全局搜索最近记录、模型选择、术语表条目、手腕菜单自定义与翻译增强设置六个桌面端流程中接入未保存离开提示、危险操作确认及撤销保护。
- **桌面通知堆叠与下拉文案本地化**：支持多个桌面提示（如更新提示与局域网配对 PIN 弹窗）有序堆叠显示且互不遮挡，补齐 `DropdownField` 默认占位与调用方文案本地化，并同步更新局域网推理文档与配置漂移检测。

#### 问题修复与稳定性

- **局域网配对、校验与令牌管理修复**：加固局域网配对 PIN 审批操作，修复 PIN 配对竞态问题、校验提示键缺失，以及局域网服务与 API 配置中的错误态显示和已配对令牌删除流程。
- **桌面设置与引导流程可靠性**：完善设置各面板（API 管理、音频采集、连接、外部 API、MCP、局域网服务及本地 ASR/OCR/翻译模型管理）的错误态、表单校验与忙碌状态防重入保护；修复免密钥云端 ASR 无法继续完成新手引导的问题，并保护音频设备重新扫描流程。
- **学习制卡与实时字幕稳定性**：修复填空题卡片构建器的手动输入问题、卡片模板拖拽命中判定与 AI 解析语言处理，并消除从其他页面切回实时字幕视图时的画面闪烁。

---

#### 新機能と改善

- **サブウィンドウのエラー復旧・多言語化・レスポンシブ対応**: デスクトップ OCR、VR プレビュー、ランタイム更新通知などのサブウィンドウにエラー復旧機能、完全な多言語ローカライズ、およびレスポンシブレイアウトを追加しました。
- **確認・未保存破棄・元に戻すガードの拡充**: 学習言語プリセット、グローバル検索の履歴、モデル選択、用語集エントリー、リストメニューカスタマイズ、翻訳強化設定の 6 つのデスクトップフローに未保存破棄確認・破壊的操作確認・元に戻すガードを組み込みました。
- **デスクトップ通知のスタック表示とドロップダウン文言のローカライズ**: 更新通知や LAN ペアリング PIN プロンプトなど複数のデスクトップ通知が重ならず縦に積み重なるように改善し、`DropdownField` の既定プレースホルダーと呼び出し元の文言をローカライズしました。あわせて LAN 推論ドキュメントと設定ドリフトテストを同期しました。

#### 不具合修正と安定性

- **LAN ペアリング・バリデーション・トークン管理の修正**: LAN ペアリング PIN の承認／拒否操作を堅牢化し、PIN ペアリングの競合状態、未解決のバリデーションキー、LAN サーバーおよび API プロファイル設定でのエラー状態とトークン削除フローを修正しました。
- **デスクトップ設定とオンボーディングの信頼性向上**: API 管理・キャプチャ・接続・外部 API・MCP・LAN サーバー・ローカル ASR/OCR/翻訳モデルパネル全体のエラー表示、入力検証、ビジーガードを修正しました。また、API キー不要のクラウド ASR でオンボーディングを続行できない不具合を解消し、オーディオデバイス再スキャンを保護しました。
- **学習カード作成とライブ字幕の安定性改善**: 穴埋めカードビルダーの手動入力、カードテンプレートのドラッグ＆ドロップ判定、AI 解説の言語処理を修正し、他ページからライブ字幕画面へ戻った際のちらつきを防止しました。

**Full Changelog / 完整变更 / 変更履歴** · [0.6.0...0.6.1](https://github.com/Dreaminko/VRCS/compare/0.6.0...0.6.1)

## [0.6.0] - 2026-12-21

#### Features & Improvements

- **LAN Inference Sharing**: Added a built-in LAN inference server to share local speech recognition, translation, and AI models with other VRCS devices on the same network, supporting automatic device discovery, 6-digit PIN quick pairing, and real-time active request status.
- **Provider & Model Icons**: Added brand icons to API profile, recognition source, and model selection dropdowns for easier identification.
- **UI & Stability Polish**: Improved input typography, top status bar styling, and settings expand animations, and improved LAN connection reliability.

---

#### 新功能与体验优化

- **局域网推理共享**：新增局域网推理服务，可将本机的语音识别、翻译与本地 AI 模型共享给同一局域网内的其他 VRCS 设备使用，支持自动发现设备、6 位 PIN 码快速配对以及实时请求状态显示。
- **提供商与模型图标**：为 API 配置、语音识别源及模型选择下拉菜单新增品牌图标，方便快速区分。
- **界面与稳定性优化**：优化输入框排版、顶部状态栏样式与设置展开动画，并提升局域网连接稳定性。

---

#### 新機能と改善

- **LAN 推論共有**: 同一 LAN 内の他の VRCS 端末とローカル音声認識・翻訳・AI モデルを共有できる LAN 推論サーバー機能を追加しました。端末の自動検出、6 桁 PIN によるクイックペアリング、リアルタイムの処理状況表示に対応しています。
- **プロバイダー・モデルアイコン**: API プロファイル・音声認識ソース・モデル選択のドロップダウンにブランドアイコンを追加し、見分けやすくしました。
- **UI と安定性の改善**: 入力欄の視認性、上部ステータスバーの見た目、設定展開時のアニメーションを調整し、LAN 接続の安定性を向上しました。

**Full Changelog / 完整变更 / 変更履歴** · [0.5.9...0.6.0](https://github.com/Dreaminko/VRCS/compare/0.5.9...0.6.0)

## [0.5.9] - 2026-12-21

#### Features & Improvements

- **Dedicated local GGUF translation protocols & Index-Translate**: Added automatic protocol detection and native prompt adapters for dedicated local GGUF translation models (`PLaMo 3 / PFML3`, `TranslateGemma`, `Index-Translate`, and `HY-MT / Hunyuan-MT`), skipping generic chat system prompts and adding protocol selection and detection notices in custom local model settings.
- **Learning item retranslation & multi-translation source rows**: Added a dedicated retranslation endpoint (`POST /api/learning/items/{id}/translate`) with an in-detail retranslate action for learning items, and updated the Learning Source Browser to render all active streaming and completed target-language translations per subtitle row.
- **Smooth live return-to-bottom scrolling**: Added animated return-to-bottom scrolling in the live conversation view with viewport-capped jump planning, tuned cubic-bezier easing and duration, and virtualized layout guards.
- **Core runtime & transport-neutral architecture**: Extracted shared runtime state and transport-neutral `app_ops` from the HTTP server layer with automated module-boundary tests.

#### Bug Fixes & Reliability

- **Translation routing & forced subtitle retranslation**: Reset active override language sessions back to global settings (with rollback restoration) when translation routing mode or target languages change, and forced manual subtitle retranslation to run without skipping based on stored source language.
- **Subtitle history reconciliation & cache sync**: Reconciled fetched subtitle history pages against server truth so stale local translations cannot overwrite server updates, and propagated subtitle translation updates across all cached conversation pages.
- **NTFS MFT scanning & cross-platform fixes**: Hardened Windows NTFS MFT fixup validation (512-byte USA stride), cluster size decoding, and extension record handling for player audio scanning, and fixed a non-Linux build qualification issue in `profile_delete`.

---

#### 新功能与体验优化

- **本地 GGUF 专用翻译协议与 Index-Translate 支持**：为专用本地 GGUF 翻译模型新增自动协议识别与原生提示词适配（支持 `PLaMo 3 / PFML3`、`TranslateGemma`、`Index-Translate`、`HY-MT / Hunyuan-MT`），自动跳过通用对话系统提示词，并在自定义本地模型设置中提供协议选择与识别提示。
- **学习条目重译与来源列表多语种译文展示**：新增学习条目重译接口（`POST /api/learning/items/{id}/translate`）及详情页重译操作；同时更新学习来源浏览器，在每条字幕行中同时展示所有正在流式生成与已完成的目标语言译文。
- **实时字幕平滑回到底部滚动**：为实时会话视图的「回到底部」操作加入平滑滚动动画，结合视口上限跳转规划、调优后的贝塞尔缓动与时长以及虚拟滚动布局保护。
- **核心运行时与传输无关架构重构**：从 HTTP 服务层抽离共享运行时状态与传输无关的 `app_ops` 操作层，并补充模块边界自动化测试。

#### 问题修复与稳定性

- **翻译路由变更重置语言会话与强制重译**：当翻译路由模式或目标语言发生变更时自动将活跃的临时语言会话重置为全局配置（并在失败回滚时恢复原会话），同时使手动字幕重译跳过源语言过滤以强制重新翻译。
- **字幕历史服务端对账与缓存页同步**：以服务端返回结果对账合并拉取的字幕历史分页，避免陈旧的本地缓存译文覆盖最新结果，并将字幕译文更新同步到所有已缓存会话页。
- **NTFS MFT 扫描加固与跨平台构建修复**：加固 Windows 玩家音频扫描中的 NTFS MFT fixup 校验（512 字节 USA 步长）、簇大小解码与扩展记录处理，并修复非 Linux 平台下 `profile_delete` 的路径限定编译问题。

---

#### 新機能と改善

- **専用ローカル GGUF 翻訳プロトコルと Index-Translate 対応**: 翻訳専用ローカル GGUF モデル（`PLaMo 3 / PFML3`、`TranslateGemma`、`Index-Translate`、`HY-MT / Hunyuan-MT`）の自動検出とネイティブプロンプトアダプターを追加し、汎用チャットのシステムプロンプトをスキップする仕組みとカスタムローカルモデル設定でのプロトコル選択・検出通知を実装しました。
- **学習アイテムの再翻訳とソース一覧の複数訳文表示**: 学習アイテム専用の再翻訳エンドポイント（`POST /api/learning/items/{id}/translate`）と詳細画面からの再翻訳操作を追加し、学習ソースブラウザーで各字幕行のストリーミング中および完了済みの複数ターゲット言語訳文をすべて表示するようにしました。
- **ライブ字幕の滑らかな最下部復帰スクロール**: ライブ会話ビューの最下部へ戻る操作にアニメーションを導入し、ビューポート上限に基づくジャンプ計画、調整済みの三次ベジェイージング・再生時間、および仮想化レイアウトガードを追加しました。
- **コアランタイムとトランスポート非依存アーキテクチャ整理**: HTTP サーバー層から共有ランタイム状態とトランスポート非依存の `app_ops` を抽出し、モジュール境界を検証する自動テストを追加しました。

#### 不具合修正と安定性

- **翻訳ルーティング変更時の言語セッションリセットと強制再翻訳**: 翻訳ルーティングモードまたはターゲット言語の変更時にアクティブな上書き言語セッションをグローバル設定へリセット（ロールバック時は復元）するようにし、手動字幕再翻訳で保存済みソース言語によるスキップを行わず強制再翻訳するように修正しました。
- **字幕履歴のサーバー基準リコンサイルとキャッシュ同期**: 取得した字幕履歴ページをサーバー側の最新データ基準で統合し、古いローカル訳文による上書きを防ぐとともに、字幕の訳文更新をキャッシュ済みの全会話ページへ反映するようにしました。
- **NTFS MFT スキャン堅牢化とクロスプラットフォーム修正**: Windows プレイヤー音声スキャンにおける NTFS MFT の fixup 検証（512 バイト USA ストライド）、クラスタサイズデコード、拡張レコード処理を堅牢化し、非 Linux 環境での `profile_delete` におけるパス修飾のビルド不具合を修正しました。

**Full Changelog / 完整变更 / 変更履歴** · [0.5.8...0.5.9](https://github.com/Dreaminko/VRCS/compare/0.5.8...0.5.9)

## [0.5.8] - 2026-12-21

#### Features & Improvements

- **Signed macOS in-app auto-updates**: Enabled signed in-app auto-updates (`.app.tar.gz`) for `/Applications/VRCS.app` installations on macOS alongside updated macOS updater and Nightly documentation.
- **Safety confirmations, undo toasts & discard guards**: Added a shared confirmation hook and `UndoToast` across destructive desktop actions (conversations, translation routes, presets, card templates, and settings) and an unsaved-changes discard guard in settings dialogs.
- **Responsive layout, visual system & localization**: Added an adaptive overflow menu to the bottom dock with canonical responsive breakpoints, introduced a shared `EmptyState` primitive and unified lazy-loading fallbacks, expanded semantic theme tokens and `--z-*` layering tokens with automated style checks, localized settings search keywords and remaining hardcoded strings, and hid the redundant scrollbar on the settings scroll region.
- **Core async & desktop performance**: Enabled bounded concurrent segmented ASR uploads with ordered event delivery; offloaded local Llama registry I/O, model download/activation, and macOS/Linux desktop vision image encoding to blocking worker threads; ran capability and catalog probes concurrently while skipping no-auth probes and batching keyring lookups; isolated high-frequency workspace state into external stores; virtualized Learning Inbox rows; and lazy-loaded `SelectionAiPopover` and `ChangelogDialog`.

#### Bug Fixes & Reliability

- **Inline search & dictionary recovery**: Added per-domain inline error banners and retry controls in Global Search and the Dictionary Popover.
- **Vision, OCR & local model panel stability**: Improved Vision and OCR loading states, retry behavior, error handling, and busy gating; added a shared `LocalPanelStatusGate` with async status recovery across local ASR, translation, and Llama panels; and added a configuration and environment variable reference with automated drift checks.

---

#### 新功能与体验优化

- **macOS 签名应用内自动更新**：为 macOS 上 `/Applications/VRCS.app` 安装版启用带签名的应用内自动更新（`.app.tar.gz`），并同步更新 macOS 自动更新与 Nightly 文档说明。
- **操作确认、撤销提示与未保存离开保护**：为会话、翻译路由、预设、卡片模板与设置等破坏性操作引入统一的确认机制与 `UndoToast` 撤销提示，并在设置弹窗中新增未保存修改的放弃确认保护。
- **响应式布局、视觉令牌与本地化完善**：为底部工具栏新增窄屏自适应溢出菜单并统一响应式断点，引入共享 `EmptyState` 组件与统一的懒加载占位，扩展语义化主题变量与 `--z-*` 层级令牌并加入样式守护检查，完成设置搜索关键词与残留硬编码文案的本地化，并隐藏设置滚动区域多余滚动条。
- **核心异步与桌面端性能优化**：为分段语音识别实现有界并发上传与有序事件投递；将本地 Llama 注册表文件校验、模型下载与激活以及 macOS/Linux 视觉截图编码移至阻塞线程池；并发执行能力与模型目录探测、跳过免鉴权探测并合并钥匙串状态查询；将高频工作区状态隔离至外部存储，为学习收件箱列表启用虚拟滚动，并懒加载 `SelectionAiPopover` 与 `ChangelogDialog`。

#### 问题修复与稳定性

- **全局搜索与词典独立报错重试**：为全局搜索各分区及词典弹窗新增独立的局部错误提示与重试操作。
- **视觉、OCR 与本地模型面板可靠性**：改进视觉与 OCR 窗口的加载态、重试逻辑、错误处理与忙碌状态门控；为本地 ASR、翻译及 Llama 面板引入共享 `LocalPanelStatusGate` 与异步状态恢复；并新增带漂移检测的配置与环境变量参考文档。

---

#### 新機能と改善

- **macOS 署名付きアプリ内自動アップデート**: macOS の `/Applications/VRCS.app` インストール向けに署名付きアプリ内自動アップデート（`.app.tar.gz`）を有効化し、macOS アップデーターおよび Nightly ドキュメントを更新しました。
- **破壊的操作の確認・元に戻すトースト・未保存破棄ガード**: 会話・翻訳ルート・プリセット・カードテンプレート・各種設定の破壊的操作に共通の確認フローと `UndoToast` を追加し、設定ダイアログへ未保存変更の破棄確認ガードを導入しました。
- **レスポンシブレイアウト・デザインシステム・ローカライズ強化**: 下部ドックに幅に応じたオーバーフローメニューと統一ブレークポイントを追加し、共通 `EmptyState` コンポーネントと遅延読み込みフォールバックを整備しました。あわせてセマンティックテーマトークンと `--z-*` レイヤートークンおよびスタイルチェックを拡張し、設定検索キーワードとハードコード文字列をローカライズし、設定スクロール領域の不要なスクロールバーを非表示にしました。
- **コア非同期処理とデスクトップ描画の高速化**: 分割 ASR アップロードを順序保証付きの制限並列実行に改善し、ローカル Llama レジストリ I/O・モデルダウンロード／有効化・macOS/Linux ビジョン画像エンコードをブロッキングワーカーへオフロードしました。さらに機能・カタログプローブの並列化、認証不要プローブのスキップとキーリング状態の一括照会、高頻度ワークスペース状態の外部ストア分離、学習インボックスの仮想スクロール、`SelectionAiPopover` と `ChangelogDialog` の遅延読み込みを実装しました。

#### 不具合修正と安定性

- **検索・辞書のドメイン別エラー表示と再試行**: グローバル検索の各ドメインおよび辞書ポップオーバーにインラインエラー表示と再試行ボタンを追加しました。
- **ビジョン・OCR・ローカルモデルパネルの信頼性向上**: ビジョンと OCR ウィンドウの読み込み状態・再試行・エラー処理・ビジー制御を改善し、ローカル ASR・翻訳・Llama パネルへ共通の `LocalPanelStatusGate` と非同期状態復旧を導入しました。あわせてドリフトテスト付きの設定・環境変数リファレンスを追加しました。

**Full Changelog / 完整变更 / 変更履歴** · [0.5.7...0.5.8](https://github.com/Dreaminko/VRCS/compare/0.5.7...0.5.8)

## [0.5.7] - 2026-12-20

#### Bug Fixes & Improvements

- **macOS software update checks**: Enabled in-app stable update checking for official macOS releases via `latest.json` with download-source mirror fallback while keeping manual `.dmg` upgrades, added macOS-specific upgrade guidance, and stopped mislabeling non-development builds as development builds.
- **Local OCR model panel feature gating**: Hid the local PP-OCRv6 model panel in Local Models when the OCR feature switch is disabled and preserved structured Core API errors instead of showing a generic connection error.

---

#### 问题修复与体验改进

- **macOS 软件更新检查**：为 macOS 正式安装版启用基于 `latest.json` 的应用内稳定版更新检查（支持下载源镜像回退），保留手动 `.dmg` 升级流程并补充 macOS 专属升级引导，同时修复正式构建被误提示为开发版本的问题。
- **本地 OCR 模型面板功能开关同步**：当系统设置中关闭 OCR 功能开关时在「本地模型」页面隐藏本地 PP-OCRv6 面板，并在模型请求失败时保留后端结构化错误信息，避免将其误报为网络连接异常。

---

#### 不具合修正と改善

- **macOS ソフトウェア更新確認**: 正式版 macOS ビルドでダウンロードソースのミラーフォールバックに対応した `latest.json` によるアプリ内安定版更新確認を有効化し、手動 `.dmg` 更新案内を追加するとともに、非開発ビルドが開発ビルドとして誤表示される不具合を修正しました。
- **ローカル OCR モデルパネルの機能スイッチ連動**: OCR 機能スイッチが無効な場合は「ローカルモデル」画面からローカル PP-OCRv6 パネルを非表示にし、API エラー時に接続エラーへ一律置換せず構造化エラーを表示するようにしました。

**Full Changelog / 完整变更 / 変更履歴** · [0.5.6...0.5.7](https://github.com/Dreaminko/VRCS/compare/0.5.6...0.5.7)

## [0.5.6] - 2026-12-20

#### Features & Improvements

- **macOS support & native desktop integration**: Added full macOS support including event-driven Core Audio capture with a lock-free SPSC ring, Metal local runtime & GPU labels, Keychain credential storage, macOS VRChat / Obelisk (`fexdarwin`) process discovery and log watching, VRChat player audio & chatbox capture (with kernel-level `BIOCSETF` Photon UDP filtering), concurrent display capture, native `Cmd` shortcuts, compact lock, Liquid Glass app/tray icons, bundle channel detection, and DMG packaging, alongside localized native menu bar and tray actions.
- **Global search transitions & UI responsiveness**: Eliminated global search flicker on query/filter changes by keeping existing async results visible while refreshing and adding smooth WAAPI height and content transitions; virtualized live subtitles and the learning source browser, isolated live subtitle state into `useSyncExternalStore`, lazy-loaded global search and VR bridges, paused hidden settings polls, and emitted incremental catalog delta events.
- **Database, search & core performance**: Added SQLite v18 expression indexes for speaker/language filters, a short-token inverted index for CJK and prefix subtitle search, speaker/language facet summary tables, single-pass conversation preview scans, adaptive batch deletion, summary-only learning list responses with an item detail endpoint, concurrent manual subtitle translation, overlapped pipeline startup (`tokio::join!`), offloaded config persistence, and single-flight/SWR OpenRouter catalog caching.
- **VR Overlay Vulkan & rendering optimizations**: Unified `VulkanPainter` onto `XrRuntime`'s OpenXR Vulkan device, coalesced dirty glyph atlas uploads, and added indexed lookup maps with time-based caption eviction.

#### Bug Fixes & Security

- **MCP & glossary security hardening**: Enforced `allow_read` across MCP resources, subscriptions, prompts, and notifications; enforced protected settings on ancestor resets and after deserialization; and blocked remote glossary subscription redirects to loopback addresses.
- **Stability & cross-platform fixes**: Boxed settings change plan and profile mutation futures to prevent Windows stack overflows, released capture mutexes across async startup/shutdown, decoupled read-only settings and VRCX probes from `config_control`, rejected unsupported Meta modifiers in Linux shortcut bindings, fixed macOS network helper socket path and inherited `O_NONBLOCK` handling, and modularized core, VR overlay, and desktop codebases with a layered frontend boundary CI check.

---

#### 新功能与体验优化

- **macOS 完整支持与原生桌面集成**：新增完整 macOS 平台支持，涵盖事件驱动的 Core Audio 音频采集与无锁 SPSC 环形缓冲、Metal 本地运行时与 GPU 标识、系统钥匙串凭据存储、VRChat / Obelisk（`fexdarwin`）进程识别与日志监听、玩家音频与 Chatbox 采集（支持内核级 `BIOCSETF` Photon UDP 过滤）、并发屏幕采集、原生 `Cmd` 快捷键、精简模式锁定、Liquid Glass 图标、渠道检测与 DMG 打包，并新增多语言原生菜单栏与托盘操作。
- **全局搜索过渡动画与界面响应优化**：修复全局搜索在输入或筛选变更时的整框闪烁问题，刷新期间保留现有异步结果并为搜索框高度与内容变化加入平滑 WAAPI 过渡动画；同步实现实时字幕列表与学习来源浏览器的虚拟滚动，将实时字幕状态隔离至 `useSyncExternalStore`，懒加载全局搜索弹窗与 VR 桥接，暂停后台隐藏设置的轮询，并为会话目录引入增量变更事件。
- **数据库、检索与核心性能优化**：新增 SQLite v18 说话人／语言筛选表达式索引、面向中日韩与前缀检索的短词倒排索引、说话人／语言聚合统计表、单遍扫描会话预览、自适应批量清理、学习列表摘要接口与详情端点、手动多目标并发字幕翻译、流水线并发启动（`tokio::join!`）、后台线程池配置落盘以及 OpenRouter 模型目录的单飞去重与 SWR 缓存。
- **VR 遮罩 Vulkan 与渲染优化**：将 `VulkanPainter` 统一复用 `XrRuntime` 的 OpenXR Vulkan 设备，合并字形图集脏区上传，并为字幕条目加入索引查找与基于时间的自动清理。

#### 问题修复与安全加固

- **MCP 与术语表安全加固**：在 MCP 资源、订阅、提示词与通知中严格校验 `allow_read` 权限，在祖先节点重置及反序列化后强制保护受限设置项，并拦截远程术语表订阅向回环地址的重定向。
- **稳定性与跨平台修复**：在 `vrcs-core` 中对设置变更计划与配置修改 Future 进行堆装箱以防止 Windows 栈溢出，在异步启停阶段释放采集锁，将只读设置与 VRCX 探测从 `config_control` 解耦，拒绝 Linux 快捷键绑定中不受支持的 Meta 修饰键，修复 macOS 网络辅助进程 socket 路径过长与继承 `O_NONBLOCK` 标志问题；同时完成了核心服务、VR 遮罩与桌面端的模块化拆分及前端分层边界 CI 检查。

---

#### 新機能と改善

- **macOS フル対応とネイティブデスクトップ統合**: イベント駆動の Core Audio キャプチャとロックフリー SPSC リング、Metal ローカルランタイム・GPU 表示、Keychain 資格情報保存、macOS 版 VRChat / Obelisk（`fexdarwin`）プロセス検出とログ監視、プレイヤー音声・Chatbox キャプチャ（カーネルレベル `BIOCSETF` Photon UDP フィルター対応）、並列ディスプレイキャプチャ、`Cmd` ショートカット、コンパクトロック、Liquid Glass アイコン、チャネル判定および DMG パッケージングに対応し、ローカライズされたネイティブメニューバー・トレイ操作を追加しました。
- **グローバル検索アニメーションと UI 応答性の改善**: クエリ・フィルター変更時のグローバル検索ポップオーバーのちらつきを解消し、再取得中も既存結果を維持しつつ WAAPI による滑らかな高さ・コンテンツ遷移アニメーションを追加しました。あわせてライブ字幕一覧と学習ソースブラウザーの仮想化、`useSyncExternalStore` によるライブ字幕状態の分離、グローバル検索・VR ブリッジの遅延読み込み、非表示設定のポーリング停止、カタログ差分イベントの配信を実装しました。
- **データベース・検索・コア処理の高速化**: SQLite v18 の話者／言語フィルター式インデックス、CJK・前方一致検索向け短トークン転置インデックス、話者／言語ファセット集計テーブル、単一パスでの会話プレビュー走査、適応型バッチ削除、学習一覧サマリー API と詳細エンドポイント、手動翻訳の並列実行、`tokio::join!` によるパイプライン起動の並列化、設定保存のブロッキングプールオフロード、OpenRouter カタログのシングル・フライト重複排除および SWR キャッシュを追加しました。
- **VR オーバーレイ Vulkan・描画最適化**: `VulkanPainter` を `XrRuntime` の OpenXR Vulkan デバイスへ統合し、グリフアトラスのダーティ領域アップロードを統合したほか、インデックス検索と時間ベースの字幕破棄を導入しました。

#### 不具合修正とセキュリティ強化

- **MCP・用語集のセキュリティ強化**: MCP のリソース・購読・プロンプト・通知全体で `allow_read` 権限チェックを徹底し、上位ノードのリセット時およびデシリアライズ後も保護設定を維持するようにしたほか、リモート用語集購読のループバックアドレスへのリダイレクトをブロックしました。
- **安定性とクロスプラットフォーム修正**: Windows でのスタックオーバーフローを防ぐため `vrcs-core` の設定変更計画とプロファイル更新 Future をボックス化し、非同期起動／停止中のキャプチャミューテックス解放、読み取り専用設定・VRCX プローブの `config_control` からの分離、Linux ショートカットでの未対応 Meta 修飾キー拒否、macOS ネットワークヘルパーのソケットパス長および `O_NONBLOCK` 継承不具合を修正しました。あわせてコア・VR オーバーレイ・デスクトップのモジュール分割とフロントエンドレイヤー境界 CI チェックを導入しました。

**Full Changelog / 完整变更 / 変更履歴** · [0.5.5...0.5.6](https://github.com/Dreaminko/VRCS/compare/0.5.5...0.5.6)

## [0.5.5] - 2026-12-17

#### Features & Improvements

- **Customizable VR wrist menu & opacity**: Added customizable wrist menu quick-action items (1–10 actions with drag-and-drop ordering, default reset, and new toggles for **UniText**, **Mute sync**, **Auto translate**, **OCR**, **Vision**, and **Layout edit**) along with adjustable menu opacity (10%–100%) featuring live preview in desktop VR Overlay settings and direct controls in the VR Dashboard.
- **Dedicated wrist menu panel surface**: Widened the wrist menu capsule surface, separated the expanded panel into its own overlay surface for independent layout and immediate navigation updates, and enhanced the VR Preview window with wrist menu item and opacity controls.
- **Custom system font**: Added a **Custom font** option in System settings to search and apply installed system fonts (or a custom font family) with pre-paint persistence, instant synchronization to VR Overlay GPU text rendering, cached font enumeration, and virtualized dropdown scrolling.
- **Player rules & scope UI**: Moved the player transcription scope switch (**Everyone** / **Allowlist only**) into the collapsible **Filter rules** menu with animated segmented controls and concise summary chips, and tightened English UI copy.

#### Bug Fixes

- **World transition roster cleanup**: Fixed stale player roster entries and delayed packets from departed rooms persisting across world transitions or same-instance rejoins in player audio capture.

---

#### 新功能与体验优化

- **自定义 VR 手腕菜单与透明度**：支持自定义手腕菜单快捷操作（1–10 项，支持拖拽排序、恢复默认，以及新增 **UniText**、**静音同步**、**自动翻译**、**OCR**、**视觉问答**、**布局编辑** 等快捷开关），并在桌面端 VR 遮罩设置（支持拖动滑块实时预览）与 VR 仪表盘中新增菜单透明度调节（10%–100%）。
- **独立手腕展开面板图层**：加宽手腕菜单胶囊表面并将展开面板拆分为独立的遮罩图层，支持界面导航即时刷新，同时在 VR 预览工具中同步增强菜单项与透明度调节。
- **自定义系统字体**：在系统设置中新增 **自定义字体**，支持搜索并应用已安装系统字体或自定义字体名称，启动首帧即生效并实时同步至 VR 遮罩 GPU 文本渲染；同时为系统字体枚举加入缓存、按需加载与下拉列表虚拟滚动优化。
- **说话人识别范围与规则面板优化**：将 **识别范围**（所有人 / 仅白名单）切换移入可折叠的 **筛选规则** 菜单，加入平滑分段指示器动画并精简摘要标签文案。

#### 问题修复

- **世界切换成员列表清理**：修复玩家音频采集在切换世界或重进同一房间实例时，已离开房间的延迟数据包与旧成员列表残留的问题。

---

#### 新機能と改善

- **VR 手首メニューのカスタマイズと不透明度調整**: 手首メニューのクイック操作（1〜10 項目、ドラッグ並び替え、既定値リセット、および **UniText**・**ミュート同期**・**自動翻訳**・**OCR**・**ビジョン**・**レイアウト編集** のトグル追加）と不透明度設定（10%〜100%）に対応し、デスクトップ設定でのドラッグ中リアルタイムプレビューと VR ダッシュボードからの直接調整を追加しました。
- **手首メニューパネルの専用オーバーレイ分離**: 手首メニューのカプセル面を拡張し、展開パネルを独立したオーバーレイサーフェスへ分離してナビゲーション時の即時再描画に対応するとともに、VR プレビューでのメニュー項目・不透明度操作を強化しました。
- **カスタムシステムフォント**: システム設定に **カスタムフォント** を追加し、インストール済みフォントの検索・選択や任意のフォント名指定に対応しました。起動時の初回描画から反映され、VR オーバーレイの GPU テキスト描画にも即時同期されるほか、フォント列挙のキャッシュ・オンデマンド読み込み・仮想スクロールにも対応しています。
- **認識範囲スイッチとルール UI の整理**: 文字起こし対象の切り替え（全員 / 許可リストのみ）を折りたたみ可能な **フィルタールール** 内へ移動し、セグメント切替アニメーションと要約チップ表示を洗練しました。

#### 不具合修正

- **ワールド移動時のプレイヤー一覧クリーンアップ**: プレイヤー音声キャプチャにおいて、ワールド移動や同一インスタンスへの再参加時に退出済みルームの遅延パケットや古いメンバー情報が残る不具合を修正しました。

**Full Changelog / 完整变更 / 変更履歴** · [0.5.4...0.5.5](https://github.com/Dreaminko/VRCS/compare/0.5.4...0.5.5)

## [0.5.4] - 2026-12-15

#### Features & Improvements

- **Global search palette**: Added a unified search bar in the titlebar to quickly search conversations, subtitles with filters, learning cards, dictionary entries, and settings.
- **Conversation hover previews & AI summaries**: Added hover preview cards and AI-generated summaries for conversations in the sidebar, along with scroll edge fade effects.
- **Glossary v2 overhaul**: Upgraded the glossary schema and editor to support multi-language targets, aliases, bidirectional rules, conflict inspection, and seamless ASR hot-reloading without restarting audio capture.
- **VR overlay & localization**: Enabled microphone subtitles by default in VR headset and wrist views, and completed localization across VR overlay labels, installers, and desktop UI copy.

#### Bug Fixes

- **Retranslation sync & performance**: Synced retranslated subtitles in real time across desktop and VR overlays, and improved rendering performance for global search, glossary tables, and the conversation sidebar.

---

#### 新功能与体验优化

- **全局搜索面板**：在标题栏新增统一搜索入口，支持快速检索历史会话、带条件筛选的字幕记录、学习卡片、词典释义与系统设置。
- **会话悬停预览与 AI 摘要**：为侧边栏会话新增悬停预览卡片与 AI 自动摘要功能，并优化列表滚动边缘渐隐效果。
- **术语表 v2 升级**：重构术语表数据结构与编辑器，支持多语言目标词、别名、双向规则、冲突检查，以及无需重启音频采集的语音识别热更新。
- **VR 遮罩与多语言完善**：在头显与手腕面板默认开启麦克风字幕，并补全 VR 遮罩、安装包及桌面端界面的本地化文本。

#### 问题修复与性能优化

- **重译同步与性能优化**：修复字幕重译后桌面端与 VR 遮罩未同步更新存储结果的问题，并优化全局搜索、术语表与会话侧边栏的渲染及滚动性能。

---

#### 新機能と改善

- **グローバル検索パレット**: タイトルバーに統合検索バーを追加し、会話・フィルター付き字幕履歴・学習カード・辞書・設定を素早く検索できるようにしました。
- **会話ホバープレビューと AI 要約**: サイドバーの会話一覧にホバープレビューカードと AI 要約を追加し、スクロール端のフェード表示にも対応しました。
- **用語集 v2 刷新**: 用語集のスキーマとエディターを刷新し、多言語訳・別名・双方向ルール・競合確認のほか、音声キャプチャを再起動しない ASR コンテキストのホットリロードに対応しました。
- **VR オーバーレイと多言語対応**: VR ヘッドセットおよび手首表示でマイク字幕を既定で有効化し、VR オーバーレイ・インストーラー・デスクトップ UI のローカライズを拡充しました。

#### 不具合修正とパフォーマンス改善

- **再翻訳の同期と描画最適化**: 字幕の再翻訳結果がデスクトップと VR オーバーレイ間で即時反映されるよう修正し、グローバル検索・用語集テーブル・会話サイドバーの描画とスクロール性能を改善しました。

**Full Changelog / 完整变更 / 変更履歴** · [0.5.3...0.5.4](https://github.com/Dreaminko/VRCS/compare/0.5.3...0.5.4)

## [0.5.3] - 2026-12-14

#### Features & Improvements

- **Built-in Index-Translate profile**: Added Index-Translate as a ready-to-use built-in translation profile in API Management with no manual configuration required.
- **Chatbox & OSC split sending**: Added over-limit message splitting with an adjustable chunk interval (2–60 s) in Connection Settings, along with multi-part preview in the Chatbox composer.
- **Stability & architecture**: Streamlined internal provider and ASR modules, and fixed Linux packaging and lint checks.

---

#### 新功能与体验优化

- **内置 Index-Translate 翻译服务**：在 API 管理中内置开箱即用的 Index-Translate 翻译配置，无需手动添加即可直接使用。
- **Chatbox 与 OSC 超长消息分段发送**：在连接设置中新增超长消息自动分段发送与分段切换间隔设置（2–60 秒），并在 Chatbox 输入区支持分段预览。
- **稳定性与架构优化**：精简供应商与语音识别模块结构，并修复 Linux 打包与代码检查问题。

---

#### 新機能と改善

- **Index-Translate の組み込み対応**: API 管理に組み込みの Index-Translate 翻訳プロファイルを追加し、手動設定なしですぐに利用できるようにしました。
- **Chatbox・OSC の分割送信対応**: 接続設定に文字数超過時の自動分割送信と分割送信間隔（2〜60秒）の設定を追加し、Chatbox 入力欄でも分割プレビューに対応しました。
- **安定性と内部構造の改善**: プロバイダーおよび音声認識モジュールの構成を整理し、Linux パッケージ検証および Lint の問題を修正しました。

**Full Changelog / 完整变更 / 変更履歴** · [0.5.2...0.5.3](https://github.com/Dreaminko/VRCS/compare/0.5.2...0.5.3)

## [0.5.2] - 2026-12-13

#### Dependency Upgrades & Improvements

- **Event-driven Windows audio device monitoring (`wasapi` 0.28)**: Switched Windows default audio device tracking from 1-second polling to `DeviceEventCallbacks`, enabling instant reaction to default microphone/playback device changes without periodic polling overhead.
- **Native VR GPU text truncation & graphics updates (`cosmic-text` 0.19, `taffy` 0.16, `resvg` 0.51, `png` 0.18)**: Replaced custom ellipsis truncation in the VR GPU UI with `cosmic-text`'s native `Ellipsize` support and updated layout, SVG, and PNG rendering crates.
- **SIMD Base64 & lighter archive/database core (`base64` 0.23, `zip` 9, `rusqlite` 0.44, `sha2` 0.11, `libloading` 0.9)**: Enabled SIMD-accelerated Base64 encoding on x86_64 and AArch64 NEON, switched Yomitan dictionary and Qwen runtime ZIP validation to metadata-only entry inspection (`by_index_data`), and consolidated shared hex/Base64 helpers in `vrcs-core`.
- **Stricter updater verification & platform crate upgrades (`tauri-plugin-updater`, `ashpd` 0.14, `openxr` 0.23.0, `secret-service` 6.0.0)**: Added explicit handling for `SignedVersionMismatch` and `MissingSignedVersion` update errors, updated Linux screenshot/global-shortcut portal integrations, and upgraded networking/service crates (`tower-http` 0.7, `tokio-tungstenite` 0.30, `mdns-sd` 0.22.1, `whatlang` 0.18, `webview2-com` 0.39.1) on Rust `1.100.1`.
- **React 19.3 (`useEffectEvent`), Vite 8 & TypeScript 7**: Upgraded the desktop frontend to React 19.3 (adopting `useEffectEvent` in event stream, session, OCR, and VR bridge hooks to eliminate manual handler-ref sync and avoid redundant re-subscriptions), Tauri 2.13, i18next 27.2 / react-i18next 18.0, Vite 8.4 (Rolldown bundling), TypeScript 7.0 (`verbatimModuleSyntax` & `erasableSyntaxOnly`), and Node 26 in CI/release workflows.
- **Local SVG provider icons (removed `@lobehub/icons`)**: Replaced `@lobehub/icons` with lightweight local SVG brand components, reducing third-party package footprint and frontend bundle overhead.

#### Bug Fixes & Improvements

- **Standard Traditional Chinese prompt guidance**: Refined the Traditional Chinese guidance shared by translation and vision OCR prompts to specify Standard Traditional Chinese (Mandarin, preferring Taiwan phrasing) and disallow Cantonese vocabulary, grammar, or colloquialisms.

#### Documentation & Notices

- **READMEs, core guide & third-party notices**: Updated multi-language READMEs, `core/README.md`, and `docs/THIRD_PARTY_NOTICES.md` to document local GGUF models, GPU selection, the built-in MCP server, OpenAI-compatible segmented ASR, and `ferrous-opencc` / `vrchat-output-log` notices.

---

#### 依赖升级与底层优化

- **Windows 默认音频设备事件驱动监听（`wasapi` 0.28）**：将 Windows 默认音频设备变更检测由每秒轮询切换为基于 `DeviceEventCallbacks` 的事件回调，在切换默认麦克风或播放设备时可即时响应重连，减少周期性轮询开销。
- **VR GPU 界面原生文本省略与图形依赖升级（`cosmic-text` 0.19、`taffy` 0.16、`resvg` 0.51、`png` 0.18）**：使用 `cosmic-text` 原生 `Ellipsize` 替代手写文本截断逻辑，并升级排版布局、SVG 矢量渲染与 PNG 编解码依赖。
- **SIMD Base64 编码与更轻量的压缩包／数据库核心（`base64` 0.23、`zip` 9、`rusqlite` 0.44、`sha2` 0.11、`libloading` 0.9）**：在 x86_64 与 AArch64 NEON 平台启用 SIMD 加速 Base64 编码；Yomitan 词典导入与 Qwen 运行时校验改用仅读取元数据的 `by_index_data` 检查 ZIP 条目；同时在 `vrcs-core` 中统一了十六进制与 Base64 辅助实现。
- **更严格的更新签名校验与跨平台组件升级（`tauri-plugin-updater`、`ashpd` 0.14、`openxr` 0.23.0、`secret-service` 6.0.0）**：新增对 `SignedVersionMismatch` 与 `MissingSignedVersion` 更新校验错误的分类处理，升级 Linux 截图与全局快捷键 Portal 适配，并将工具链与网络／运行依赖更新至 Rust `1.100.1`、`tower-http` 0.7、`tokio-tungstenite` 0.30、`mdns-sd` 0.22.1、`whatlang` 0.18 与 `webview2-com` 0.39.1。
- **React 19.3（`useEffectEvent`）、Vite 8 与 TypeScript 7**：桌面端升级至 React 19.3，在核心事件流、会话管理、OCR 与 VR 桥接 Hook 中采用 `useEffectEvent` 移除手动 ref 同步样板代码并避免不必要的副作用重订阅；同步升级 Tauri 2.13、i18next 27.2 / react-i18next 18.0、Vite 8.4（基于 Rolldown 打包）、TypeScript 7.0（启用 `verbatimModuleSyntax` 与 `erasableSyntaxOnly` 严格类型约束）以及 CI／发布工作流的 Node 26 环境。
- **本地化 SVG 供应商图标（移除 `@lobehub/icons`）**：使用轻量本地 SVG 品牌组件替代 `@lobehub/icons`，降低第三方依赖体积与前端打包开销。

#### 问题修复与体验改进

- **繁体中文提示词标准用语约束**：优化翻译与视觉 OCR 共用的繁体中文提示词引导，明确要求使用标准繁体中文（国语／台湾惯用表达）并避免混入粤语词汇、语法或口语表达。

#### 文档与声明更新

- **说明文档与第三方声明同步**：更新多语言 README、`core/README.md` 与 `docs/THIRD_PARTY_NOTICES.md`，补充自定义本地 GGUF 模型、GPU 选择、内置 MCP 服务、OpenAI 兼容分段语音识别以及 `ferrous-opencc` / `vrchat-output-log` 的开源声明。

---

#### 依存関係の更新と改善

- **Windows 既定オーディオデバイスのイベント駆動監視（`wasapi` 0.28）**: Windows の既定オーディオデバイス変更検知を 1 秒ごとのポーリングから `DeviceEventCallbacks` ベースへ切り替え、デバイスの切り替えを即時に検知して不要な定期ポーリングをなくしました。
- **VR GPU UI のネイティブ省略表示と描画クレート更新（`cosmic-text` 0.19、`taffy` 0.16、`resvg` 0.51、`png` 0.18）**: VR GPU UI の独自省略処理を `cosmic-text` のネイティブ `Ellipsize` に置き換え、レイアウト・SVG・PNG 描画関連クレートを更新しました。
- **SIMD 対応 Base64 と軽量なアーカイブ／DB コア（`base64` 0.23、`zip` 9、`rusqlite` 0.44、`sha2` 0.11、`libloading` 0.9）**: x86_64 および AArch64 NEON 環境で SIMD 高速化された Base64 エンコードを有効化し、Yomitan 辞書インポートと Qwen ランタイム展開でメタデータのみを参照する `by_index_data` による ZIP 検証へ移行し、`vrcs-core` の共通ヘルパーを整理しました。
- **アップデータ署名検証の強化とプラットフォームクレート更新（`tauri-plugin-updater`、`ashpd` 0.14、`openxr` 0.23.0、`secret-service` 6.0.0）**: `SignedVersionMismatch` と `MissingSignedVersion` エラーの明示的な分類処理を追加し、Linux のスクリーンショット／グローバルショートカットポータル連携や各種通信・ランタイムクレート（`tower-http` 0.7、`tokio-tungstenite` 0.30、`mdns-sd` 0.22.1、`whatlang` 0.18、`webview2-com` 0.39.1）を Rust `1.100.1` に合わせて更新しました。
- **React 19.3（`useEffectEvent`）・Vite 8・TypeScript 7 への移行**: フロントエンドを React 19.3 へ更新して各種フックに `useEffectEvent` を導入し、手動の ref 同期や不要な再購読を削減しました。あわせて Tauri 2.13、i18next 27.2 / react-i18next 18.0、Vite 8.4（Rolldown ベースバンドル）、TypeScript 7.0（`verbatimModuleSyntax` / `erasableSyntaxOnly` 有効化）、CI／リリースワークフローの Node 26 へ更新しました。
- **プロバイダーアイコンのローカル SVG 化（`@lobehub/icons` を削除）**: `@lobehub/icons` を軽量のローカル SVG コンポーネントへ置き換え、外部依存とフロントエンドバンドル負荷を削減しました。

#### 不具合修正と改善

- **標準繁体字中国語プロンプトの調整**: 翻訳とビジョン OCR で共有する繁体字中国語向けプロンプト案内を更新し、標準的な繁体字中国語（国語・台湾の自然な表現）を徹底し、広東語の語彙・文法・口語表現を混ぜないよう明記しました。

#### ドキュメントとライセンス表記

- **README・コアガイド・サードパーティ表記の更新**: 各言語版 README、`core/README.md`、`docs/THIRD_PARTY_NOTICES.md` を更新し、カスタムローカル GGUF モデル、GPU 選択、内蔵 MCP サーバー、OpenAI 互換分割 ASR、および `ferrous-opencc` / `vrchat-output-log` の表記を反映しました。

**Full Changelog / 完整变更 / 変更履歴** · [0.5.1...0.5.2](https://github.com/Dreaminko/VRCS/compare/0.5.1...0.5.2)

## [0.5.1] - 2026-12-13

#### Features & Improvements

- **Compact subtitle window lock, position memory & font stepper**: Added a configurable Windows click-through lock for the compact subtitle window (with a clickable toolbar toggle, **Subtitle window lock shortcut** configuration in System settings, and automatic reset on window minimize or exit), remembered the compact window position across mode switches, and redesigned the subtitle font size menu as a centered numeric stepper.
- **Optional idle unloading for Qwen ASR and local OCR**: Added **Keep model loaded while idle** for managed Qwen ASR (while keeping sessions reconnectable after idle unload) and **Keep local OCR loaded while idle** for local OCR so local models can remain in memory during long pauses.
- **VR Overlay thumbstick drag depth**: Added controller thumbstick up/down distance adjustment along the pointing ray while dragging VR overlay panels.
- **Traditional Chinese localization & phrasing**: Added Traditional Chinese (Taiwan/Hong Kong) phrasing guidance to translation and vision OCR prompts, matched Chinese system locales by script (`zh-Hant` / `zh-Hans`), and added a dedicated Traditional Chinese UI font stack.

#### Bug Fixes & Improvements

- **Floating live Chatbox & scroll preservation**: Floated the live Chatbox composer over the subtitle scroll region without shrinking the viewport, passed surrounding pointer events through to the conversation, and preserved scroll positions across current and past conversations.
- **Text selection boundaries**: Restricted text selection to selectable content (subtitles, dictionary entries, learning cards, diagnostics, and error messages) and form inputs instead of UI chrome or placeholder text.
- **Local OCR download cleanup**: Flushed pending file writes and removed temporary download files on every error path so failed attempts cannot corrupt subsequent retries.

---

#### 新功能与体验优化

- **精简字幕窗口锁定、位置记忆与字号步进器**：在 Windows 下为精简字幕窗口新增可配置的鼠标穿透锁定（支持标题栏锁定按钮点击切换、系统设置中的 **字幕窗口锁定快捷键**，以及最小化或退出精简模式时自动解锁），支持跨模式记忆精简窗口位置，并将字号弹出菜单重构为居中数字步进器。
- **Qwen ASR 与本地 OCR 空闲保持加载开关**：为托管 Qwen ASR 新增 **空闲时保持模型加载** 开关（并在空闲卸载后保持会话可重连），为本地 OCR 新增 **空闲时保持本地 OCR 模型加载** 开关，方便在长时间无语音或未扫描时保留模型在内存中；同时优化了 Qwen 开关的整行布局与提示文案。
- **VR 遮罩摇杆调节拖动距离**：在 VR 中按住握持键拖动面板时，支持上下推动手柄摇杆沿射线方向调节面板远近。
- **繁体中文提示词与界面匹配优化**：在翻译与视觉 OCR 提示词中加入台湾/香港用语习惯及严格繁体中文输出引导；桌面端支持按文字变体识别繁/简体中文系统语言并新增繁体中文界面字体栈。

#### 问题修复与体验改进

- **悬浮实时 Chatbox 与滚动位置保持**：将主视图实时 Chatbox 悬浮覆盖在滚动区域之上，使周边区域点击/滚轮穿透至对话列表，并保持切换历史会话及收起展开输入框时的阅读滚动位置。
- **文本选择边界优化**：默认禁止选中非内容区界面元素与占位提示文案，仅允许选中字幕、词典释义、学习卡片、诊断信息、错误详情与输入框等可复制内容。
- **本地 OCR 下载失败清理**：在下载出错的各路径上先刷新待写入数据再删除临时文件，避免失败尝试的延迟写入影响后续重试。

---

#### 新機能と改善

- **コンパクト字幕ウィンドウのロック・位置記憶・文字サイズステッパー**: Windows 向けにクリックスルーロック（タイトルバーのトグルボタン、システム設定の **字幕ウィンドウをロックするショートカット**、最小化や終了時の自動解除）を追加し、ウィンドウ位置を記憶するようにしたほか、文字サイズメニューを中央配置の数値ステッパーへ刷新しました。
- **Qwen ASR とローカル OCR の待機中メモリ保持オプション**: マネージド Qwen ASR に **待機中もモデルを読み込んだままにする**（およびアイドルアンロード後の再接続維持）、ローカル OCR に **待機中もローカル OCR モデルを読み込んだままにする** を追加し、長時間の無音・未スキャン時もモデルをメモリに保持できるようにしました。
- **VR オーバーレイのスティック距離調整**: VR でパネルを掴んで移動する際、コントローラーのスティック上下でレイ方向の奥行きを調整できるようにしました。
- **繁体字中国語のローカライズと表現調整**: 翻訳およびビジョン OCR のプロンプトに台湾・香港の自然な表現と厳密な繁体字出力の案内を追加し、システム言語の文字体系（`zh-Hant` / `zh-Hans`）に応じた自動判別と繁体字用 UI フォントスタックに対応しました。

#### 不具合修正と改善

- **フローティング Chatbox とスクロール位置の保持**: ライブ画面の Chatbox をスクロール領域の上に浮かべて周囲のポインター操作を会話側へ透過させ、現在・過去の会話を切り替えても閲覧スクロール位置を維持するようにしました。
- **テキスト選択範囲の整理**: UI 装飾やプレースホルダー文字列の誤選択を防ぎ、字幕・辞書・学習カード・診断情報・エラー詳細・入力欄などコピー対象コンテンツのみを選択可能にしました。
- **ローカル OCR ダウンロード失敗時のクリーンアップ**: すべてのエラー経路で書き込みフラッシュ後に一時ファイルを削除し、失敗時の遅延書き込みが再試行を破損しないようにしました。

**Full Changelog / 完整变更 / 変更履歴** · [0.5.0...0.5.1](https://github.com/Dreaminko/VRCS/compare/0.5.0...0.5.1)

## [0.5.0] - 2026-12-09

#### Features & Improvements

- **Built-in MCP server**: Added a Model Context Protocol (MCP) server supporting Streamable HTTP/SSE and `--mcp-stdio` transports, exposing VRCS context, subtitles, dictionary/translation tools, and protected settings patches. Added MCP Server settings with token authentication, granular permission controls, live runtime status, and one-click HTTP/Stdio client config snippets.
- **Learning workflow & settings improvements**: Added a **Show original source after correction** toggle in Learning settings, streamlined edited-text analysis with a **Save & analyze** action that exits edit mode automatically, and refined the card editor toolbar and **AI breakdown** button.

#### Bug Fixes & Improvements

- **Live subtitles clearance above Chatbox input**: Kept live subtitles smoothly positioned above the Chatbox input bar so incoming subtitles are not obscured while composing messages.
- **Standalone Learning settings styling**: Extracted learning settings and card template styles into a dedicated stylesheet so Learning settings render properly without opening the Learning workspace first.

---

#### 新功能与体验优化

- **内置 MCP 服务**：新增支持 Streamable HTTP/SSE 与 `--mcp-stdio` 传输方式的 Model Context Protocol（MCP）服务，向外部 AI 客户端开放房间上下文、字幕、词典与翻译查询以及受保护的设置增量修改能力；在桌面端新增 MCP 服务设置卡片，支持 Token 鉴权、细粒度权限开关、实时运行状态与一键复制 HTTP／Stdio 客户端配置。
- **学习工作区与设置体验优化**：在学习设置中新增 **校正后显示来源原文** 开关；优化文本校正后的分析流程，有未保存改动时自动显示 **保存并分析** 并在保存或分析后退出编辑态；同时精简卡片编辑器工具栏与 **AI 逐词拆解** 按钮布局。

#### 问题修复与体验改进

- **实时字幕为 Chatbox 输入栏让位**：优化实时字幕与 Chatbox 输入栏之间的布局避让，输入消息时字幕平滑上移，不再被输入框遮挡。
- **学习设置独立样式加载**：将学习设置与卡片模板样式拆分为独立样式表，修复未进入学习工作区时直接打开学习设置可能缺少样式的问题。

---

#### 新機能と改善

- **MCP サーバー内蔵**: Streamable HTTP/SSE および `--mcp-stdio` トランスポートに対応した Model Context Protocol（MCP）サーバーを追加し、ルーム状況・字幕・辞書／翻訳ツールおよび保護付き設定パッチを外部クライアントへ公開できるようにしました。デスクトップ設定にはトークン認証、権限ごとの切り替え、稼働状況表示、HTTP／Stdio クライアント設定のワンクリックコピーを追加しました。
- **学習ワークスペースと設定の改善**: 学習設定に **修正後に元のテキストを表示** トグルを追加し、未保存の修正がある場合は **保存して分析** として表示して保存・分析開始時に編集モードを自動で閉じるようにしました。また、カードエディターのツールバーと **AI 逐語分解** ボタンのレイアウトを改善しました。

#### 不具合修正と改善

- **Chatbox 入力欄との字幕重なり解消**: リアルタイム字幕が Chatbox 入力欄の上へスムーズに退避するようにし、入力中も字幕が隠れないようにしました。
- **学習設定の独立スタイル読み込み**: 学習設定およびカードテンプレートのスタイルを独立したスタイルシートへ分離し、学習ワークスペースを開く前に学習設定を表示しても正しく描画されるようにしました。

**Full Changelog / 完整变更 / 変更履歴** · [0.4.11...0.5.0](https://github.com/Dreaminko/VRCS/compare/0.4.11...0.5.0)

## [0.4.11] - 2026-12-07

#### Features & Improvements

- **Local inference GPU selection**: Added a default GPU selector for local models, per-runtime GPU overrides (Qwen ASR, local PLaMo translation, local OCR, and custom local GGUF models), and active execution device display.
- **Traditional Chinese speech recognition output**: Automatically converts Chinese speech recognition output to Traditional Chinese when the UI language is set to Traditional Chinese.
- **Overall performance & memory improvements**: Improved responsiveness and lowered CPU, RAM, and VRAM usage across startup, desktop UI, dictionary lookup, player audio capture, audio processing, OCR, and VR overlays.

#### Bug Fixes & Improvements

- **Same-language translation filtering**: Fixed matching between base and regional/script language variants, and added automatic language detection fallback when subtitles lack a source language to avoid redundant translations.

---

#### 新功能与体验优化

- **本地推理 GPU 选择**：新增本地模型默认 GPU 设置，支持为本地 Qwen 语音识别、本地 PLaMo 翻译、本地 OCR 与自定义本地 GGUF 模型分别指定目标 GPU，并显示当前实际运行设备。
- **繁体中文语音识别输出**：当界面语言设为繁体中文时，自动将中文语音识别结果输出为繁体中文。
- **整体性能与内存占用优化**：全面提升启动、桌面界面、词典查询、玩家音频采集、音频处理、OCR 与 VR 覆盖层的响应速度，并降低 CPU、内存与显存占用。

#### 问题修复与体验改进

- **同语种翻译过滤修复**：改进基础语种与地区／文字变体的匹配规则，并在字幕缺少源语言标记时自动回退至语言检测，避免重复翻译。

---

#### 新機能と改善

- **ローカル推論 GPU 設定**: ローカルモデルの既定 GPU 設定を追加し、ローカル Qwen 音声認識・ローカル PLaMo 翻訳・ローカル OCR・カスタムローカル GGUF モデルごとに使用する GPU の個別指定と実行中デバイスの表示に対応しました。
- **繁体字中国語の音声認識出力**: 表示言語が繁体字中国語の場合、中国語の音声認識結果を自動で繁体字に変換して出力するようにしました。
- **全体的なパフォーマンスとメモリ使用量の改善**: 起動、デスクトップ UI、辞書検索、プレイヤー別音声キャプチャ、音声処理、OCR、VR オーバーレイの応答性を高め、CPU・RAM・VRAM 使用量を削減しました。

#### 不具合修正と改善

- **同一言語の翻訳フィルター修正**: 基本言語コードと地域・文字バリエーションの照合を改善し、ソース言語が未指定の字幕では自動言語検出へフォールバックして不要な翻訳を防ぎました。

**Full Changelog / 完整变更 / 変更履歴** · [0.4.10...0.4.11](https://github.com/Dreaminko/VRCS/compare/0.4.10...0.4.11)

## [0.4.10] - 2026-12-06

#### Features & Improvements

- **Custom local GGUF models**: Added support for importing, configuring, testing, and running custom local GGUF text and multimodal vision models through a managed `llama.cpp` runtime.
- **Local Models settings & Cloud/Local switching**: Reorganized Local Models settings with a shared `llama.cpp` runtime manager, and added a Cloud/Local toggle when assigning text, translation, and vision models.
- **Groq vision support**: Enabled image understanding by default for Groq.

#### Bug Fixes & Improvements

- **PLaMo local translation downloads**: Updated the PLaMo translation model package and added ModelScope mirror support.
- **Local model paths & settings UI**: Fixed Windows path display formatting, local profile validation, and custom local model dialog styling.

---

#### 新功能与体验优化

- **自定义本地 GGUF 模型**：新增基于托管 `llama.cpp` 运行时的自定义本地 GGUF 模型管理，支持导入、配置、测试与运行本地文本及多模态视觉模型。
- **本地模型设置重组与云端／本地切换**：将共享 `llama.cpp` 运行时管理抽离为独立面板，并为文本、翻译与视觉模型分配新增云端／本地切换开关。
- **Groq 视觉能力支持**：为 Groq 默认启用图像理解能力。

#### 问题修复与体验改进

- **PLaMo 本地翻译模型下载**：更新 PLaMo 本地翻译模型资源包并新增 ModelScope 镜像源支持。
- **本地模型路径与界面修复**：优化 Windows 本地路径展示，修复自定义本地模型配置校验与弹窗样式问题。

---

#### 新機能と改善

- **カスタムローカル GGUF モデル対応**: マネージド `llama.cpp` ランタイムを通じて、カスタムのローカル GGUF テキスト／マルチモーダル視覚モデルをインポート・設定・テスト・実行できるようになりました。
- **ローカルモデル設定の再構成とクラウド／ローカル切り替え**: 共有 `llama.cpp` ランタイム管理を独立パネルへ整理し、テキスト・翻訳・視覚モデルの割り当てにクラウド／ローカル切り替えを追加しました。
- **Groq 視覚対応**: Groq で画像理解機能を既定で有効化しました。

#### 不具合修正と改善

- **PLaMo ローカル翻訳モデルダウンロード**: PLaMo 翻訳モデルパッケージを更新し、ModelScope ミラーに対応しました。
- **ローカルモデルパスと設定 UI の修正**: Windows のパス表記、ローカルプロファイル検証、カスタムモデルダイアログの表示を修正しました。

**Full Changelog / 完整变更 / 変更履歴** · [0.4.9...0.4.10](https://github.com/Dreaminko/VRCS/compare/0.4.9...0.4.10)

## [0.4.9] - 2026-12-05

#### Features & Improvements

- **Inline subtitle word breakdown & long-press gestures**: Added inline word-for-word breakdown inside subtitle bubbles with aligned translation highlights, word tooltips, and direct Anki export. Added left-click long-press for inline word breakdown, right-click long-press for inline sentence analysis, and streaming quick sentence analysis.
- **Learning-language-oriented bilingual capture**: Oriented bilingual subtitle capture toward the configured learning language, and added **Study translation instead** and **Swap sides** actions in learning details and fill-in-the-blank creation.
- **Configurable time format**: Added a **Time format** setting (System, 12-hour, 24-hour) synced across windows and applied throughout the desktop UI.

#### Bug Fixes & Improvements

- **Subtitle & learning UI consistency**: Unified shared analysis styles between the learning workspace and subtitle analysis popover, and improved context menu actions and loading states.

---

#### 新功能与体验优化

- **字幕内逐词拆解与长按手势**：支持在字幕气泡内直接展示逐词拆解、原文／译文联动高亮、词义浮窗与直接导出 Anki；新增左键长按触发逐词拆解、右键长按触发内联句型解析，以及流式快捷句型解析。
- **面向学习语言的跨语种采集**：双语字幕采集现默认面向学习语言组织内容，并在学习详情与填空卡制作中新增 **改学译文侧** 与 **对调两侧** 操作。
- **可配置时间格式**：在系统设置中新增 **时间格式** 选项（跟随系统、12 小时制、24 小时制），支持跨窗口同步并统一应用于桌面端界面。

#### 问题修复与体验改进

- **解析界面样式与菜单优化**：统一学习工作区与字幕解析浮窗的样式表现，并优化右键菜单图标与加载状态反馈。

---

#### 新機能と改善

- **字幕バブル内の逐語解説と長押し操作**: 字幕バブル内での逐語解説、対訳連動ハイライト、単語ツールチップ、直接 Anki エクスポートに対応しました。左長押しで逐語解説、右長押しでインライン文型解析を実行でき、簡易解析のストリーミング表示にも対応しました。
- **学習言語向けバイリンガル取り込み**: バイリンガル字幕を学習言語向けに取り込むようにし、学習詳細と穴埋めカード作成に **翻訳側を学習**・**左右を入れ替え** 操作を追加しました。
- **時刻形式の設定**: システム設定にクロスウィンドウ同期対応の **時刻の形式**（システム・12 時間制・24 時間制）を追加し、デスクトップ全体に適用しました。

#### 不具合修正と改善

- **解析 UI とメニューの一貫性向上**: 学習ワークスペースと字幕解析ポップオーバーのスタイルを統一し、コンテキストメニューのアイコンと読み込み状態表示を改善しました。

**Full Changelog / 完整变更 / 変更履歴** · [0.4.8...0.4.9](https://github.com/Dreaminko/VRCS/compare/0.4.8...0.4.9)

## [0.4.8] - 2026-12-04

#### Features & Improvements

- **Interactive Fill-in-the-Blank cards & draft auto-save**: Added a **Fill-in-the-Blank** learning card builder with interactive clickable choices in exported Anki cards, and enabled automatic draft saving with direct Anki export.
- **Streaming AI output**: Enabled incremental streaming with cancellation for learning analysis, card generation, Selection AI, and Vision Q&A across desktop and VR.
- **Gemini Live Translate upgrade**: Upgraded the default Gemini Live Translate model to `gemini-4-live-translate` with improved session continuity, context/glossary support, and smoother audio draining.
- **Unified inline alerts & API quick-jump**: Standardized inline alert banners across the desktop UI and added an **Open API profiles** shortcut on API/authentication errors.
- **Performance & resource optimizations**: Added idle unloading for local models, lowered background memory and GPU usage across Core, VR overlays, and the desktop UI, and improved responsiveness when minimized or hidden.

#### Bug Fixes & Improvements

- **Error handling, security & reconnect reliability**: Hardened model download recovery, log/error token redaction, translator timeouts, WebSocket reconnection, dictionary import timeouts, and localized error boundaries.
- **List animations & build stability**: Stabilized animated list transitions and resolved platform compilation warnings.

---

#### 新功能与体验优化

- **交互式填空卡与草稿自动保存**：新增 **填空卡** 制作功能及导出的 Anki 互动选项样式，并支持卡片草稿自动保存与一键导出／更新至 Anki。
- **AI 流式输出**：为学习解析、卡片生成、划词 AI 与视觉问答接入实时流式输出与请求取消支持（覆盖桌面端与 VR 端）。
- **Gemini Live Translate 升级**：将默认模型升级至 `gemini-4-live-translate`，改进长会话续连、语境与术语表支持以及音频收尾表现。
- **统一内联提示与 API 快捷跳转**：统一桌面端内联提示样式，并在 API 或鉴权出错时提供 **前往 API 配置** 一键跳转。
- **性能与资源占用优化**：新增本地模型空闲自动卸载，优化核心服务、VR 覆盖层与桌面端的内存、显存占用及最小化／隐藏状态下的资源开销。

#### 问题修复与体验改进

- **容错、脱敏与重连可靠性**：加固模型下载异常恢复、日志与报错敏感信息脱敏、翻译请求超时、WebSocket 重连、词典导入超时及界面局部错误边界。
- **列表动画与构建稳定性**：修复列表过渡动画抖动并解决跨平台构建警告。

---

#### 新機能と改善

- **インタラクティブな穴埋めカードと下書き自動保存**: **穴埋めカード** 作成機能と Anki 向けのクリック可能な選択肢スタイルを追加し、カード下書きの自動保存と直接 Anki エクスポートに対応しました。
- **AI 応答のストリーミング出力**: 学習分析、カード生成、選択テキスト AI、視覚 Q&A にデスクトップ・VR 双方でのリアルタイムストリーミング表示とキャンセル対応を追加しました。
- **Gemini Live Translate のアップグレード**: 既定モデルを `gemini-4-live-translate` へ更新し、セッション継続性、文脈・用語集の反映、音声終端処理を強化しました。
- **インライン通知の統一と API 設定へのクイック移動**: デスクトップ全体のインライン通知を統一し、API／認証エラー時に **API プロファイルへ** 直接移動できる導線を追加しました。
- **パフォーマンスとリソース使用量の最適化**: ローカルモデルのアイドル時自動アンロードを追加し、コア・VR オーバーレイ・デスクトップ UI のメモリ／GPU 使用量と非表示時の負荷を低減しました。

#### 不具合修正と改善

- **耐障害性・秘匿化・再接続の強化**: モデルダウンロード復旧、ログ／エラー内のトークン秘匿化、翻訳タイムアウト、WebSocket 再接続、辞書インポートのタイムアウト処理、および画面内のエラー境界を強化しました。
- **リストアニメーションとビルドの安定化**: リスト遷移アニメーションの安定性を向上し、プラットフォーム固有のビルド警告を修正しました。

**Full Changelog / 完整变更 / 変更履歴** · [0.4.7...0.4.8](https://github.com/Dreaminko/VRCS/compare/0.4.7...0.4.8)

## [0.4.7] - 2026-12-02

#### Features & Improvements

- **Card templates, custom analysis blocks & word-for-word breakdown**: Added a **word-for-word breakdown** analysis and Anki card mode, customizable **Card Template Layouts** with user-defined analysis blocks, and inline card editing.
- **Learning language presets & inbox filtering**: Added speaking and explanation language presets with per-item overrides, along with server-backed inbox filtering, search, and keyboard navigation.
- **Multi-turn Selection AI & faster dictionary lookup**: Added multi-turn follow-up conversations and markdown answers in Selection AI, preserved state when switching between Dictionary and AI, and sped up Yomitan dictionary lookups and deletion.
- **Cloud ASR segmentation & idle suspension**: Skipped unnecessary local VAD setup for server-segmented cloud ASR services and automatically suspended idle streaming sessions with instant resume on speech.
- **Alibaba Cloud free-tier quota handling**: Detected Alibaba Cloud DashScope free-tier quota exhaustion, stopped redundant reconnect loops, and surfaced region-aware quota guide links ([@icrazt](https://github.com/icrazt), [#29](https://github.com/Dreaminko/VRCS/pull/29)).
- **VRChat quit auto-archiving & smaller installers**: Automatically archived active non-empty conversations when VRChat exits, switched ONNX Runtime to on-demand downloads, and reduced release package size.

#### Bug Fixes & Improvements

- **Dialog menus, popover tracking & polish**: Fixed dropdown layering inside modal dialogs, smoothed popover anchor tracking, cleaned up redundant update preview items, and refreshed documentation.

---

#### 新功能与体验优化

- **学习制卡模板、自定义解析块与逐词拆解**：新增 **逐词拆解** 解析与 Anki 制卡模式，支持自定义 **卡片模板布局**、用户自定义解析块以及卡片内联编辑。
- **学习语言预设与收件箱筛选**：新增口语与讲解语言预设及单条覆盖，并支持服务端收件箱分类筛选、关键词搜索与键盘导航。
- **划词 AI 多轮追问与词典加速**：为划词 AI 新增多轮追问与 Markdown 渲染，切换词典与 AI 时保留状态，并大幅提升 Yomitan 词典查询与删除速度。
- **云端 ASR 直连与空闲挂起**：使用服务端分段云端识别时跳过本地 VAD 准备，并在空闲时自动挂起流式会话、有语音时即时恢复。
- **阿里云免费额度耗尽提示**：识别阿里云 DashScope 免费额度耗尽并停止无效重连，同时提供区分区域的额度指引链接（[@icrazt](https://github.com/icrazt)，[#29](https://github.com/Dreaminko/VRCS/pull/29)）。
- **VRChat 退出自动归档与安装包瘦身**：监听 VRChat 退出事件自动归档当前非空对话，将 ONNX Runtime 改为按需下载并显著缩小发布包体积。

#### 问题修复与体验改进

- **弹窗菜单层级与浮窗跟随修复**：修复弹窗内下拉菜单遮挡问题，优化划词与字幕浮窗位置跟随，清理更新预览中的冗余条目并整理文档。

---

#### 新機能と改善

- **カードテンプレート・カスタム解析ブロック・逐語解説**: **逐語解説** 解析と Anki カード生成モード、カスタマイズ可能な **カードテンプレート編集**、カスタム解析ブロック、インライン編集を追加しました。
- **学習言語プリセットと受信トレイ絞り込み**: 発話・解説言語プリセットと個別上書きに対応し、サーバー側の種別・検索フィルタリングおよびキーボード移動を追加しました。
- **選択テキスト AI のマルチターン質問と辞書高速化**: 選択 AI でのマルチターン追質問と Markdown 表示に対応し、辞書／AI 切り替え時の状態保持と Yomitan 辞書の検索・削除を高速化しました。
- **クラウド ASR 連携と待機セッション自動休止**: サーバー側区間分割対応のクラウド音声認識では不要なローカル VAD 準備を省略し、無音待機セッションの自動休止・即時再開に対応しました。
- **Alibaba Cloud 無料枠上限の検出と案内**: DashScope の無料枠枯渇を検出して不要な再接続を停止し、リージョン別の案内リンクを表示するようにしました（[@icrazt](https://github.com/icrazt)、[#29](https://github.com/Dreaminko/VRCS/pull/29)）。
- **VRChat 終了時の自動アーカイブと軽量化**: VRChat 終了時に空でない会話を自動アーカイブするようにし、ONNX Runtime のオンデマンド導入と配布パッケージの軽量化を実施しました。

#### 不具合修正と改善

- **ダイアログ内メニュー・追従・表示改善**: モーダル内ドロップダウンの重なり順を修正し、ポップオーバー追従の滑らかさ向上、更新設定の冗長表示削除、およびドキュメント整理を行いました。

**Full Changelog / 完整变更 / 変更履歴** · [0.4.6...0.4.7](https://github.com/Dreaminko/VRCS/compare/0.4.6...0.4.7)

## [0.4.6] - 2026-11-30

#### Features & Improvements

- **Managed `llama.cpp` runtime upgrade & update notices**: Upgraded the shared `llama.cpp` runtime to `b12774` (`v1.1.0`), added automatic detection and in-app update notifications with one-click updates, and automatically cleaned up superseded runtime versions.
- **Unified mirror download sources**: Renamed the mirror preference to **Mirror source** (with backward compatibility) and extended mirror and automatic latency selection to GitHub-hosted models, runtimes, and desktop app updates.

#### Bug Fixes & Improvements

- **Faster download failover & progress reset**: Tightened retry counts and timeouts for faster mirror failover, reset updater progress when switching fallback mirrors, and fixed a state reset issue in Local Translation settings.

---

#### 新功能与体验优化

- **托管 `llama.cpp` 运行时升级与更新提醒**：将共享 `llama.cpp` 运行时升级至 `b12774`（`v1.1.0`），新增旧版检测与应用内一键更新提示，并在更新生效后自动清理旧版运行时。
- **统一镜像下载源**：将下载源偏好更名为 **镜像源**（兼容旧配置），并将镜像与自动测速扩展至 GitHub 模型资源、运行时及桌面端应用更新。

#### 问题修复与体验改进

- **更快的镜像回退与进度重置**：缩短镜像回退等待时间，切换备用源时重置应用更新进度与速度统计，并修复本地翻译设置面板重新挂载时的状态问题。

---

#### 新機能と改善

- **マネージド `llama.cpp` ランタイム更新と通知**: 共有 `llama.cpp` ランタイムを `b12774`（`v1.1.0`）へ更新し、旧バージョンの自動検出・アプリ内ワンクリック更新通知・旧ディレクトリの自動整理を追加しました。
- **ミラーダウンロード元の統合**: 設定名を **ミラー** へ変更（後方互換維持）し、GitHub 上のモデル・ランタイム・アプリ更新にもミラーおよび自動レイテンシ選択を拡大しました。

#### 不具合修正と改善

- **フォールバック高速化と進捗リセット**: ミラー切り替え時のリトライとタイムアウトを短縮し、アプリ更新のフォールバック切り替え時に進捗計測をリセットするとともに、ローカル翻訳設定の再マウント時の不具合を修正しました。

**Full Changelog / 完整变更 / 変更履歴** · [0.4.5...0.4.6](https://github.com/Dreaminko/VRCS/compare/0.4.5...0.4.6)

## [0.4.5] - 2026-11-29

#### Features & Improvements

- **Stereo depth estimation & multi-plane VR OCR**: Added stereo depth estimation and multi-plane world-space VR OCR overlays, unifying VR OCR reader placement with Vision Q&A.
- **VR Vision Q&A floating card & draft capsule**: Added world-space floating card mode and a draft capsule for Vision Q&A in VR, and expanded the VR desktop preview tool.
- **Vision-model mode for OCR**: Added **Use vision model** in OCR settings to recognize and translate text directly with a multimodal vision LLM, with multi-language output and wrist-reader fallback.
- **OpenAI-compatible segmented ASR**: Added an OpenAI-compatible segmented transcription service supporting dynamic model listing and custom model IDs.
- **Unlimited Vision output & streamlined settings**: Removed forced LLM output token caps, set Vision output limit to unlimited by default, and simplified OCR and Vision settings.
- **In-app Release Changelog & unified motion**: Added an in-app **Release Changelog** dialog with localized notes and unified UI transitions across dialogs, popovers, and panels.
- **Detailed translation model errors**: Surfaced specific configuration errors when enabling translation fails, with a **Go to Model Assignments** shortcut ([@Sorakage033](https://github.com/Sorakage033), [#26](https://github.com/Dreaminko/VRCS/pull/26)).

#### Bug Fixes & Improvements

- **Touch & pen window dragging**: Added smooth touch and pen window dragging across desktop, OCR, and Vision windows ([@Sorakage033](https://github.com/Sorakage033), [#28](https://github.com/Dreaminko/VRCS/pull/28)).
- **Capture, OCR, translation & player-audio performance**: Improved throughput and reduced overhead across desktop capture, local OCR, batch translation, and player audio.
- **Validation, model switching & installer polish**: Improved conversation title errors, preserved unsaved default model switches, fixed Linux build issues, and configured Windows installer icons.

---

#### 新功能与体验优化

- **立体深度估计与多平面 VR OCR**：新增 VR 双目深度估计与空间多平面 OCR 贴图，并将 VR OCR 阅读器的面板定位规则与视觉问答统一。
- **VR 视觉问答悬浮卡片与草稿胶囊**：为 VR 视觉问答新增世界空间悬浮卡片模式与草稿胶囊，并完善 VR 桌面预览工具。
- **OCR 视觉模型模式**：在 OCR 设置中新增 **使用视觉模型** 模式，支持通过多模态视觉 LLM 直接完成识别与多语种翻译，并在未下载本地 OCR 模型时回退至手腕面板展示。
- **OpenAI 兼容分段语音识别**：新增 OpenAI 兼容分段上传语音识别服务，支持动态拉取模型列表与自定义模型 ID。
- **视觉输出无限制与设置精简**：移除强制输出长度上限，将视觉默认输出上限设为无限制，并精简 OCR 与视觉设置界面。
- **应用内更新日志与统一动效**：新增支持多语言切换的应用内 **更新日志** 弹窗，并统一全桌面端的弹窗与面板过渡动画。
- **翻译模型错误详情与跳转引导**：启用翻译失败时展示具体配置原因，并提供 **前往模型分配** 快捷跳转（[@Sorakage033](https://github.com/Sorakage033)，[#26](https://github.com/Dreaminko/VRCS/pull/26)）。

#### 问题修复与体验改进

- **触控与手写笔窗口拖拽**：为主窗口、OCR 与视觉窗口新增流畅的触控和手写笔拖拽支持（[@Sorakage033](https://github.com/Sorakage033)，[#28](https://github.com/Dreaminko/VRCS/pull/28)）。
- **采集、OCR、翻译与玩家音频性能**：提升桌面捕获、本地 OCR、批量翻译与玩家音频处理效率。
- **校验、模型切换与安装包细节**：明确对话标题错误提示，保留未保存的默认模型切换，修复 Linux 编译问题并配置 Windows 安装包图标。

---

#### 新機能と改善

- **ステレオ深度推定とマルチプレーン VR OCR**: ステレオ深度推定と空間マルチプレーン VR OCR オーバーレイを追加し、VR OCR リーダーの配置ルールを視覚 Q&A と統一しました。
- **VR 視覚 Q&A フローティングカードと下書きカプセル**: VR 視覚 Q&A にワールド空間フローティングカードモードと下書きカプセルを追加し、VR プレビューツールを拡充しました。
- **OCR ビジョンモデルモード**: OCR 設定に **ビジョンモデルを使用** を追加し、マルチモーダル LLM による直接認識・多言語翻訳と手首パネルへのフォールバックに対応しました。
- **OpenAI 互換セグメント音声認識**: 動的モデル取得とカスタムモデル ID 指定に対応した OpenAI 互換の分割アップロード音声認識サービスを追加しました。
- **視覚出力上限の無制限化と設定整理**: LLM の強制出力上限を撤廃して視覚設定の既定出力上限を無制限とし、OCR・視覚設定 UI を簡素化しました。
- **アプリ内変更履歴とモーション統一**: 言語切り替え対応のアプリ内 **変更履歴** ダイアログを追加し、ダイアログやパネルのアニメーションを統一しました。
- **翻訳モデルエラーの詳細表示と設定移動**: 翻訳有効化失敗時の具体的な原因表示と「モデルの割り当て」への直接移動リンクを追加しました（[@Sorakage033](https://github.com/Sorakage033)、[#26](https://github.com/Dreaminko/VRCS/pull/26)）。

#### 不具合修正と改善

- **タッチおよびペンでのウィンドウドラッグ対応**: デスクトップ・OCR・視覚ウィンドウで滑らかなタッチおよびペンドラッグに対応しました（[@Sorakage033](https://github.com/Sorakage033)、[#28](https://github.com/Dreaminko/VRCS/pull/28)）。
- **キャプチャ・OCR・翻訳・プレイヤー別音声の高速化**: デスクトップキャプチャ、ローカル OCR、一括翻訳、プレイヤー別音声の処理効率を向上しました。
- **検証・モデル切り替え・インストーラー改善**: 会話タイトル検証エラーの明確化、未保存のモデル切り替え保持、Linux ビルド修正、Windows インストーラーアイコン設定を行いました。

**Full Changelog / 完整变更 / 変更履歴** · [0.4.4...0.4.5](https://github.com/Dreaminko/VRCS/compare/0.4.4...0.4.5)

## [0.4.4] - 2026-11-28

#### Features & Improvements

- **Native GPU UI renderer for VR overlays**: Replaced WebView-based VR surface capture with a direct native GPU UI renderer across Windows and Linux.
- **Interactive VR layout edit mode & 6DoF wrist menu**: Added an in-VR **Layout Edit Mode** with a floating toolbar, direct controller grabbing and uniform scaling for overlays, and full 6DoF placement configuration for the wrist menu.
- **Independent speaker & microphone recognition languages**: Expanded preferred ASR languages to ordered multi-language lists (up to 4) and separated speaker and microphone language settings across desktop and VR.
- **UniText player ID toggle & VR Dashboard controls**: Added a **Show player ID** option for UniText output and unified OSC/UniText and wrist menu controls in the VR Dashboard.

#### Bug Fixes & Improvements

- **VR text rendering & locale sync**: Improved CJK font rendering consistency in VR overlays and synced UI language changes immediately to active VR panels.
- **Unified wrist placement & microphone captions**: Shared wrist position and width across conversation, OCR, and Vision panels, and simplified microphone subtitles into a single lane.
- **Localization cleanup**: Reorganized conversation error translations and removed unused keys and obsolete UI rules.

---

#### 新功能与体验优化

- **VR 覆盖层原生 GPU UI 渲染器**：在 Windows 与 Linux 端使用直接原生 GPU UI 渲染器取代旧版 WebView 表面捕获方案。
- **VR 交互式布局编辑与手腕菜单 6DoF 定位**：在 VR 仪表盘新增 **编辑布局** 模式与悬浮工具栏，支持直接抓取移动和等比缩放面板，并为手腕菜单新增完整 6DoF 位置配置。
- **独立的扬声器与麦克风多选识别语言**：将首选识别语言扩展为最多 4 项的有序列表，并将扬声器与麦克风的识别语言及预设彻底拆分。
- **UniText 玩家 ID 开关与 VR 仪表盘控制**：为 UniText 新增 **显示玩家 ID** 开关，并在 VR 仪表盘中整合 OSC、UniText 与手腕快捷菜单控制。

#### 问题修复与体验改进

- **VR 文本渲染与语言同步**：改善 VR 覆盖层的中日韩字体一致性，并在切换界面语言时立即同步至活跃 VR 面板。
- **共享手腕位置与麦克风单栏字幕**：统一对话、OCR 与视觉问答手腕面板的位置与宽度，并将麦克风字幕精简为单栏展示。
- **本地化整理**：修正对话错误翻译分组并清理冗余翻译键与过期样式。

---

#### 新機能と改善

- **VR オーバーレイ向けネイティブ GPU UI レンダラー**: Windows・Linux 双方の WebView ベース描画を廃止し、直接描画のネイティブ GPU UI レンダラーへ置き換えました。
- **VR インタラクティブレイアウト編集と手首メニュー 6DoF 配置**: VR ダッシュボードに **レイアウト編集モード** とフローティングツールバーを追加し、コントローラーでの直接掴み・拡大縮小と手首メニューの 6DoF 配置に対応しました。
- **スピーカーとマイクの独立した認識言語設定**: 優先 ASR 言語を最大 4 件の順序付きリストへ拡張し、スピーカーとマイクの認識言語設定を独立化しました。
- **UniText プレイヤー ID 表示と VR ダッシュボード操作**: UniText 出力に **プレイヤー ID を表示** 設定を追加し、VR ダッシュボードの OSC／UniText および手首メニュー操作を整理しました。

#### 不具合修正と改善

- **VR テキスト描画と言語同期**: VR オーバーレイの CJK フォント表示を安定化し、UI 言語変更をアクティブな VR パネルへ即時同期するようにしました。
- **手首パネル配置の共有とマイク字幕の整理**: 会話・OCR・視覚 Q&A の手首パネルで位置と幅を共有し、マイク字幕を 1 レーン表示へ整理しました。
- **ローカライズ整理**: 会話エラーの翻訳グループを整理し、未使用の翻訳キーと不要なスタイルを削除しました。

**Full Changelog / 完整变更 / 変更履歴** · [0.4.3...0.4.4](https://github.com/Dreaminko/VRCS/compare/0.4.3...0.4.4)

## [0.4.3] - 2026-11-26

#### Features & Improvements

- **Smooth conversation switching & history caching**: Added transition animations, loading skeletons, and recent conversation caching to eliminate blank flashes when switching conversations.
- **Concise VRChat / UniText status labels**: Shortened top status bar sending labels across all supported languages for cleaner display.

#### Bug Fixes & Improvements

- **Lower idle memory usage**: Enabled WebView low-memory mode when minimized to tray, suspended hidden windows and idle VR overlays, and automatically reclaimed inactive VR environments.
- **Faster language detection & desktop rendering**: Moved fallback source-language detection into the core service and reduced desktop memory and unnecessary re-renders across Compact mode, locale switching, and subtitle history.

---

#### 新功能与体验优化

- **平滑对话切换与历史缓存**：切换对话时新增过渡动画、加载骨架屏与近期对话缓存，消除来回切换时的白屏闪烁。
- **精简 VRChat / UniText 状态文案**：缩短顶部状态栏中的发送状态提示（覆盖全部语言），使展示更紧凑清晰。

#### 问题修复与体验改进

- **降低空闲内存占用**：主窗口最小化至托盘时启用低内存模式，挂起隐藏窗口与休眠 VR 面板，并自动回收空闲 VR 渲染环境。
- **源语言检测与桌面端渲染优化**：将备用源语言检测迁至核心服务以消除刷新抖动，并降低紧凑模式、多语言切换与字幕历史的内存与重绘开销。

---

#### 新機能と改善

- **滑らかな会話切り替えと履歴キャッシュ**: 会話切り替え時のアニメーション、ローディングスケルトン、最近の会話キャッシュを追加し、切り替え時の白飛びを解消しました。
- **VRChat / UniText ステータス表示の簡素化**: 上部ステータスバーの送信状態ラベルを全対応言語で見やすく短縮しました。

#### 不具合修正と改善

- **待機時のメモリ使用量削減**: トレイ最小化時の低メモリモード、非表示ウィンドウや休止中 VR オーバーレイのサスペンド、および待機環境の自動解放を追加しました。
- **言語検出とデスクトップ描画の最適化**: フォールバック言語検出をコア側へ移行し、コンパクトモード・言語切り替え・字幕履歴におけるメモリ使用量と再描画を削減しました。

**Full Changelog / 完整变更 / 変更履歴** · [0.4.2...0.4.3](https://github.com/Dreaminko/VRCS/compare/0.4.2...0.4.3)

## [0.4.2] - 2026-11-26

#### Features & Improvements

- **OSC Inbound Relay & shared OSCQuery discovery**: Added **OSC Inbound Relay** to intercept and translate `/chatbox/input` messages from third-party OSC apps with optional passthrough to VRChat, and unified OSCQuery discovery across mute sync and UniText.
- **UniText manual Chatbox output**: Added an **Output target** selector (**OSC**, **UniText**, **Both**) in the Chatbox composer, bypassing VRChat's 144-character OSC limit when sending via UniText.
- **Self VRChat Chatbox capture**: Added capture of your own in-game VRChat Chatbox messages with echo suppression to avoid duplicate subtitles or translations.
- **Standalone network capture controls**: Decoupled VRChat network capture into an independent toggle across the desktop dock, compact window, and VR controls, with OS-specific guidance and disclaimers.
- **Compact subtitle modes & always-on-top**: Added **Fixed-player** and **Scrolling** modes, an always-on-top toggle, native resizing, and animated Chatbox reveal in the compact subtitle window.
- **Native interface scaling**: Switched desktop UI scaling to native webview zoom to eliminate layout offsets in popovers and dropdowns.

#### Bug Fixes & Improvements

- **Core performance & stability**: Improved SQLite query handling, glossary updates, Windows desktop capture, audio/player-audio pipelines, VR overlay stability, and local runtime startup retries.
- **API, OSC & desktop reliability**: Hardened external API auth, settings autosave and rollback, WebSocket handling, updater retry states, compact window behavior, and save/region-picker dialogs.

---

#### 新功能与体验优化

- **OSC 输入接管与共享 OSCQuery 发现**：新增 **OSC 输入接管**，可接收并翻译第三方 OSC 应用发送的 Chatbox 消息并支持透传至 VRChat；统一静音同步与 UniText 的 OSCQuery 发现逻辑。
- **UniText 手动 Chatbox 发送**：Chatbox 发送栏新增 **输出目标** 选择（**OSC**、**UniText**、**混合**），输出至 UniText 时不再受 144 字符 OSC 长度限制。
- **己方 VRChat Chatbox 捕获**：支持捕获自己发出的游戏内 Chatbox 消息并自动过滤回声，避免重复显示与翻译。
- **独立网络捕获开关**：将 VRChat 网络采集拆分为独立开关（覆盖桌面底栏、紧凑窗口与 VR 控制），并补充各平台风险说明。
- **紧凑字幕显示模式与置顶**：紧凑字幕窗口新增 **固定玩家字幕**／**滚动字幕** 切换、**置顶窗口**、原生缩放与 Chatbox 展开动画。
- **原生界面缩放**：桌面端缩放改用原生 Webview 缩放，解决弹出层与下拉菜单的位置偏移问题。

#### 问题修复与体验改进

- **核心性能与稳定性**：优化数据库查询、术语表刷新、Windows 桌面捕获、音频与玩家音频管线、VR 覆盖层稳定性及本地运行时启动重试。
- **服务、OSC 与桌面端可靠性**：加固外部 API 鉴权、设置自动保存与回滚、WebSocket 连接、更新器重试状态、紧凑窗口交互及桌面区域选择弹窗。

---

#### 新機能と改善

- **OSC 入力リレーと共通 OSCQuery 検出**: サードパーティ OSC アプリからの Chatbox 入力を受信・翻訳し VRChat へ転送できる **OSC 入力リレー** を追加し、ミュート同期と UniText の OSCQuery 検出を統合しました。
- **UniText による手動 Chatbox 出力**: Chatbox 入力欄に **出力先**（**OSC**・**UniText**・**両方**）を追加し、UniText 出力時に VRChat の 144 文字 OSC 制限を回避できるようにしました。
- **自身の VRChat Chatbox キャプチャ**: ゲーム内で自分が送信した Chatbox メッセージの取得に対応し、エコー抑制により二重表示・二重翻訳を防止しました。
- **独立したネットワークキャプチャ操作**: VRChat ネットワークキャプチャを独立スイッチとしてデスクトップ・コンパクトウィンドウ・VR 操作へ配置し、プラットフォーム別案内を追加しました。
- **コンパクト字幕モードと最前面表示**: **プレイヤー固定字幕**／**スクロール字幕** の切り替え、**最前面表示**、ネイティブリサイズ、Chatbox 開閉アニメーションを追加しました。
- **ネイティブ UI スケーリング**: デスクトップ拡大縮小をネイティブ Webview ズームへ移行し、ポップオーバーやドロップダウンの位置ずれを解消しました。

#### 不具合修正と改善

- **コアの性能と安定性向上**: データベース参照、用語集更新、Windows 画面キャプチャ、音声／プレイヤー別音声パイプライン、VR オーバーレイ安定性、ローカルランタイム起動リトライを改善しました。
- **API・OSC・デスクトップの信頼性強化**: 外部 API 認証、設定自動保存とロールバック、WebSocket 制御、アップデーター再試行、コンパクトウィンドウ動作、保存・領域選択ダイアログを修正・強化しました。

**Full Changelog / 完整变更 / 変更履歴** · [0.4.1...0.4.2](https://github.com/Dreaminko/VRCS/compare/0.4.1...0.4.2)

## [0.4.1] - 2026-11-25

#### Features & Improvements

- **Follow translation settings in Chatbox**: Added **Follow translation settings** to the Chatbox composer so it automatically matches your preferred translation language.
- **Shared OSC message formats**: Moved OSC message format settings under **Settings → Connections → OSC** to share one configuration between voice translation and manual Chatbox sends.
- **Redesigned Chatbox composer**: Refreshed the Chatbox composer layout, target-language picker, and length indicators across standard and compact modes.
- **In-app release notes & updater improvements**: Added a **View release notes** dialog, download progress details (size, percentage, speed), **Skip this version**, last-checked time, and an unread update badge.

#### Bug Fixes & Improvements

- **Chatbox translation consistency**: Discarded stale Chatbox translations when switching target languages or conversations mid-request, and strengthened language validation.
- **Actionable updater errors & retry recovery**: Categorized update install failures with manual download links and preserved pending updates for direct retry.

---

#### 新功能与体验优化

- **Chatbox 跟随翻译设置**：Chatbox 发送栏新增 **跟随翻译设置**，可自动匹配当前首选翻译语言。
- **共享 OSC 发送格式**：将 OSC 消息格式设置统一至 **设置 → 连接 → OSC**，供自动语音翻译与手动 Chatbox 发送共用。
- **Chatbox 发送栏重构**：优化标准与紧凑模式下的发送栏布局、语言选择与超长截断提示。
- **应用内更新说明与更新器增强**：新增 **查看更新内容** 对话框、下载进度与速度显示、**跳过此版本**、上次检查时间及未读更新角标。

#### 问题修复与体验改进

- **Chatbox 翻译一致性**：修复翻译途中切换语言或对话导致的过期译文写入，并加强语言校验。
- **更新错误细分与重试恢复**：细分更新失败原因并提供手动下载链接，失败后支持直接重试。

---

#### 新機能と改善

- **Chatbox の翻訳設定連動**: Chatbox 入力欄に **翻訳設定に従う** を追加し、優先翻訳言語へ自動連動できるようにしました。
- **OSC 送信フォーマットの共通化**: OSC メッセージ形式を **設定 → 連携 → OSC** に統合し、自動音声翻訳と手動 Chatbox 送信で共有するようにしました。
- **Chatbox 入力欄の刷新**: 標準・コンパクト双方でレイアウト、言語ピッカー、文字数超過インジケーターを刷新しました。
- **アプリ内更新内容表示とアップデーター改善**: **更新内容を見る** ダイアログ、詳細なダウンロード進捗・速度、**このバージョンをスキップ**、最終確認時刻、未読更新バッジを追加しました。

#### 不具合修正と改善

- **Chatbox 翻訳の一貫性修正**: リクエスト中の言語・会話切り替え時に古い訳文を破棄するようにし、言語コード検証を強化しました。
- **更新エラーの明確化と再試行**: インストール失敗の種類別表示と手動ダウンロードリンクを追加し、失敗後もそのまま再試行できるようにしました。

**Full Changelog / 完整变更 / 変更履歴** · [0.4.0...0.4.1](https://github.com/Dreaminko/VRCS/compare/0.4.0...0.4.1)

## [0.4.0] - 2026-11-24

#### Features & Improvements

- **UniText**: Added UniText avatar prop OSC output integration, settings card, and repository link.
- **Player Identity**: Added VRChat player ID setting and self-speaker display across desktop and VR.
- **Chatbox Audio**: Added proximity filtering controls for Chatbox-only capture.
- **Onboarding**: Added theme selector to the onboarding welcome step.

#### Bug Fixes & Improvements

- **Linux VR**: Retained the last surface frame across short GPU stalls and retried snapshots missing frame markers.
- **VR Overlay**: Enforced surface paint serial ordering and improved error notice presentation.
- **Updater & Diagnostics**: Improved update checks, capture diagnostics, settings UI, and localization coverage.

---

#### 新功能与体验优化

- **UniText**：新增 UniText 虚拟形象参数 OSC 输出集成、设置卡片及仓库链接。
- **玩家身份**：新增 VRChat 玩家 ID 设置，并在桌面端与 VR 端支持己方发言人展示。
- **Chatbox 音频**：为仅采集 Chatbox 的模式新增距离过滤控制。
- **引导流程**：在首次启动欢迎步骤中新增主题选择器。

#### 问题修复与体验改进

- **Linux VR**：在短暂 GPU 卡顿期间保留上一帧画面，并对缺少帧标记的快照自动重试。
- **VR 覆盖层**：强制保证表面绘制的串行顺序，并优化错误提示的展示形式。
- **更新器与诊断**：改进更新检查、音频采集诊断、设置界面与多语言本地化覆盖。

---

#### 新機能と改善

- **UniText**: UniText アバターパラメーターへの OSC 出力連携、設定カード、リポジトリリンクを追加しました。
- **プレイヤー識別**: VRChat プレイヤー ID 設定を追加し、デスクトップおよび VR での自身の話者表示に対応しました。
- **Chatbox 音声**: Chatbox 専用キャプチャ向けの近接距離フィルタリング制御を追加しました。
- **オンボーディング**: 初回セットアップのようこそ画面にテーマ選択を追加しました。

#### 不具合修正と改善

- **Linux VR**: 短時間の GPU ストール時に直前フレームを保持し、フレームマーカーが欠落したスナップショットを再試行するようにしました。
- **VR オーバーレイ**: サーフェス描画の順次実行を強制し、エラー通知の表示を改善しました。
- **アップデーターと診断**: 更新チェック、キャプチャ診断、設定 UI、ローカライズ対応範囲を改善しました。
