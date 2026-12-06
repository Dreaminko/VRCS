<!--
  VRCS Release Changelog
  Use headings in the format: ## [x.y.z] - YYYY-MM-DD
  The release pipeline extracts the matching ## [x.y.z] section for latest.json and GitHub Release notes.
  In-app viewer splits bilingual `---` sections automatically, or you can wrap sections with
  optional HTML comment markers (vrcs-lang:en, vrcs-lang:zh-CN, vrcs-lang:ja-JP, vrcs-lang:common).
-->

# Changelog

## [0.4.10] - 2026-12-06

#### Features & Improvements

- **Custom local GGUF model runtime & management (`local_llama`)**: Added a GGUF header/metadata inspector (with split-shard detection, `mmproj` multimodal pairing, memory estimation, and large tokenizer metadata array support), a reference-only local model registry (`CustomLocalModels`), and managed `llama-server` lifecycle management (`LocalLlamaRuntime`) supporting Vulkan/CPU execution, GPU layer offloading, per-slot context scaling, parallel slots (`1..=4`), thread tuning, Jinja templating, reasoning format, request timeouts, and idle auto-unload. Wired the managed `local_llama` provider into `LlmClient` and `/api/local-models/llama/*` REST endpoints (`status`, `inspect`, `import`, load/unload, update/delete, and text/vision connection tests), alongside `LlamaCpp` thinking control and `<think>` tag filtering.
- **Local Models settings reorganization & Cloud/Local model toggle**: Added `CustomLocalModelsPanel` and `CustomLocalModelDialog` for inspecting, importing, configuring, loading, and testing custom local GGUF models, extracted the shared `llama.cpp` runtime installer into a standalone `LlamaRuntimePanel` in `LocalModelsSection` (placing OCR models above custom local models), and added a Cloud / Local toggle in `ModelSelectionField` for text generation, translation, and vision bindings.
- **Groq default vision capability & provider tests**: Enabled `image_understanding` in Groq's default capability set and expanded provider catalog and validation test coverage for Alibaba Token Plan, Qwen Cloud, and MiMo.

#### Bug Fixes & Improvements

- **PLaMo translation model revision & ModelScope mirrors**: Updated the PLaMo 3 translate 0.8B Q4_K_M revision, byte size, SHA-256, and license checksums, added pinned ModelScope mirror entries with tests, and unified asset downloads via `download_file_from_sources`.
- **Local model paths, validation & UI polish**: Normalized Windows verbatim (`\\?\`) paths for display and storage, allowed the managed `local_llama` profile during settings validation updates, and aligned custom local GGUF dialog inputs, parallel slot steppers, and tooltips with the VRCS design system.

---

#### 新功能与体验优化

- **自定义本地 GGUF 模型运行时与管理（`local_llama`）**：新增 GGUF 文件头与元数据解析器（支持分片模型检测、`mmproj` 多模态投影配对、显存／内存占用估算以及大型分词器元数据数组解析）、基于本地文件引用的自定义模型注册表（`CustomLocalModels`）以及受管 `llama-server` 生命周期管理（`LocalLlamaRuntime`），支持 Vulkan/CPU 执行模式、GPU 层数卸载、按并发槽位缩放上下文长度、并发槽位数（`1..=4`）、线程数、Jinja 模板、推理格式、请求超时及空闲自动卸载。同时将受管 `local_llama` 提供方接入 `LlmClient` 与 `/api/local-models/llama/*` REST 接口（状态查询、检测、导入、加载／卸载、更新／删除及文本／视觉连通性测试），并支持 `LlamaCpp` 思考模式控制与 `<think>` 标签过滤。
- **本地模型设置重组与云端／本地模型切换**：新增 `CustomLocalModelsPanel` 与 `CustomLocalModelDialog` 用于检测、导入、配置、加载和测试本地 GGUF 模型；将共享 `llama.cpp` 运行时安装面板抽离为 `LocalModelsSection` 中独立的 `LlamaRuntimePanel`（并将 OCR 模型面板调整至自定义本地模型之前），同时在 `ModelSelectionField` 中为文本生成、翻译与视觉模型绑定新增云端／本地切换开关。
- **Groq 默认视觉能力与提供方测试扩展**：在 Groq 默认能力中启用 `image_understanding`，并补充了阿里云 Token Plan、Qwen Cloud 与 MiMo 的提供方目录与校验测试覆盖。

#### 问题修复与体验改进

- **PLaMo 本地翻译模型修订与 ModelScope 镜像**：更新了 PLaMo 3 translate 0.8B Q4_K_M 的版本修订号、字节大小、SHA-256 与许可证校验和，新增固定版本的 ModelScope 镜像源及测试，并统一复用 `download_file_from_sources` 下载模型资源。
- **本地模型路径清理、配置校验与界面打磨**：清理 Windows 逐字路径前缀（`\\?\`）以提升展示与存储可读性，允许在设置更新校验中使用受管 `local_llama` 配置档案，并统一调整自定义本地 GGUF 弹窗输入框、并发槽位步进器排版与按钮提示样式以契合 VRCS 设计规范。

---

#### 新機能と改善

- **カスタムローカル GGUF モデルランタイムと管理（`local_llama`）**: 分割シャード検出、`mmproj` マルチモーダル組み合わせ、メモリ使用量見積もり、大規模トークナイザメタデータ配列に対応した GGUF インスペクタ、参照専用ローカルモデルレジストリ（`CustomLocalModels`）、および Vulkan/CPU 実行・GPU レイヤーオフロード・スロットごとのコンテキストスケーリング・並列スロット（`1..=4`）・スレッド数・Jinja テンプレート・推論フォーマット・リクエストタイムアウト・アイドル自動アンロードを備えた `llama-server` ランタイム管理（`LocalLlamaRuntime`）を追加しました。さらに `local_llama` プロバイダーを `LlmClient` および `/api/local-models/llama/*` REST API（状態確認・検査・インポート・ロード／アンロード・更新／削除・テキスト／視覚テスト）に統合し、`LlamaCpp` の思考制御と `<think>` タグフィルタリングに対応しました。
- **ローカルモデル設定の再構成とクラウド／ローカル切り替え**: ローカル GGUF モデルの検査・インポート・設定・ロード・テストを行う `CustomLocalModelsPanel` と `CustomLocalModelDialog` を追加し、共有 `llama.cpp` ランタイム導入 UI を `LocalModelsSection` 内の独立した `LlamaRuntimePanel` へ分離しました（OCR モデルパネルをカスタムローカルモデルの上位に配置）。あわせて `ModelSelectionField` にテキスト生成・翻訳・視覚バインディング用のクラウド／ローカル切り替えスイッチを追加しました。
- **Groq 既定視覚対応とプロバイダーテスト拡充**: Groq の既定機能に `image_understanding` を有効化し、Alibaba Token Plan、Qwen Cloud、MiMo のプロバイダーカタログおよび検証テストを追加しました。

#### 不具合修正と改善

- **PLaMo 翻訳モデル更新と ModelScope ミラー追加**: PLaMo 3 translate 0.8B Q4_K_M のリビジョン、バイトサイズ、SHA-256、ライセンスチェックサムを更新し、バージョン固定の ModelScope ミラーとテストを追加、アセットダウンロードを `download_file_from_sources` に統一しました。
- **ローカルモデルパス整形・設定検証・UI 調整**: Windows の逐語的パスプレフィックス（`\\?\`）を整形して可読性を向上し、設定更新時の検証で管理対象 `local_llama` プロファイルを許可するとともに、カスタムローカル GGUF ダイアログの数値入力欄、並列ステッパーのタイポグラフィ、ツールチップを VRCS デザインシステムに合わせて統一しました。

**Full Changelog / 完整变更 / 変更履歴** · [0.4.9...0.4.10](https://github.com/Dreaminko/VRCS/compare/0.4.9...0.4.10)

## [0.4.9] - 2026-12-05

#### Features & Improvements

- **Inline subtitle word breakdown, long-press gestures & streaming quick analysis**: Added inline word-for-word breakdown segments directly inside subtitle bubbles with aligned translation hover/selection, `SubtitleWordTooltip`, and direct per-word Anki card export. Added `useBubbleLongPress` with an animated hold ring and bounce trigger: left-click long-press runs inline word breakdown, while right-click long-press runs inline sentence analysis without auto-opening the popover (preserving short right-click and press-down deferred context menus across single and multi-selected bubbles). Streamed quick sentence analysis into `SubtitleAnalysisPopover` with cancel, retry, reanalyze, and detached layout fallback, and refined `SubtitleContextMenu` action icons and per-task loading states.
- **Learning-language-oriented bilingual capture & side swapping**: Oriented bilingual subtitle captures toward the configured learning language while preserving `source_text` and `source_language`, persisted `source_translation_language` in SQLite (schema v12), and validated translation language compatibility before reusing stored translations in Core and fill-in-the-blank generation. Preserved detected item languages over mismatched presets, added **Study translation instead** and **Swap sides** actions in `LearningItemDetail` and `FillBlankBuilder`, and refined `LearningLanguagePresetField` with an inline fallback toggle and default badge.
- **Configurable 12-hour & 24-hour time format**: Added a configurable **Time format** preference (`system`, `12h`, `24h`) in System Settings with cross-window synchronization, applied across live subtitles, conversation lists and notices, learning inbox/source browsers, and update check timestamps across all four locales.

#### Bug Fixes & Improvements

- **Shared analysis styling & Rust lint compliance**: Extracted shared `.learning-analysis` and `.learning-disclosure` rules into `styles/components/learning-analysis.css` for both the learning workspace and subtitle analysis popover, and grouped `validate_item_fields` arguments into `ItemFieldRefs` in `vrcs-core` to satisfy `clippy::too_many_arguments`.

---

#### 新功能与体验优化

- **字幕气泡内逐词拆解、双键长按触发与流式快捷解析**：在字幕气泡内直接展示逐词拆解分段，支持原文与译文词级悬停／选中联动、`SubtitleWordTooltip` 释义浮窗以及单次多词直接导出 Anki 卡片。新增 `useBubbleLongPress` 环绕进度条与回弹长按触发：左键长按触发气泡内逐词拆解，右键长按在单条或多选字幕气泡上直接运行内联句型解析且不自动弹出浮窗（同时兼容常规短按右键与按下即触发的延迟上下文菜单）。为 `SubtitleAnalysisPopover` 接入流式句型解析、取消／重试／重新解析与脱离锚点回退布局，并细化 `SubtitleContextMenu` 菜单图标与分任务加载状态。
- **面向学习语言的跨语种采集与正反侧对调**：双语字幕采集现默认面向目标学习语言组织学习内容并完整保留 `source_text` 与 `source_language`，在 SQLite（Schema v12）中持久化 `source_translation_language`，并在核心服务与填空卡生成中校验翻译语言兼容性。当预设学习语言与条目检测语言不一致时优先保留条目检测语言；在学习详情与填空卡构建器中新增 **改学译文侧** 与 **对调两侧** 操作，并优化语言预设的自动回退切换按钮与默认标签展示。
- **可配置的 12 小时制与 24 小时制时间格式**：在系统设置中新增 **时间格式** 选项（跟随系统、12 小时制、24 小时制）并支持跨窗口实时同步，统一应用于实时字幕、对话列表与提示、学习收件箱／素材浏览及检查更新时间戳（覆盖全部四套语言包）。

#### 问题修复与体验改进

- **共用解析样式抽离与 Rust 代码规范修复**：抽离学习工作区与字幕解析浮窗共用的 `.learning-analysis` 与 `.learning-disclosure` 样式至 `styles/components/learning-analysis.css`，并将 `vrcs-core` 中 `validate_item_fields` 的参数收敛为 `ItemFieldRefs` 以满足 `clippy::too_many_arguments` 检查。

---

#### 新機能と改善

- **字幕バブル内での逐語解説・長押しジェスチャー・ストリーミング簡易解析**: 字幕バブル内に逐語解説セグメントを直接表示し、対訳のホバー／選択連動、`SubtitleWordTooltip`、および選択単語の直接 Anki エクスポートに対応しました。アニメーション付きホールドリングとバウンスを備えた `useBubbleLongPress` を追加し、左長押しでバブル内逐語解説、右長押しでポップオーバーを自動表示せずに単体・複数選択バブルへインライン文型解析を実行できるようにしました（通常の短押し右クリックおよび押下時コンテキストメニューの遅延表示にも対応）。さらに `SubtitleAnalysisPopover` でのストリーミング解析（キャンセル・再試行・再解析・デタッチ時レイアウトフォールバック対応）と `SubtitleContextMenu` のアイコン・タスク別ローディング表示を改善しました。
- **学習言語向けバイリンガル取り込みと表裏入れ替え**: バイリンガル字幕の取り込みを学習言語向けに向き付け（`source_text` と `source_language` は保持）、SQLite（スキーマ v12）に `source_translation_language` を永続化し、コアおよび穴埋めカード生成で保存済み訳文の言語整合性を検証するようにしました。プリセットと検出言語が異なる場合はアイテムの検出言語を優先して保持し、学習詳細および穴埋めカード作成画面に **翻訳側を学習** と **左右を入れ替え** 操作を追加、さらに学習言語プリセットのフォールバック切り替えボタンと既定バッジ表示を整えました。
- **12 時間制・24 時間制の時刻形式設定**: システム設定にクロスウィンドウ同期対応の **時刻の形式** 設定（システムに従う・12時間制・24時間制）を追加し、リアルタイム字幕、会話一覧・通知、学習受信トレイ／素材ブラウザ、および更新確認タイムスタンプ全体（4 ロケール対応）に統一適用しました。

#### 不具合修正と改善

- **解析スタイルの共通化と Rust Lint 修正**: 学習ワークスペースと字幕解析ポップオーバーで共有する `.learning-analysis`／`.learning-disclosure` スタイルを `styles/components/learning-analysis.css` に抽出し、`vrcs-core` の `validate_item_fields` 引数を `ItemFieldRefs` にまとめて `clippy::too_many_arguments` を解消しました。

**Full Changelog / 完整变更 / 変更履歴** · [0.4.8...0.4.9](https://github.com/Dreaminko/VRCS/compare/0.4.8...0.4.9)

## [0.4.8] - 2026-12-04

#### Features & Improvements

- **Interactive Fill-in-the-Blank card builder, Anki choice styling & auto-save drafts**: Added a **Fill-in-the-Blank** learning card workflow (`FillBlankBuilder` and `/api/learning/items/{id}/fill-blank/` endpoints) supporting cross-lingual word clicking and alignment, random blank selection, configurable choice counts and shuffling, matching-conjugation distractors, optional native translation on the front, and offline basic multi-blank generation. Styled exported Anki fill-in-the-blank cards with scoped light/dark themes, language attributes, blank pills, and interactive clickable choice buttons that fill blanks and reveal answers. Enabled automatic saving for edited card drafts and direct **Add to Anki** / **Update in Anki** export without a separate save step.
- **SSE streaming for Learning, Selection AI & Vision**: Added end-to-end Server-Sent Events streaming across Core, desktop, and VR runtimes (`streamCoreSse`, OpenAI Responses SSE streaming, partial JSON extraction, and streaming `VisionProgress`). Learning analysis, card draft generation, Selection AI replies, and Vision answers now stream incrementally with cancellation, auto-scroll controls, and cached GPU UI markdown parsing.
- **Gemini Live Translate upgraded to `gemini-4-live-translate`**: Bumped the config schema to v51 and migrated the default `gemini_live_translate` model from `gemini-3.5-live-translate-preview` to `gemini-4-live-translate`. Added sliding-window context compression, session resumption handles, `goAway` graceful handoff, `systemInstruction` context/glossary injection, permanent auth failure detection, and dedicated `TranslatedLane` / `SourceOnlyLane` state machines with extended pre-roll and silence-flush draining.
- **Unified inline alerts & API profile quick-jump**: Introduced a shared `InlineAlert` component (`error`, `warning`, `info`) across desktop views, popovers, onboarding, subtitles, updates, and settings, refined `ErrorBanner` narrow-viewport wrapping and `WarningDialog` styling, and added an **Open API profiles** quick-jump action on API/authentication errors across all four locales.
- **Core, VR GPU UI & desktop performance optimizations**: Added idle unload timers for Qwen ASR and PLaMo runtimes, shared Silero session caching with a dedicated VAD worker, Smart Turn unload on stop, energy pre-gating, faster player-audio scanning/NIC narrowing/track parking, streaming Yomitan term bank parsing, SQLite pragma tuning, single-pass VRChat log scanning, and lowered background thread priorities. Optimized the VR D3D11 painter with lazy scratch targets, scissor clipping, coalesced atlas uploads, allocation-free text shaping caches, and GPU resource release on detach/idle hide. Split desktop CSS bundles, lazy-loaded secondary shells and dialogs while loading settings sections eagerly without Suspense flicker, moved audio level meters to `requestAnimationFrame` DOM updates, and throttled hidden-window polling/partials.

#### Bug Fixes & Improvements

- **Core, Tauri & desktop error handling and resilience**: Added download panic guards and unpoisoned mutex recovery across Qwen, OCR, and local translation downloads; redacted Core session tokens, `reqwest` URLs, and Windows environment path prefixes from logs/errors; enforced profile timeouts on DeepL and Microsoft translators; reallocated the Core port on launch retry, lowered main WebView memory when minimized, and logged desktop OCR/vision shortcut failures. Added `SectionErrorBoundary`, single-error dismissal, jittered WebSocket reconnect backoff with auth-close transport refresh, 120s timeout and abortable polling for dictionary imports, and async rollback guards.
- **Animated list FLIP stability & CI/build fixes**: Stabilized `useAnimatedList` FLIP transitions with container-relative layout measurements and active animation tracking, applied smooth list animations to `LearningLanguagePresetField` with browser regression tests, resolved Rust Clippy warnings and Linux `cfg(windows)` gating (`TapResampler::output_rate`, `HubInner::engine_mut`), and streamlined CI/release/nightly/preview workflows with Linux `lld` linking and draft-release protection.

---

#### 新功能与体验优化

- **交互式填空卡构建器、Anki 互动选项样式与草稿自动保存**：新增 **填空卡** 制作流程（`FillBlankBuilder` 与 `/api/learning/items/{id}/fill-blank/` 接口），支持跨语种点选与词级对齐、随机选词、可配置选项数量与打乱、形态一致干扰项、正面可选显示母语译文，以及离线基础多空卡片生成；为导出的 Anki 填空卡新增独立明暗主题样式、语言属性、挖空胶囊与可点击填入并揭晓答案的互动选项按钮。同时支持编辑卡片草稿自动保存，可直接 **添加到 Anki** / **更新 Anki 卡片**，无需额外手动保存。
- **学习解析、划词 AI 与视觉问答 SSE 流式输出**：在核心服务、桌面端与 VR 运行时打通 SSE 流式响应（`streamCoreSse`、OpenAI Responses SSE 流式解析、增量 JSON 提取与流式 `VisionProgress`）。学习解析、卡片草稿生成、划词 AI 回答及视觉问答现已支持逐段实时呈现、请求取消、自动滚动控制以及 VR GPU UI 的 Markdown 解析缓存。
- **Gemini Live Translate 升级至 `gemini-4-live-translate`**：配置架构升级至 v51，将默认 `gemini_live_translate` 模型由 `gemini-3.5-live-translate-preview` 迁移至 `gemini-4-live-translate`。新增滑动窗口上下文压缩、会话恢复句柄、`goAway` 平滑交接、`systemInstruction` 语境与术语表注入、永久认证失败检测，并拆分为独立的 `TranslatedLane` 与 `SourceOnlyLane` 状态机以强化预录缓冲与静音排空。
- **统一内联提示与 API 配置快捷跳转**：新增通用 `InlineAlert` 组件（支持 `error`、`warning`、`info` 样式）并统一替换桌面端各页面、浮窗、引导、字幕、更新与设置中的内联提示；优化窄视口下的 `ErrorBanner` 换行与 `WarningDialog` 样式，并为 API／认证类错误横幅新增四语 **前往 API 配置** 一键跳转按钮。
- **核心服务、VR GPU UI 与桌面端性能优化**：为本地 Qwen ASR 与 PLaMo 运行时新增空闲自动卸载计时器，引入共享 Silero 会话缓存与独立 VAD 工作线程、停止时卸载 Smart Turn 与能量预门控；优化玩家音频扫描、活跃网卡收窄、音轨驻留、Yomitan 词库流式解析、SQLite 参数调优、单遍 VRChat 日志扫描与后台线程降优先级。在 VR D3D11 绘制管线中采用按需分配暂存目标、裁剪矩形、合并图集上传、零分配排版缓存与分离／隐藏时释放 GPU 资源。桌面端拆分 CSS 包体并懒加载次级窗口与弹窗（设置页改为直接静态加载以消除切换闪烁），将音频电平表改为 `requestAnimationFrame` 直接更新 DOM，并在窗口隐藏时暂停实时中间字幕与放缓健康检查轮询。

#### 问题修复与体验改进

- **核心服务、Tauri 与桌面端容错与隐私脱敏加固**：为 Qwen、OCR 与本地翻译模型下载添加 panic 防护与锁恢复；对日志及错误中的核心会话令牌、`reqwest` URL 与 Windows 环境变量路径前缀进行脱敏；为 DeepL 与 Microsoft 翻译器强制应用配置超时；核心启动重试时重新分配端口、最小化时降低主 WebView 内存并记录 OCR／视觉快捷键触发错误。桌面端新增 `SectionErrorBoundary` 局部错误边界、单条错误关闭、带抖动的 WebSocket 重连退避与鉴权断连刷新、词典导入 120 秒超时与可取消轮询及异步回滚保护。
- **列表 FLIP 动画稳定性与 CI／构建修复**：通过容器相对坐标测量与活跃动画追踪稳定 `useAnimatedList` 的 FLIP 过渡效果，并为 `LearningLanguagePresetField` 添加平滑动画与浏览器回归测试；修复 Rust Clippy 警告与 Linux 平台 `cfg(windows)` 条件编译门控（`TapResampler::output_rate`、`HubInner::engine_mut`），并精简 CI／发布／Nightly／预览工作流（启用 Linux `lld` 链接与草稿发布保护）。

---

#### 新機能と改善

- **インタラクティブな穴埋めカード作成・Anki 選択肢スタイル・下書き自動保存**: 対訳連動クリックと単語対応付け、ランダム選択、選択肢数・シャッフル設定、活用一致の誤答選択肢、表面の母語訳表示切り替え、オフラインでの基本複数空欄生成に対応した **穴埋めカード** 作成機能（`FillBlankBuilder` および `/api/learning/items/{id}/fill-blank/` API）を追加しました。エクスポートされる Anki カードにはライト／ダーク対応のスコープ CSS、言語属性、空欄ピル、およびクリックして空欄を埋め正解を確認できるインタラクティブな選択肢ボタンを備えています。また、カード下書きの編集内容を自動保存し、別途保存せずに直接 **Anki に追加**／**Anki のカードを更新** できるようになりました。
- **学習分析・選択 AI・視覚 Q&A の SSE ストリーミング出力**: コア・デスクトップ・VR ランタイム全体で SSE ストリーミング（`streamCoreSse`、OpenAI Responses SSE、部分 JSON 抽出、ストリーミング `VisionProgress`）に対応しました。学習分析、カード下書き生成、選択テキスト AI、視覚 Q&A の応答がリアルタイムに逐次表示され、キャンセルや自動スクロール制御、VR GPU UI の Markdown パースキャッシュも備えています。
- **Gemini Live Translate を `gemini-4-live-translate` へアップグレード**: 設定スキーマを v51 へ更新し、既定の `gemini_live_translate` モデルを `gemini-3.5-live-translate-preview` から `gemini-4-live-translate` へ移行しました。スライディングウィンドウによるコンテキスト圧縮、セッション再開ハンドル、`goAway` の円滑な引き継ぎ、`systemInstruction` による文脈・用語集注入、恒久的な認証エラー検出を追加し、`TranslatedLane`／`SourceOnlyLane` の専用ステートマシン分割とプリロール・無音フラッシュ処理を強化しました。
- **インライン通知の統一と API プロファイルへのクイック移動**: 共通の `InlineAlert` コンポーネント（`error`・`warning`・`info`）を導入し、デスクトップ各画面・ポップオーバー・オンボーディング・字幕・更新・設定のインライン通知を統一しました。狭幅時の `ErrorBanner` 折り返しと `WarningDialog` 表示を整え、API／認証エラー発生時に 4 言語対応の **API プロファイルへ** ボタンから即座に設定画面へ移動できるようにしました。
- **コア・VR GPU UI・デスクトップのパフォーマンス最適化**: Qwen ASR と PLaMo ランタイムのアイドル自動アンロード、共有 Silero セッションキャッシュと専用 VAD ワーカー、停止時の Smart Turn 解放、エネルギー事前ゲート、プレイヤー別音声スキャン・NIC 絞り込み・トラック待機・Yomitan ストリーミング解析・SQLite チューニング・単一パス VRChat ログ走査・バックグラウンドスレッド優先度低下を実装しました。VR D3D11 描画ではスクラッチターゲットの遅延確保、シザークリッピング、アトラス転送統合、割り当て削減キャッシュ、非表示・切断時の GPU リソース解放を実施しました。デスクトップでは CSS バンドル分割と補助画面の遅延読み込み（設定セクションは Suspense ちらつき防止のため即時読み込み）、音声レベルメーターの `requestAnimationFrame` 更新、ウィンドウ非表示時のポーリング・中間字幕抑制を行っています。

#### 不具合修正と改善

- **コア・Tauri・デスクトップの耐障害性とログ秘匿化の強化**: Qwen・OCR・ローカル翻訳モデルのダウンロードにパニック保護とミューテックス復旧を追加し、コアのセッショントークン、`reqwest` エラーの URL、Windows 環境変数パスをログ・エラーから秘匿化しました。DeepL／Microsoft 翻訳のプロファイルタイムアウト適用、コア起動リトライ時のポート再確保、最小化時のメイン WebView メモリ削減、OCR／視覚ショートカット失敗のログ記録を実施しました。デスクトップでは `SectionErrorBoundary`、エラーの個別非表示、ジッター付き WebSocket 再接続バックオフと認証切断時のトランスポート更新、辞書インポートの 120 秒タイムアウト・中断可能ポーリング、非同期ロールバック保護を追加しています。
- **リスト FLIP アニメーション安定化と CI／ビルド修正**: コンテナ基準のレイアウト計測とアクティブアニメーション追跡により `useAnimatedList` の FLIP 遷移を安定化し、`LearningLanguagePresetField` への滑らかなアニメーション適用とブラウザ回帰テストを追加しました。あわせて Rust Clippy 警告と Linux 向け `cfg(windows)` ガード（`TapResampler::output_rate`、`HubInner::engine_mut`）を修正し、Linux の `lld` リンクやドラフトリリース保護を含む CI／リリース／Nightly／プレビューワークフローを効率化しました。

**Full Changelog / 完整变更 / 変更履歴** · [0.4.7...0.4.8](https://github.com/Dreaminko/VRCS/compare/0.4.7...0.4.8)

## [0.4.7] - 2026-12-02

#### Features & Improvements

- **Learning card templates, custom analysis blocks & word-for-word breakdown**: Added a **word-for-word breakdown** analysis & Anki card mode (with segment readings, sentence translations, front notes, bulleted lists, and breakdown tags), customizable **Card Template Layouts** (`CardTemplateLayoutEditor`) supporting user-defined **custom analysis blocks**, inline card and per-block editing with `Ctrl/Cmd+S` saving, and a reorganized card editor header and toolbar.
- **Learning language presets & server-backed inbox filtering**: Added **speaking and explanation language presets** with per-item overrides and one-click language swap. Added server-backed learning inbox kind and debounced text search filtering, cached tab state, local-midnight Today filtering, keyboard arrow navigation, request cancellation, and subtitle bubble retry error tooltips.
- **Multi-turn Selection AI & dictionary lookup performance**: Added **multi-turn follow-up conversations** (up to 6 turns), cancellation, and markdown answers in `SelectionAiPopover`, while preserving AI thread and capture state across Dictionary/AI switches with direct **Open in Learning** navigation. Optimized Yomitan glossary normalization, index-backed prefix/deinflection SQLite queries, 5,000-row batched dictionary deletion, client lookup caching (64 entries), and expandable extra dictionary entries.
- **Cloud ASR segmentation & idle session suspension**: Bypassed local Silero VAD and ONNX Runtime startup preparation for server-segmented (`ServerVad`) and continuous recognition services (preparing lazily only when switching to local VAD), hid unused local VAD controls and disabled auto-only language dropdowns in Recognition settings, and automatically suspended idle `ServerVad` streaming sessions after 30s with instant audio resume.
- **Alibaba Cloud free-tier quota handling & guide links**: Detected Alibaba Cloud DashScope free-tier quota exhaustion (`asr.alibaba_free_tier_exhausted`), stopped automatic reconnect loops across single-stream and per-player pipelines, and surfaced diagnostic feedback with region-aware quota guide links in runtime banners and API Management tests ([@icrazt](https://github.com/icrazt), [#29](https://github.com/Dreaminko/VRCS/pull/29)).
- **VRChat quit auto-archiving & leaner binary packaging**: Integrated `vrchat-output-log` to automatically archive the active non-empty conversation when VRChat exits. Switched ONNX Runtime (`ort`) to on-demand SHA-256 verified downloads via `DownloadSources`, stopped bundling `vulkan-1.dll` in favor of the system Vulkan loader, switched Windows release installers to `downloadBootstrapper`, upgraded `cosmic-text` to `0.18` with build-time locale subsets, and enabled `opt-level = "s"` with fat LTO to shrink release binaries.

#### Bug Fixes & Improvements

- **Dialog dropdown layering, popover tracking & build fixes**: Automatically elevated floating `DropdownField` menus inside `[role=dialog]` modals, smoothed `requestAnimationFrame` anchor updates on selection and subtitle popovers while ignoring internal scrolls, removed redundant release note bullets from update settings, fixed Linux `OnceLock` conditional compilation in `ort_runtime`, restored workspace `rustfmt` compliance ([@icrazt](https://github.com/icrazt), [#30](https://github.com/Dreaminko/VRCS/pull/30)), and refreshed README feature organization across all four languages.

---

#### 新功能与体验优化

- **学习制卡模板、自定义解析块与逐词拆解**：新增 **逐词拆解** 解析与 Anki 制卡模式（支持分段读音、整句翻译、正面注释、项目符号列表与拆解标签）；新增可自定义的 **卡片模板布局编辑器** 与用户自定义 **解析块**，支持卡片及单个解析块的内联编辑、`Ctrl/Cmd+S` 快捷保存，并重构了卡片编辑器标题栏与工具栏操作布局。
- **学习语言预设与服务端收件箱筛选**：新增 **口语与讲解语言预设**、单条记录语言覆盖及一键互换语种功能；新增服务端驱动的收件箱类型与防抖关键词搜索筛选、标签页状态缓存、本地零点“今天”筛选、方向键导航、请求取消以及字幕气泡重试失败提示。
- **划词 AI 多轮追问与词典查询性能优化**：为划词 AI 浮窗新增 **多轮追问**（最多 6 轮对话上下文）、请求取消与 Markdown 回答渲染，并在切换词典／AI 浮窗时保留对话与收藏状态且支持一键 **在学习页面打开**。优化了 Yomitan 释义空白规范化、基于索引的前缀与变形词批量 SQLite 查询、5,000 行分批删词典、前端 64 条缓存以及词典更多释义展开。
- **云端 ASR 分段直连与空闲会话挂起**：针对服务端分段（`ServerVad`）和连续识别服务在启动时跳过本地 Silero VAD 与 ONNX Runtime 准备（仅在切换回本地 VAD 时按需准备），在识别设置中隐藏不适用的本地 VAD 选项并将仅支持自动检测的语言下拉框精简为说明提示；空闲 `ServerVad` 流式会话将在 30 秒无语音和转写更新后自动挂起并在有音频时立即恢复。
- **阿里云免费额度耗尽处理与指引**：精确识别阿里云 DashScope 免费额度耗尽错误（`asr.alibaba_free_tier_exhausted`），在单流与分玩家管线中立即停止无效重连，并在主界面错误横幅与 API 管理测试中显示区分中国大陆／国际版的额度指引链接（[@icrazt](https://github.com/icrazt)，[#29](https://github.com/Dreaminko/VRCS/pull/29)）。
- **VRChat 退出自动归档与安装包瘦身**：接入 `vrchat-output-log` 监听应用退出事件，在 VRChat 关闭时自动归档当前非空对话；将 ONNX Runtime（`ort`）改为通过 `DownloadSources` 按需下载并校验 SHA-256，移除随包捆绑的 `vulkan-1.dll` 以改用系统 Vulkan 加载器，Windows 安装包改用 `downloadBootstrapper`，升级 `cosmic-text` 至 `0.18` 并采用构建期语言子集嵌入与 `opt-level = "s"` + Fat LTO，显著减小构建体积。

#### 问题修复与体验改进

- **弹窗下拉菜单层级、浮窗锚点跟踪与构建修复**：自动提升 `[role=dialog]` 弹窗内 `DropdownField` 浮动菜单层级以解决遮挡问题；通过 `requestAnimationFrame` 平滑同步划词与字幕解析浮窗位置并忽略内部滚动；移除更新设置中的冗余预览条目，修复 `ort_runtime` 在非 Windows 平台下的条件编译，恢复工作区 `rustfmt` 格式检查（[@icrazt](https://github.com/icrazt)，[#30](https://github.com/Dreaminko/VRCS/pull/30)），并优化了四语 README 的功能结构与折叠展示。

---

#### 新機能と改善

- **学習カードテンプレート・カスタム解析ブロック・逐語解説**: 分節読み仮名、文全体の翻訳、表面ノート、箇条書き、専用タグに対応した **逐語解説** 解析および Anki カード生成モードを追加しました。また、項目順や表示をカスタマイズできる **カードテンプレート編集** とユーザー定義の **カスタム解析ブロック**、カード／ブロック単位のインライン編集（`Ctrl/Cmd+S` 保存対応）、および整理されたエディターヘッダー・ツールバーを実装しました。
- **学習言語プリセットとサーバー側受信トレイ絞り込み**: **発話言語・解説言語プリセット**、アイテムごとの個別言語設定、ワンクリック言語入れ替えを追加しました。さらにサーバー側での種別・デバウンス検索フィルタリング、タブ状態キャッシュ、ローカル時刻基準の「今日」フィルター、矢印キー移動、解析キャンセル、字幕バブルの再試行エラーツールチップに対応しました。
- **選択テキスト AI のマルチターン質問と辞書検索の高速化**: 選択 AI ポップオーバーで **マルチターン追質問**（最大 6 ターン）、リクエストキャンセル、Markdown 回答表示に対応し、辞書／AI 切り替え時の会話・学習保存状態の保持と **学習画面で開く** 導線を追加しました。Yomitan 空白正規化、インデックス活用の前方一致・活用形一括 SQLite 検索、5,000 件バッチ削除、フロントエンド 64 件キャッシュ、追加候補の展開により辞書応答性を大幅に向上しています。
- **クラウド ASR セグメンテーション連携と待機セッション自動休止**: サーバー側区間分割（`ServerVad`）および連続認識サービス利用時に起動時のローカル Silero VAD と ONNX Runtime 準備をスキップし（ローカル VAD 切り替え時のみ遅延準備）、認識設定から不要なローカル VAD 設定と自動検出専用言語の無効ドロップダウンを整理しました。また、発話・文字起こし更新のない待機 `ServerVad` セッションを 30 秒後に自動休止し、音声入力時に即座に再開するようにしました。
- **Alibaba Cloud 無料枠上限の検出と案内リンク**: DashScope の無料枠枯渇（`asr.alibaba_free_tier_exhausted`）を検出して単一ストリーム／プレイヤー別パイプラインの不要な再接続ループを停止し、エラーバナーと API 管理の接続テストにリージョン別の案内ガイドリンクを表示するようにしました（[@icrazt](https://github.com/icrazt), [#29](https://github.com/Dreaminko/VRCS/pull/29)）。
- **VRChat 終了時の自動アーカイブとバイナリ軽量化**: `vrchat-output-log` を導入し、VRChat 終了時に空でない現在の会話を自動アーカイブするようにしました。さらに ONNX Runtime（`ort`）を `DownloadSources` 経由の SHA-256 検証付きオンデマンドダウンロードへ移行し、同梱の `vulkan-1.dll` 配布を廃止してシステム Vulkan ローダーを使用、Windows インストーラーを `downloadBootstrapper` へ変更、`cosmic-text` 0.18 更新・ビルド時ロケールサブセット抽出・`opt-level = "s"` + Fat LTO により配布サイズを削減しました。

#### 不具合修正と改善

- **ダイアログ内ドロップダウン階層・追従改善・ビルド修正**: `[role=dialog]` 内の `DropdownField` メニューが最前面に表示されるよう自動調整し、選択・字幕解析ポップオーバーの `requestAnimationFrame` 位置追従を内部スクロール除外で安定化しました。また、更新設定の冗長なプレビュー箇条書きを削除し、`ort_runtime` の非 Windows 環境向け条件付きコンパイル修正、ワークスペースの `rustfmt` 準拠復元（[@icrazt](https://github.com/icrazt), [#30](https://github.com/Dreaminko/VRCS/pull/30)）、および 4 言語 README の構成整理を実施しました。

**Full Changelog / 完整变更 / 変更履歴** · [0.4.6...0.4.7](https://github.com/Dreaminko/VRCS/compare/0.4.6...0.4.7)

## [0.4.6] - 2026-11-30

#### Features & Improvements

- **Managed `llama.cpp` runtime upgrade to `b12774` (`v1.1.0`) & update notices**: Upgraded the pinned shared `llama.cpp` runtime (for local Qwen ASR and local PLaMo translation) from `b11501` to `b12774` via a centralized asset manifest (`core/assets/llama-runtime.json`) and update script (`scripts/update-llama-runtime.ps1`). Added automatic detection of outdated managed runtime installations, an in-app **llama.cpp runtime update** banner (`RuntimeUpdateNotice`) with one-click download/cancel progress and a **Manage models** shortcut, updated status and update prompts in Local Models and Local Translation settings, and automatic cleanup of older managed runtime directories after activating a new version.
- **Unified mirror download sources for GitHub assets & app updates**: Renamed the `modelscope` download source preference to `mirror` (**Mirror source**) with full backward-compatible config deserialization (`#[serde(alias = "modelscope")]`). Extended `DownloadSources` with allowlisted GitHub raw/release mirrors (jsDelivr CDN and GitHub proxy fallbacks) plus dedicated automatic latency probing covering Silero VAD, PaddleOCR, `llama.cpp` runtimes, and Stable/Nightly desktop app update checks and installer downloads.

#### Bug Fixes & Improvements

- **Faster failover & cleaner progress on fallback**: Reduced non-final download source retry attempts to 2, tightened HTTP connect/read timeouts (`12s` / `30s`), reset app-updater progress and speed sampling when switching to a fallback download URL, and restored `mountedRef` initialization on re-mount in `LocalTranslationPanel`.

---

#### 新功能与体验优化

- **托管 `llama.cpp` 运行时升级至 `b12774`（`v1.1.0`）与更新提示**：将本地 Qwen 语音识别与本地 PLaMo 翻译共用的 `llama.cpp` 固定运行时版本由 `b11501` 升级至 `b12774`，并迁移为统一的资源清单（`core/assets/llama-runtime.json`）与更新脚本（`scripts/update-llama-runtime.ps1`）。新增旧版运行时自动检测与应用内 **llama.cpp 运行时更新** 横幅提示（支持一键更新、取消与进度显示，以及 **前往模型管理** 快捷跳转），在本地模型与本地翻译设置中区分首次下载与版本更新状态，并在新版本激活后自动清理旧版托管运行时目录。
- **统一镜像下载源，覆盖 GitHub 资源与应用更新**：将下载源配置项 `modelscope` 更名为 `mirror`（**镜像源**），并通过 `serde` 别名保持对旧配置的向后兼容。扩展 `DownloadSources`，为白名单内的 GitHub Raw 与 Release 资源（Silero VAD、PaddleOCR、`llama.cpp` 运行时以及桌面端稳定版／Nightly 更新检查与安装包下载）提供 jsDelivr CDN 与多组 GitHub 代理镜像及独立的自动测速探测。

#### 问题修复与体验改进

- **更快的镜像回退与进度重置**：将非末尾下载源的重试次数调整为 2 次，收紧 HTTP 连接与读取超时（`12s` / `30s`）；在应用更新切换备用下载源时重置进度与速度采样；修复 `LocalTranslationPanel` 重新挂载时 `mountedRef` 状态未重置的问题。

---

#### 新機能と改善

- **マネージド `llama.cpp` ランタイムを `b12774`（`v1.1.0`）へ更新・ランタイム更新通知を追加**: ローカル Qwen ASR およびローカル PLaMo 翻訳で共有する固定 `llama.cpp` ランタイムを `b11501` から `b12774` へ更新し、一元化されたアセットマニフェスト（`core/assets/llama-runtime.json`）と更新スクリプト（`scripts/update-llama-runtime.ps1`）へ移行しました。古いマネージドランタイムの自動検出、ワンクリック更新・キャンセル・進捗表示・**モデル管理を開く** 導線を備えたアプリ内 **llama.cpp ランタイム更新通知**、ローカルモデル／ローカル翻訳設定での更新状態表示、および新バージョン有効化後の旧ランタイムディレクトリ自動クリーンアップを追加しました。
- **GitHub アセットとアプリ更新を統合したミラーダウンロード元**: ダウンロード元設定 `modelscope` を `mirror`（**ミラー**）へ改称し、旧設定値との後方互換性を維持しました。`DownloadSources` を拡張し、許可リスト内の GitHub Raw／Release アセット（Silero VAD・PaddleOCR・`llama.cpp` ランタイム・Stable／Nightly アプリ更新の確認およびインストーラーダウンロード）に対して jsDelivr CDN と複数の GitHub プロキシミラー、および専用の自動レイテンシ計測を追加しました。

#### 不具合修正と改善

- **フォールバックの高速化と進捗リセットの改善**: 最終候補以外のダウンロード元のリトライ回数を 2 回に短縮し、HTTP 接続／読み取りタイムアウト（`12s` / `30s`）を最適化しました。また、アプリ更新で代替ダウンロード元へ切り替えた際に進捗と速度計測をリセットするよう改善し、`LocalTranslationPanel` 再マウント時の `mountedRef` 初期化を修正しました。

**Full Changelog / 完整变更 / 変更履歴** · [0.4.5...0.4.6](https://github.com/Dreaminko/VRCS/compare/0.4.5...0.4.6)

## [0.4.5] - 2026-11-29

#### Features & Improvements

- **Stereo ZNCC depth estimation & multi-plane VR OCR overlays**: Added stereo ZNCC depth estimation (`ocr_stereo`), multi-plane in-world OCR overlays (`ocr_plane`), and direct GPU rendering (`ocr_scene`). Unified the VR OCR reader's placement rules (world-space anchoring around selection, header drag, wrist attach, and follow-view) with Vision Q&A and floated the bottom capsule toolbar over scrollable content.
- **VR Vision Q&A floating card mode & draft capsule**: Added world-space floating card mode and a draft capsule for Vision Q&A in VR, expanded `vr-preview` with layout edit, vision draft, and consent panels, and placed layout edit toolbar target toggles on a dedicated row.
- **Multimodal vision-model mode for OCR**: Added **Use vision model** in OCR settings to perform OCR recognition and translation directly with a multimodal vision LLM, supporting multiple target languages (or source-only extraction when empty) and wrist-reader fallback when local OCR models are not downloaded.
- **OpenAI-compatible segmented ASR service**: Added an **OpenAI-compatible Transcription** service (`SegmentedUpload` via `/audio/transcriptions`) with dynamic model listing and custom model ID support.
- **Unlimited Vision output limit & streamlined settings**: Made LLM `max_output_tokens` optional across providers by dropping forced output caps, migrated Vision `max_output_tokens` default to `0` (unlimited) and `image_max_edge` to `2048` (schema v49 → v50), standardized slider step sizes, aligned default VR overlay and OCR wrist opacity to `0.90`, and simplified OCR and Vision settings layout and terminology.
- **In-app Release Changelog & unified UI motion**: Added an in-app **Release Changelog** dialog with bundled release notes, live GitHub Releases fetching, and localized section switching, and unified UI motion tokens and animated presence transitions across dialogs, popovers, and panels.
- **Detailed translation model errors & settings jump**: Surfaced specific readiness and validation error details (missing default model, missing/unavailable profile, missing model name, or unsupported language) when enabling translation fails, with a **Go to Model Assignments** quick-jump action ([@Sorakage033](https://github.com/Sorakage033), [#26](https://github.com/Dreaminko/VRCS/pull/26)).

#### Bug Fixes & Improvements

- **Touch & pen window dragging**: Added touch and pen window dragging support on drag regions across desktop, OCR, and Vision windows, tracking OS cursor position during touch drag to eliminate jitter ([@Sorakage033](https://github.com/Sorakage033), [#28](https://github.com/Dreaminko/VRCS/pull/28)).
- **Capture, OCR, translation & player-audio performance**: Optimized desktop capture, local OCR batching, and LLM batch translation; reduced allocations, batched packet IPC, and coalesced status locks in the player-audio pipeline.
- **Validation, model switching & build polish**: Clarified conversation title validation errors, buffered pending default model switches until save, fixed Linux `cfg(windows)` gating and Rust 1.100 clippy warnings, configured NSIS installer/uninstaller icons, and switched dev Cargo debug info to `line-tables-only`.

---

#### 新功能与体验优化

- **立体 ZNCC 深度估计与多平面 VR OCR 贴图**：新增双目立体 ZNCC 深度估计（`ocr_stereo`）、空间多平面 OCR 贴图（`ocr_plane`）及原生 GPU 直接渲染（`ocr_scene`）。统一 VR OCR 阅读器与视觉问答的面板定位规则（围绕选区的世界空间锚定、标题栏拖拽、绑定手腕与跟随视角），并将底部胶囊工具栏悬浮于可滚动内容之上。
- **VR 视觉问答悬浮卡片与草稿胶囊**：为 VR 视觉问答新增世界空间悬浮卡片模式与草稿胶囊；在 `vr-preview` 中补齐布局编辑、视觉草稿与玩家音频授权确认面板，并将布局编辑工具栏的面板显隐切换拆分为独立行。
- **OCR 多模态视觉模型模式**：在 OCR 设置中新增 **使用视觉模型** 模式，支持直接通过多模态视觉 LLM 完成文本识别与翻译，支持配置多个目标语言（留空则仅提取原文），并在未下载本地 OCR 模型时自动回退至手腕面板展示。
- **OpenAI 兼容分段语音识别服务**：新增 OpenAI 兼容分段上传 ASR 转写服务（`/audio/transcriptions`），支持动态拉取模型列表与自定义模型名称。
- **视觉输出上限默认无限制与设置精简**：将核心 LLM 的 `max_output_tokens` 改为可选并移除硬编码输出上限；配置架构升级至 v49 → v50，将视觉默认 `max_output_tokens` 迁移为 `0`（无限制）、默认 `image_max_edge` 提升至 `2048`；统一滑块步长并将 VR 覆盖层与 OCR 手腕默认不透明度对齐为 `0.90`，同时精简 OCR 与视觉设置卡片布局与用语。
- **应用内更新日志与统一动效系统**：新增应用内 **更新日志** 弹窗，支持离线内置日志、实时拉取 GitHub Releases 与按界面语言自动切换说明，并统一全桌面端的动效令牌与出入场过渡动画。
- **翻译模型错误详情与设置跳转引导**：在启用翻译失败时展示具体的模型或配置就绪错误原因（缺少默认翻译模型、未选择配置、未填写模型名、配置不可用或不支持目标语言），并提供 **前往模型分配** 一键跳转按钮（[@Sorakage033](https://github.com/Sorakage033)，[#26](https://github.com/Dreaminko/VRCS/pull/26)）。

#### 问题修复与体验改进

- **触控与手写笔窗口拖拽**：为主窗口、OCR 与视觉窗口的拖拽区域添加触控和手写笔拖拽支持，并在触控拖拽期间跟踪系统光标位置以消除抖动（[@Sorakage033](https://github.com/Sorakage033)，[#28](https://github.com/Dreaminko/VRCS/pull/28)）。
- **采集、OCR、翻译与玩家音频性能优化**：优化桌面捕获、本地 OCR 批处理与 LLM 批量翻译吞吐；在玩家音频管线中减少内存分配、合并数据包 IPC 并优化状态锁竞争。
- **校验、模型切换与构建改进**：明确对话标题校验错误提示，缓存未保存的默认模型切换操作，修复 Linux 编译条件门控与 Rust 1.100 Clippy 警告，配置 NSIS 安装／卸载程序图标，并将 Cargo 开发调试信息调整为 `line-tables-only`。

---

#### 新機能と改善

- **ステレオ ZNCC 深度推定とマルチプレーン VR OCR オーバーレイ**: ステレオ ZNCC 深度推定（`ocr_stereo`）、空間マルチプレーン OCR オーバーレイ（`ocr_plane`）、および直接 GPU 描画（`ocr_scene`）を追加しました。VR OCR リーダーの配置ルール（選択範囲周辺のワールド空間アンカー・ヘッダードラッグ・手首追従・視界追従）を視覚 Q&A と統一し、下部カプセルツールバーをスクロール可能な本文の上にフローティング配置しました。
- **VR 視覚 Q&A フローティングカードと下書きカプセル**: VR の視覚 Q&A にワールド空間フローティングカードモードと下書きカプセルを追加しました。また `vr-preview` にレイアウト編集・視覚下書き・プレイヤー音声同意パネルを追加し、レイアウト編集ツールバーの対象切り替えボタンを専用行へ分離しました。
- **OCR マルチモーダルビジョンモデルモード**: OCR 設定に **ビジョンモデルを使用** モードを追加し、マルチモーダル LLM で文字認識と翻訳を一括実行できるようになりました。複数の翻訳先言語（空の場合は原文抽出のみ）や、ローカル OCR モデル未ダウンロード時の手首パネルフォールバックに対応しています。
- **OpenAI 互換セグメント ASR 文字起こしサービス**: 動的モデル一覧取得およびカスタムモデル名指定に対応した OpenAI 互換の分割アップロード音声認識サービス（`/audio/transcriptions`）を追加しました。
- **視覚 Q&A 出力上限の無制限化と設定 UI の整理**: コア LLM の `max_output_tokens` を任意指定に変更して強制出力上限を撤廃し、設定スキーマを v49 → v50 へ移行して視覚設定の既定 `max_output_tokens` を `0`（無制限）、`image_max_edge` を `2048` に引き上げました。さらにスライダー刻み幅の標準化、VR オーバーレイ／OCR 手首の既定不透明度 `0.90` 統一、OCR・視覚設定のレイアウトと表記の簡素化を行いました。
- **アプリ内変更履歴ダイアログとモーションシステム統一**: バンドル済み変更履歴・GitHub Releases のライブ取得・表示言語別の自動切り替えに対応したアプリ内 **変更履歴** ダイアログを追加し、ダイアログ・ポップオーバー・パネル全体の UI モーショントークンと表示／非表示アニメーションを統一しました。
- **翻訳モデルエラーの詳細表示と設定ジャンプ導線**: 翻訳の有効化に失敗した際の具体的な原因（既定モデル未設定、プロファイル未選択、モデル名未入力、プロファイル利用不可、非対応言語）を通知・設定画面に表示し、「モデルの割り当て」へ直接移動できる導線を追加しました（[@Sorakage033](https://github.com/Sorakage033)、[#26](https://github.com/Dreaminko/VRCS/pull/26)）。

#### 不具合修正と改善

- **タッチおよびペンでのウィンドウドラッグ対応**: デスクトップ・OCR・視覚ウィンドウのドラッグ領域でタッチとペンによるウィンドウ移動に対応し、タッチドラッグ中の OS カーソル位置追跡によりガタつきを解消しました（[@Sorakage033](https://github.com/Sorakage033)、[#28](https://github.com/Dreaminko/VRCS/pull/28)）。
- **キャプチャ・OCR・翻訳・プレイヤー別音声の高速化**: デスクトップキャプチャ、ローカル OCR バッチ処理、LLM バッチ翻訳を最適化し、プレイヤー別音声パイプラインのメモリ割り当て削減・パケット IPC バッチ化・状態ロック統合を実施しました。
- **検証・モデル切り替え・ビルド周りの改善**: 会話タイトル検証エラーの明確化、未保存の既定モデル切り替えの保持、Linux 向け `cfg(windows)` ガードと Rust 1.100 Clippy 警告の修正、NSIS インストーラー／アンインストーラーアイコンの設定、Cargo 開発ビルドのデバッグ情報 `line-tables-only` 化を行いました。

**Full Changelog / 完整变更 / 変更履歴** · [0.4.4...0.4.5](https://github.com/Dreaminko/VRCS/compare/0.4.4...0.4.5)

## [0.4.4] - 2026-11-28

#### Features & Improvements

- **Native GPU UI renderer for VR overlays**: Replaced WebView2/WGC and Linux WebKitGTK VR surface capture with a direct GPU UI renderer (`vr_overlay::gpu_ui`, powered by `taffy`, `cosmic-text`, `resvg`, `pulldown-cmark`, and D3D11/Vulkan painters). Removed legacy VR surface webview hosts, recovery loops, and smoke/webview surface code, and updated `vr-preview` to render directly via the native GPU UI.
- **Interactive VR layout edit mode & 6DoF wrist menu placement**: Added an in-VR **Layout Edit Mode** launched from the VR Dashboard with a floating edit toolbar (**Auto Level**, **Face HMD**, overlay visibility toggles, **Reset Item**, **Reset All**, **Save & Exit**, **Cancel**), direct controller grabbing/pushing, and corner-handle uniform scaling for Headset, Wrist, and Wrist Menu overlays. Added full 6DoF pose and width configuration (`offset_x_m`, `offset_y_m`, `offset_z_m`, `pitch_deg`, `yaw_deg`, `roll_deg`, `width_m`) for the wrist menu with automatic legacy field cleanup on config load.
- **Independent speaker & microphone preferred ASR languages**: Expanded ASR recognition language selection into ordered multi-language lists (up to 4 preferred languages, schema v48 → v49), separated speaker and microphone language settings and presets across Core, desktop UI, and the VR Dashboard, and added smooth list/chip transitions.
- **UniText player ID toggle & VR Dashboard controls**: Added a `show_player_id` option for UniText output in player audio mode across Core, desktop settings, and the VR Dashboard, along with unified OSC/UniText dashboard controls and a wrist quick-menu toggle on the VR Display settings page.

#### Bug Fixes & Improvements

- **GPU UI CJK font consistency & locale syncing**: Stabilized CJK font family selection, weight snapping, and italic fallback in the GPU UI text engine, and synchronized dashboard locale updates to active VR surfaces.
- **Shared wrist placement & microphone single-lane captions**: Unified OCR and Vision wrist overlays to share the wrist conversation overlay's position, bound hand, and width (keeping independent opacity and font size). Forced single-speaker ASR and collapsed microphone captions into a single lane without speaker metadata.
- **Localization & frontend cleanup**: Relocated `errors.conversations` i18n keys out of updater errors, pruned unused translation keys, and removed leftover CSS zoom rules and obsolete VR control/smoke test artifacts.

---

#### 新功能与体验优化

- **VR 覆盖层原生 GPU UI 渲染器**：使用直接 GPU 渲染器（`vr_overlay::gpu_ui`，基于 `taffy`、`cosmic-text`、`resvg`、`pulldown-cmark` 及 D3D11/Vulkan 绘制管线）取代 Windows WebView2/WGC 与 Linux WebKitGTK 表面捕获；移除旧版 VR Webview 宿主、恢复逻辑与兼容表面代码，并让 `vr-preview` 直接使用原生 GPU UI 渲染。
- **VR 交互式布局编辑模式与手腕菜单 6DoF 定位**：在 VR 仪表盘新增 **编辑布局** 入口与悬浮编辑工具栏（支持 **自动水平**、**面向视野**、各面板显隐开关、**重置当前**、**全部重置**、**保存并退出** 与 **取消**），支持在 VR 中直接抓取、推拉及拖拽角标等比缩放头显字幕、手腕对话与手腕菜单面板；为手腕菜单新增完整 6DoF 位置/旋转/宽度配置，并在配置加载时自动清理已废弃的旧字段。
- **独立的扬声器与麦克风多选 ASR 识别语言**：将 ASR 首选识别语言扩展为最多 4 项的有序语言列表（配置架构升级至 v48 → v49），在核心服务、桌面设置与 VR 仪表盘中将扬声器与麦克风的识别语言及语言预设彻底拆分为独立配置，并优化列表与语言标签的过渡动画。
- **UniText 玩家 ID 开关与 VR 仪表盘控制**：在玩家音频模式下为 UniText 输出新增 **显示玩家 ID**（`show_player_id`）开关，覆盖核心配置、桌面设置与 VR 仪表盘，并在 VR 仪表盘中整合 OSC/UniText 设置与手腕快捷菜单开关。

#### 问题修复与体验改进

- **GPU UI 中日韩字体一致性与语言同步**：修复并稳定 GPU UI 文本引擎的中日韩字体族选择、字重对齐与斜体回退逻辑，并在界面语言变更时同步刷新活跃 VR 表面。
- **共享手腕面板位置与麦克风单栏字幕**：统一 OCR 与视觉问答手腕面板复用手腕对话面板的绑定手、位置、角度与宽度（仅保留各自字号与不透明度）；为麦克风强制单人识别并剥离发言人元数据，将麦克风字幕合并为单栏展示。
- **本地化与前端清理**：将 `errors.conversations` 翻译键从更新器错误分组迁出并清理未使用的翻译键，同时移除残留的 CSS `zoom` 规则与已废弃的 VR 烟雾测试及协议类型。

---

#### 新機能と改善

- **VR オーバーレイ向けネイティブ GPU UI レンダラー**: Windows の WebView2/WGC および Linux の WebKitGTK による VR サーフェスキャプチャを、直接 GPU UI レンダラー（`vr_overlay::gpu_ui`、`taffy`・`cosmic-text`・`resvg`・`pulldown-cmark`・D3D11/Vulkan パイプラインを使用）に置き換えました。旧来の VR Webview ホスト・復旧ループ・互換サーフェスコードを削除し、`vr-preview` もネイティブ GPU UI で直接描画するようにしました。
- **VR インタラクティブレイアウト編集と手首メニューの 6DoF 配置**: VR ダッシュボードに **レイアウト編集モード** を追加し、フローティング編集ツールバー（**自動水平**・**正面に向ける**・オーバーレイ表示切り替え・**選択をリセット**・**すべてリセット**・**保存して終了**・**キャンセル**）、コントローラーでの直接掴み／押し引き、ヘッドセット・手首会話・手首メニューの四隅ハンドルによる等比拡大縮小に対応しました。手首メニューに完全な 6DoF 姿勢と幅の設定（`offset_x_m`、`offset_y_m`、`offset_z_m`、`pitch_deg`、`yaw_deg`、`roll_deg`、`width_m`）を追加し、読み込み時に廃止済みの旧フィールドを自動整理するようにしました。
- **スピーカーとマイクの独立した優先 ASR 言語設定**: ASR の認識言語選択を最大 4 件の順序付きリスト（設定スキーマ v48 → v49）へ拡張し、コア・デスクトップ設定・VR ダッシュボード全体でスピーカーとマイクの認識言語およびプリセットを独立化するとともに、リストとチップの切り替えアニメーションを滑らかにしました。
- **UniText プレイヤーID表示と VR ダッシュボード操作**: プレイヤー別音声モードの UniText 出力に **プレイヤーIDを表示**（`show_player_id`）設定を追加し、コア・デスクトップ設定・VR ダッシュボードへ対応しました。あわせて VR ダッシュボード上の OSC/UniText 設定を整理し、VR 表示設定ページに手首クイックメニューのトグルを追加しました。

#### 不具合修正と改善

- **GPU UI の CJK フォント一貫性と言語同期**: GPU UI テキストエンジンにおける CJK フォントファミリー選択・ウェイト調整・イタリック体のフォールバックを安定化し、UI 言語の変更時にアクティブな VR サーフェスへ即時同期するようにしました。
- **手首パネル位置の共有とマイク字幕の 1 レーン統合**: OCR と視覚Q&Aの手首オーバーレイについて、手首会話オーバーレイの割り当て手・位置・角度・幅を共有（不透明度と文字サイズは個別に維持）するよう統一しました。また、マイク音声は単一話者 ASR として話者メタデータを除き、1 レーンの字幕として表示するようにしました。
- **ローカライズとフロントエンドの整理**: `errors.conversations` の翻訳キーをアップデーターのエラーグループから分離し、未使用の翻訳キーを整理するとともに、残存していた CSS `zoom` ルールおよび廃止済みの VR スモークテスト関連コードを削除しました。

**Full Changelog / 完整变更 / 変更履歴** · [0.4.3...0.4.4](https://github.com/Dreaminko/VRCS/compare/0.4.3...0.4.4)

## [0.4.3] - 2026-11-26

#### Features & Improvements

- **Smooth conversation switching & history caching**: Added directional exit/enter transition animations (respecting reduced-motion preferences) and delayed pulsing loading skeletons when switching conversations in the Live view and Learning Materials browser. Added an in-memory LRU cache (up to 8 conversations) with background revalidation and live-subtitle buffering during switches to eliminate blank flashes when revisiting recent conversations.
- **Concise VRChat / UniText send status labels**: Shortened top status bar labels for VRChat Chatbox and UniText sending states (including **Discovering** and **Not detected**) across all supported locales (`en-US`, `zh-CN`, `zh-Hant`, `ja-JP`) for cleaner status presentation.

#### Bug Fixes & Improvements

- **WebView2 memory management & idle VR surface reclamation**: Added Windows WebView2 low-memory mode when the main window is minimized to the system tray (restoring on show) and WebView2 suspend/resume for hidden OCR/Vision windows and sleeping VR overlay surfaces. Automatically tears down idle VR overlay WebView2 environments after 30 seconds of inactivity (re-initializing on demand) and shortens cold-eviction timeouts to 15 seconds for transient VR surfaces (OCR and Player Audio).
- **Core-side source language detection**: Moved fallback source-language detection from the desktop frontend (`tinyld`, removed from the frontend bundle) to the Rust core (`whatlang` with CJK/Kana/Hangul heuristics), attaching `detected_language` to WebSocket live partials/finals, conversation subtitle history APIs, and VR overlay captions to eliminate async detector loading races and extra re-renders.
- **Desktop memory & rendering optimizations**: Unmounted the full desktop shell while Compact mode is active, removed eager idle preloading of Learning and Settings chunks, loaded only the active UI locale bundle (unloading the previous bundle on language switch), tightened in-memory subtitle history limits (400 items / 1M characters), cleared inactive Learning inbox state, reset stale material selection on conversation switch, scoped speaker identity subscriptions per speaker, and limited live translation-partial subscriptions to actively translating or the 20 most recent messages.

---

#### 新功能与体验优化

- **平滑对话切换与历史缓存**：在实时界面与学习素材浏览中切换对话时，新增带方向感的退出／进入过渡动画（遵循系统减少动态效果偏好）与延迟显示的骨架屏占位。同时新增最多缓存 8 个对话的内存 LRU 历史缓存，支持后台静默刷新与切换期间实时字幕暂存，消除来回切换近期对话时的白屏闪烁。
- **精简 VRChat / UniText 发送状态文案**：缩短顶部状态栏中 VRChat 聊天框与 UniText 的发送状态提示（含 **发现中**、**未检测到** 等状态），覆盖全部界面语言（`en-US`、`zh-CN`、`zh-Hant`、`ja-JP`），使状态栏展示更紧凑清晰。

#### 问题修复与体验改进

- **WebView2 内存管理与空闲 VR 表面回收**：在 Windows 端为主窗口最小化至托盘时启用 WebView2 低内存模式（恢复显示时还原），并为隐藏的 OCR／视觉选择窗口及休眠的 VR 覆盖层表面启用 WebView2 挂起／恢复；当所有 VR 覆盖层表面空闲超过 30 秒时自动回收 WebView2 环境（需要时按需重建），并将 OCR 与玩家音频等临时 VR 表面的冷回收超时缩短至 15 秒。
- **核心侧源语言检测**：将备用源语言检测从桌面前端迁移至 Rust 核心服务（移除前端 `tinyld` 依赖，改为核心侧 `whatlang` 结合中日韩字符启发式规则），直接在 WebSocket 实时事件、对话字幕历史接口及 VR 覆盖层字幕中附带 `detected_language`，减小前端包体并消除异步加载检测器带来的竞态与二次刷新。
- **桌面端内存与渲染优化**：进入紧凑模式时卸载主桌面壳层而非仅隐藏，移除学习与设置页面的空闲预加载；启动与切换界面语言时仅保留当前生效的语言包并卸载旧语言包；收紧内存字幕历史上限（400 条／100 万字符），离开学习页面时清理收件箱缓存，切换对话时重置过期素材选中状态，将发言人身份订阅细化到单个发言人，并将实时译文预览订阅限制在正在翻译或最近 20 条消息范围内。

---

#### 新機能と改善

- **滑らかな会話切り替えと履歴キャッシュ**: リアルタイム字幕画面と学習素材ブラウザーでの会話切り替え時に、方向感のあるフェード遷移（OS の視差効果軽減設定に対応）と遅延表示のローディングスケルトンを追加しました。さらに最大 8 件の会話を保持するメモリ内 LRU キャッシュとバックグラウンド再検証、切り替え中のリアルタイム字幕バッファリングを導入し、最近の会話を行き来する際の白飛びを解消しました。
- **VRChat / UniText 送信状態ラベルの簡素化**: 上部ステータスバーにおける VRChat Chatbox および UniText の送信状態ラベル（**検出中**・**未検出** など）をすべての対応言語（`en-US`、`zh-CN`、`zh-Hant`、`ja-JP`）で見やすく短縮しました。

#### 不具合修正と改善

- **WebView2 メモリ管理と待機中 VR サーフェスの回収**: Windows 版でメインウィンドウをトレイに最小化した際に WebView2 低メモリモードを有効化（復元時に解除）し、非表示の OCR／視覚Q&Aウィンドウや休止中の VR オーバーレイサーフェスに対する WebView2 のサスペンド／レジュームを追加しました。すべての VR オーバーレイが 30 秒以上待機状態になると WebView2 環境を自動解放（必要時に再初期化）し、OCR やプレイヤー別音声などの一時サーフェスのコールド回収タイムアウトを 15 秒に短縮しました。
- **コア側でのソース言語検出**: フォールバック用のソース言語検出をデスクトップフロントエンド（`tinyld` を削除）から Rust コア（`whatlang`＋CJK／仮名／ハングル判定ヒューリスティック）へ移行し、WebSocket のリアルタイム中間／確定結果、会話字幕履歴 API、VR オーバーレイ字幕へ `detected_language` を直接付与することで、非同期読み込みの競合と余分な再描画を解消しました。
- **デスクトップのメモリ・描画最適化**: コンパクトモード中はメインのデスクトップシェルをアンマウントし、学習・設定画面のアイドル時プリロードを削除しました。また、有効な UI 言語リソースのみを読み込み（言語切り替え時に旧リソースを解放）、メモリ内字幕履歴の上限（400 件／100 万文字）を引き締め、画面離脱時の学習受信トレイ状態クリア、会話切り替え時の古い素材選択リセット、話者 ID 単位の購読分離、リアルタイム翻訳プレビュー購読の直近 20 件制限を実施しました。

**Full Changelog / 完整变更 / 変更履歴** · [0.4.2...0.4.3](https://github.com/Dreaminko/VRCS/compare/0.4.2...0.4.3)

## [0.4.2] - 2026-11-26

#### Features & Improvements

- **OSC Inbound Relay & shared OSCQuery discovery**: Added **OSC Inbound Relay** under **Settings → Connections** (listening on UDP port `9002` by default) to intercept `/chatbox/input` messages from third-party OSC apps, translate and route them through VRCS (via OSC, UniText, or both), and optionally forward unhandled OSC packets to VRChat with live packet counters and port-conflict checks. Unified **OSCQuery** discovery and advertisement across VRChat mute sync and UniText.
- **UniText manual Chatbox output & status**: Added an **Output target** selector (**OSC**, **UniText**, **Both**) in the Chatbox composer synced with Chatbox preferences. Sending to **UniText** bypasses VRChat's 144-character OSC limit in live previews and delivery, and surfaces UniText delivery status in the live view status bar.
- **Self VRChat Chatbox capture**: Added capture of your own in-game VRChat Chatbox messages from network traffic with echo suppression against recent VRCS-sent messages, preventing duplicate subtitles or translations.
- **Standalone network capture controls & OS-specific disclaimers**: Decoupled VRChat network capture into an independent standby and lifecycle control available from the desktop bottom dock, compact subtitle window, and VR controls/dashboard. Added OS-specific network capture disclaimers and help dialog details, including Linux experimental capture notices.
- **Compact subtitle modes, always-on-top & smooth reveal**: Added **Fixed-player** and **Scrolling** display modes, a **Keep window on top** toggle, native window resizing, and animated Chatbox reveal/collapse in the compact subtitle window.
- **Native webview interface scaling**: Switched desktop interface scaling to native webview zoom (`getCurrentWebview().setZoom`), removing CSS scale layout offsets in popovers, dropdowns, and resize anchors.

#### Bug Fixes & Improvements

- **Core capture, database & runtime performance**: Added read-only SQLite mode for query endpoints, incremental database vacuuming, non-blocking async glossary cache updates, event-driven (`FrameArrived`) Windows desktop capture, and optimizations across audio capture, VAD, player audio, VRChat log directory resolution/scanning, and local Qwen ASR / PLaMo runtime startup retries.
- **VR overlay & capture stability**: Modernized D3D11 texture readback and multithread protection, isolated VR surface resets, fixed VR dashboard settings routing, and hardened surface paint gating.
- **Core API, OSC & WebSocket hardening**: Hardened external API `/capabilities` auth, Linux keyring credential deletion rollback, settings validation and rollback for default model assignments, glossary refresh task lifecycle, OSC inbound/OSCQuery discovery, UniText fallback, and WebSocket backpressure handling.
- **Desktop UI, autosave & window reliability**: Hardened settings autosave concurrency and rollback, background model/runtime polling, SSE stream resync, Chatbox preferences sync, updater retry/error states, compact window transitions and tooltips, Windows save dialogs, elevation diagnostics, memory compression reporting, and the desktop region picker.

---

#### 新功能与体验优化

- **OSC 输入接管与共享 OSCQuery 发现**：在 **设置 → 连接** 中新增 **OSC 输入接管**（默认监听本地 UDP `9002` 端口），可接管第三方 OSC 应用发送的 `/chatbox/input` 消息，经 VRCS 翻译后通过 OSC、UniText 或混合模式输出，并支持将其他未拦截的 OSC 数据包透传至 VRChat，同时提供实时计数统计与端口冲突校验。统一 VRChat 静音同步与 UniText 的 **OSCQuery** 服务发现与广播逻辑。
- **UniText 手动 Chatbox 发送与状态提示**：Chatbox 发送栏新增与偏好同步的 **输出目标** 选择器（**OSC**、**UniText**、**混合**）。输出至 **UniText** 时，实时预览与发送不受 VRChat 144 字符 OSC 长度限制，并在实时界面状态栏显示 UniText 发送状态。
- **己方 VRChat Chatbox 捕获**：支持从网络流量中捕获自己发出的游戏内 VRChat Chatbox 消息，并对近期由 VRCS 发送的消息进行回声抑制，避免重复显示或重复翻译。
- **独立网络捕获开关与分平台说明**：将 VRChat 网络采集解耦为可独立待机与启停的控制项，在桌面底部导航栏、紧凑字幕窗口及 VR 控制／面板中均提供独立开关；同时新增分平台网络采集风险说明与帮助弹窗详情（含 Linux 实验性采集说明）。
- **紧凑字幕显示模式、置顶与展开动画**：紧凑字幕窗口新增 **固定玩家字幕** 与 **滚动字幕** 切换、**置顶窗口** 开关、原生窗口缩放命令以及平滑的 Chatbox 展开／收起动画。
- **原生 Webview 界面缩放**：将桌面端界面缩放迁移至原生 Webview 缩放，消除此前 CSS 缩放导致弹出层、下拉菜单与调整大小锚点的布局偏移问题。

#### 问题修复与体验改进

- **核心采集、数据库与运行时性能**：为查询接口引入只读 SQLite 模式与增量整理（incremental vacuum），将术语表缓存更新与刷新改为异步非阻塞，Windows 桌面捕获改为事件驱动（`FrameArrived`），并优化音频采集、VAD、玩家音频、VRChat 日志路径解析／扫描及本地 Qwen ASR / PLaMo 运行时启动重试逻辑。
- **VR 覆盖层与画面捕获稳定性**：升级 D3D11 纹理回读与多线程保护，隔离 VR 表面重置逻辑，修复 VR 仪表盘设置路由，并加固画面绘制门控。
- **核心服务、OSC 与 WebSocket 可靠性**：加固外部 API `/capabilities` 鉴权、Linux 密钥环凭据删除回滚、使用默认模型时的设置校验与回滚、术语表刷新任务生命周期、OSC 输入接管与 OSCQuery 发现、UniText 回退及 WebSocket 背压控制。
- **桌面端交互、自动保存与窗口行为**：修复并加固设置自动保存并发与回滚、后台模型／运行时轮询、核心事件流重同步、Chatbox 偏好同步、更新器错误与重试状态、紧凑窗口布局切换与提示气泡、Windows 保存对话框、提权启动诊断、内存压缩状态及桌面区域选择器。

---

#### 新機能と改善

- **OSC 入力リレーと共通 OSCQuery 検出**: **設定 → 連携** に **OSC 入力リレー**（既定で UDP ポート `9002` を待受）を追加し、サードパーティ OSC アプリからの `/chatbox/input` を受信して翻訳後、OSC・UniText・両方へ転送できるようにしました。未処理パケットの VRChat へのパススルー転送、リアルタイムパケット計測、ポート競合チェックにも対応し、VRChat ミュート同期と UniText の **OSCQuery** 検出・広告を統合しました。
- **UniText による手動 Chatbox 出力と状態表示**: Chatbox 入力欄に **出力先** セレクター（**OSC**・**UniText**・**両方**）を追加し、Chatbox 設定と同期するようにしました。**UniText** 出力時はリアルタイムプレビューおよび送信で VRChat の 144 文字 OSC 制限を受けず、リアルタイム画面のステータスバーに UniText の送信状態を表示します。
- **自身の VRChat Chatbox キャプチャ**: ネットワーク通信からゲーム内で自分が送信した VRChat Chatbox メッセージを取得する機能を追加し、直近に VRCS から送信したメッセージに対するエコー抑制によって二重字幕・二重翻訳を防止しました。
- **独立したネットワークキャプチャ操作とプラットフォーム別案内**: VRChat ネットワークキャプチャを独立した待機・ライフサイクル制御として分離し、デスクトップ下部ドック・コンパクト字幕ウィンドウ・VR 操作／ダッシュボードから切り替えられるようにしました。あわせて Linux 実験的キャプチャの注意点を含むプラットフォーム別リスク説明とヘルプダイアログを追加しました。
- **コンパクト字幕の表示モード・最前面表示・開閉アニメーション**: コンパクト字幕ウィンドウに **プレイヤー固定字幕**／**スクロール字幕** の切り替え、**ウィンドウを常に最前面に表示** トグル、ネイティブウィンドウのリサイズ、Chatbox の滑らかな展開／折りたたみアニメーションを追加しました。
- **ネイティブ Webview による UI スケーリング**: デスクトップの UI スケーリングをネイティブ Webview ズーム（`getCurrentWebview().setZoom`）へ移行し、CSS スケールに起因していたポップオーバー・ドロップダウン・リサイズハンドルの位置ずれを解消しました。

#### 不具合修正と改善

- **コアのキャプチャ・データベース・ランタイム性能改善**: 参照系エンドポイント向けの読み取り専用 SQLite モード、段階的バキューム（incremental vacuum）、用語集キャッシュの非同期・非ブロッキング更新、イベント駆動（`FrameArrived`）の Windows デスクトップキャプチャを導入し、音声キャプチャ・VAD・プレイヤー別音声・VRChat ログ探索・ローカル Qwen ASR / PLaMo ランタイム起動リトライを最適化しました。
- **VR オーバーレイと画面キャプチャの安定性向上**: D3D11 テクスチャ読み戻しとマルチスレッド保護を刷新し、VR サーフェスリセット処理を分離したほか、VR ダッシュボードの設定ルーティング修正とサーフェス描画ゲーティングの強化を行いました。
- **コア API・OSC・WebSocket の堅牢化**: 外部 API `/capabilities` の認証強化、Linux キーリング認証情報削除時のロールバック、デフォルトモデル割り当ての検証とロールバック、用語集更新タスクのライフサイクル管理、OSC 入力リレー／OSCQuery 検出、UniText フォールバック、WebSocket バックプレッシャー制御を強化しました。
- **デスクトップ UI・自動保存・ウィンドウ動作の改善**: 設定自動保存の競合制御とロールバック、バックグラウンドのモデル／ランタイム監視、SSE ストリーム再同期、Chatbox 設定同期、アップデーターの再試行／エラー状態、コンパクトウィンドウの遷移とツールチップ、Windows 保存ダイアログ、管理者権限診断、メモリ圧縮表示、画面領域ピッカーを修正・強化しました。

**Full Changelog / 完整变更 / 変更履歴** · [0.4.1...0.4.2](https://github.com/Dreaminko/VRCS/compare/0.4.1...0.4.2)

## [0.4.1] - 2026-11-25

#### Features & Improvements

- **Follow translation settings in Chatbox**: The Chatbox composer can now follow your preferred translation language automatically via **Follow translation settings**, rather than requiring a manually pinned target language.
- **Configurable OSC message formats**: Moved **OSC message format** and **Custom message format** into **Settings → Connections → OSC**, sharing one format configuration across automatic voice translation and manual Chatbox sends. Custom templates now validate that both `{original}` and `{translation}` are included within 200 characters.
- **Redesigned Chatbox composer UI**: Refreshed the Chatbox composer layout, target-language picker, over-limit/truncation indicators, and expand/collapse transitions in both standard and compact modes.
- **In-app release notes & updater improvements**: Added a **View release notes** dialog that renders formatted Markdown release notes (with live GitHub fallback and automated appendix filtering) alongside a concise highlights preview in the update notification and settings card. Added download progress with transferred bytes, percentage, and speed, plus **Skip this version**, last-checked timestamp, and an unread update indicator on the bottom dock.
- **Structured release notes pipeline**: Stable releases now source notes directly from `docs/CHANGELOG.md`, and Nightly builds generate commit-based summaries for both update manifests and GitHub Releases.

#### Bug Fixes & Improvements

- **Chatbox translation consistency & language validation**: Discarded stale Chatbox translations when the target language or active room changes mid-request, and hardened language code validation in core configuration and OSC delivery.
- **Actionable updater errors & retry recovery**: Classified install failures into timeout, download, signature verification, and install errors with direct manual download links, and preserved pending update state so failed installs can be retried cleanly.

---

#### 新功能与体验优化

- **Chatbox 跟随翻译设置**：Chatbox 发送栏现可通过 **跟随翻译设置** 自动跟随首选翻译语言，不再强制固定目标语言。
- **可自定义 OSC 发送格式**：将 **OSC 发送格式** 与 **自定义发送格式** 移至 **设置 → 连接 → OSC**，让自动语音翻译与手动 Chatbox 发送共用同一套格式配置；自定义模板会校验同时包含 `{original}` 与 `{translation}` 且不超过 200 个字符。
- **Chatbox 发送栏界面重构**：优化标准模式与紧凑模式下的 Chatbox 布局、目标语言选择器、超长与截断提示以及展开／收起过渡动画。
- **应用内更新日志与更新器体验增强**：新增 **查看更新内容** 对话框，支持渲染 Markdown 格式的更新说明（支持实时拉取 GitHub 发布说明并过滤自动附加的平台说明），并在更新弹窗和设置卡片中展示要点预览。下载进度新增已下载大小、百分比与实时速度，同时支持 **跳过此版本**、显示上次检查时间，并在底部导航栏显示未读更新提示。
- **自动化发布说明流水线**：正式版发布流水线直接从 `docs/CHANGELOG.md` 提取对应版本的更新说明，Nightly 构建会自动按提交记录生成更新摘要并写入更新清单与 GitHub Release。

#### 问题修复与体验改进

- **Chatbox 翻译一致性与语言校验**：修复翻译期间切换目标语言或房间时可能写入过期译文的问题，并在核心配置与 OSC 发送中加强语言校验。
- **更新错误细分与重试恢复**：将更新安装失败细分为超时、下载失败、签名校验失败与安装失败等提示并提供手动下载入口；安装失败时保留待安装状态，支持直接重试。

---

#### 新機能と改善

- **Chatbox の翻訳設定連動**: Chatbox 入力欄で送信先言語を手動固定する代わりに、**翻訳設定に従う** を選んで優先翻訳言語へ自動連動できるようになりました。
- **OSC 送信フォーマットのカスタマイズ**: **OSC メッセージ形式** と **カスタムメッセージ形式** を **設定 → 連携 → OSC** へ移動し、自動音声翻訳と手動 Chatbox 送信で同一のフォーマット設定を共有するようにしました。カスタムテンプレートでは `{original}` と `{translation}` の両方を含み 200 文字以内であることを検証します。
- **Chatbox 入力欄 UI の刷新**: 標準モードとコンパクトモードの双方で Chatbox 入力欄のレイアウト、対象言語ピッカー、文字数超過／切り詰めインジケーター、展開／折りたたみトランジションを刷新しました。
- **アプリ内更新内容表示とアップデーター改善**: 整形済み Markdown でリリースノートを表示する **更新内容を見る** ダイアログ（GitHub からのライブ取得フォールバックと自動プラットフォーム注記の除外に対応）と、更新通知および設定カード内の要点プレビューを追加しました。さらに転送済みバイト数・進捗率・速度を含むダウンロード進捗、**このバージョンをスキップ**、最終確認時刻、下部ドックの未読更新バッジを追加しました。
- **リリースノート生成パイプラインの構造化**: 正式版のリリースノートは `docs/CHANGELOG.md` から直接抽出し、Nightly ビルドではコミット履歴に基づくサマリーを自動生成して更新マニフェストと GitHub Release の双方に出力するようにしました。

#### 不具合修正と改善

- **Chatbox 翻訳の一貫性と言語バリデーション**: 翻訳リクエスト中に対象言語やアクティブな会話ルームが切り替わった場合は古い訳文を破棄するようにし、コア設定および OSC 送信における言語コード検証を強化しました。
- **分かりやすい更新エラー表示と再試行リカバリー**: インストール失敗をタイムアウト・ダウンロード失敗・署名検証失敗・インストール失敗に分類し、手動ダウンロードへの直接リンクを提供するとともに、保留中の更新状態を維持して失敗後にそのまま再試行できるようにしました。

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
