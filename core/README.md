# VRCS Core（Rust）

VRCS 的本地后端。数据面、音频采集、VAD、本地/云端 ASR 与字幕发布管线均使用 Rust 实现，并作为库直接嵌入 Tauri 主进程；也可单独运行二进制调试 API。

## 当前状态

VRCS 已包含 Linux 适配（当前面向 GNU `x86_64`，ARM64 暂缓发布）。Linux GNU x86_64 已实现需
polkit 授权的实验性分玩家音轨与 Chatbox 网络接收；抓包和取钥均由内嵌的
`--network-helper` 子模式（`/usr/bin/vrcs-desktop --network-helper`，独立运行亦支持
`vrcs-core --network-helper`）在独立特权进程内完成，Core 只接收已归属的数据包与认证后的密钥。`.deb`
与 `.rpm` 系统安装包都会在同一包内安装主程序及 polkit 策略；AppImage 不安装系统可执行文件或策略，
须手动安装 `/usr/bin/vrcs-desktop` 或使用 `.deb` / `.rpm` 系统包，目前没有单独发布的助手包。Arch 开发安装、更新和卸载
命令见下方 Linux 开发说明；`npm run dev` 不自动安装。运行时需会话 polkit 认证代理，
音频需系统 Opus（Debian/Ubuntu/openSUSE 为 `libopus0`，Fedora 为 `opus`）。

Linux 助手按目标进程持有的 socket inode、本地/远端端点确认流量归属；取钥时打开
绑定原进程内存的 `/proc/<pid>/mem`，并在读取前后复核 PID/starttime。扫描取消和
40 秒预算覆盖读取失败路径，Core 的扫描结果等待另有 45 秒上限；明确访问拒绝会
结束网络会话。世界日志优先从目标的 Wine/Proton 环境定位，日志尚未出现时继续等待。
独立日志监视器在 Linux 上共享同一份进程、房间与玩家身份快照，玩家音轨和世界切换历史
无需各自轮询日志；未启动网络接收时也能记录世界名称，不触发 polkit 授权。

`GET /api/capabilities` 沿用 Bearer 鉴权，返回 OS、arch 与各功能的
`supported`／`available`／`reason_code`，不包含凭据。Linux 端已接入 PipeWire 麦克风／系统输出／VRChat 进程音频采集、
Secret Service 和固定 llama.cpp b13801 的托管 Qwen CPU/Vulkan（当前面向 GNU x86_64，Linux ARM64 暂缓发布）；macOS `aarch64` 亦支持基于固定 llama.cpp b13801 Metal 运行组件的托管 Qwen 与本地 PLaMo 翻译。
Linux GNU x86_64 支持 PLaMo 本地翻译（默认 CPU，支持 Vulkan GPU 加速），复用 b13801 运行组件（Linux ARM64 的 PLaMo 与网络接收保持禁用）。网络接收在 Linux 端仅支持 GNU `x86_64` 且需系统安装匹配的 `/usr/bin/vrcs-desktop` 与策略（AppImage 不含系统安装的程序）；在 macOS 端支持 `aarch64`，通过 `/usr/bin/osascript` 拉起会话级特权助手（`with administrator privileges`）完成抓包与取钥。OSC 发送独立，用户偏好与模型绑定保留。
schema 42 增加 `audio.output.device_key`／`audio.microphone.device_key`，保留旧 `device_id`。
PipeWire key 不存在时要求重选，不回退其他设备；旧 Windows 数值 ID 不在 Linux 猜测映射。
schema 43 在此基础上迁移为按账号控制语音／Chatbox 来源；升级时保留 schema 41／42
备份、稳定设备键与数值 ID，旧的空玩家选择仍禁止接收未配置来源。
已启动的默认麦克风／系统输出采集会在设备暂缺、流断开或 PipeWire 服务重启后自动重建，
保留原 PCM 通道，等待恢复时仍可停止。显式设备失效以及权限、格式等永久错误仍会上报。
完整范围与实测限制见 [Linux 开发说明](../docs/CONTRIBUTING.md#linux-development-initial-adaptation)。
网络助手尚未完成真实 VRChat/Proton、polkit、EAC 姿态与 AppImage 配套安装的验收，不能
把构建成功当作接收可用。

| 能力 | 状态 |
|---|---|
| 配置读写、schema v1→v57 迁移 | 已实现（`src/config/`，完整配置与环境变量参考见 [CONFIGURATION.md](../docs/CONFIGURATION.md)） |
| 字幕历史存储与裁剪（SQLite） | 已实现（`src/db/`，schema v19，含 `automations` 与 `automation_runs` 表） |
| 词典查询、Yomitan 词典包导入/删除 | 已实现（`src/db/dictionary.rs`、`src/yomitan.rs`） |
| AnkiConnect 状态探测与制卡 | 已实现（`src/anki/`） |
| HTTP API、WebSocket 字幕推送、Bearer 鉴权、CORS | 已实现（`src/server/`，含 `language_session_updated` 与 `automation_executed` WebSocket 事件） |
| 全局搜索 AI | 已实现自然语言指令规划与执行，提供 3 个 `/api/search/ai/*` 路由（`/api/search/ai/plan`、`/api/search/ai/plan/stream`、`/api/search/ai/execute`）（`src/server/command_ai.rs`） |
| 自动化引擎 | 已实现快捷指令风格的自动化规则存储、条件求值、运行历史与 AI 辅助编排，提供 10 个 `/api/automations*` 路由并推送 `language_session_updated`、`automation_executed` WebSocket 事件（`src/automation/`、`src/server/automations.rs`） |
| 音频设备枚举（回环+麦克风）与设置校验 | 已实现（`src/audio/`、`/api/audio/devices`） |
| 音频采集（系统回环/进程回环/麦克风，`AudioCapture`） | 已实现并接入管线（`src/audio/`） |
| VAD | 已实现 Silero ONNX、能量检测回退与流式语音分段（`src/vad.rs`） |
| ASR | 已实现应用管理的本地 Qwen3 ASR、外部本机 Qwen HTTP 服务，以及云端 Qwen3 ASR / Fun-ASR / OpenAI / Gemini / Groq / OpenRouter / Xiaomi MiMo / OpenAI 兼容分段识别与实时音频直译适配（`src/asr/`） |
| 识别管线与 `/api/capture/start` `/api/capture/stop` | 已实现双音源采集、VAD 上传门控、增量事件、最终结果 SQLite 写入与 WebSocket 发布（`src/pipeline/`） |
| 本地推理与自定义 GGUF | 已实现本地 PLaMo 翻译、自定义本地 GGUF 文本/视觉模型（`llama-server`，含 PLaMo 3 / TranslateGemma / Index-Translate / HY-MT 专用翻译协议）、内置免密钥 Index-Translate 翻译提供方及统一 GPU 发现与设备选择（`src/gpu.rs`、`src/llm/`、`src/translation/`、`src/providers/endpoints/index_translate.rs`） |
| 本地 OCR 与视觉问答 | 已实现 PP-OCRv6（CPU / DirectML）、视觉模型 OCR 及多模态视觉问答 SSE 流式输出（`src/ocr/`、`src/vision/`） |
| 离线日语假名注音（Ruby） | 已实现基于本地 Sudachi 词典（`<storage.model_directory>/ruby`）的离线日语注音与词典资产管理，提供 5 个 `/api/ruby/*` 路由（`POST /api/ruby/annotate`、`GET /api/ruby/assets`、`POST /api/ruby/assets/{id}/download`、`POST /api/ruby/assets/{id}/cancel`、`DELETE /api/ruby/assets/{id}`）（`src/ruby/`、`src/server/ruby.rs`） |
| 内置 MCP 服务 | 已实现 Streamable HTTP/SSE 与 `--mcp-stdio` 传输，提供上下文、字幕、词典/翻译工具、9 个自动化工具 + 2 个自动化资源（`vrcs://automations/list`、`vrcs://automations/catalog`）+ 1 个自动化提示词（`vrcs_create_automation_assistant`）及受保护设置修改（`src/mcp/`、`src/server/mcp.rs`） |
| 局域网推理服务 | 已实现 TLS 证书固定 HTTPS 局域网推理共享、mDNS 自动发现与 6 位 PIN 配对，提供 `/api/lan-server/*`、`/api/lan-client/*` 控制路由及 `lan_pairing_pin_updated`、`lan_active_requests_updated` WebSocket 事件（`src/lan_server/`、`src/server/lan.rs`） |
| 局域网副屏服务 | 已实现内嵌响应式局域网副屏 Web 服务（HTTP + WebSocket）、扫码令牌与 6 位访问码验证、实时字幕/译文/Ruby 注音、受控 OSC Chatbox 发送与翻译语言快捷控制，提供 `GET /api/lan-display/status`、`POST /api/lan-display/reset-auth` 控制路由及 `lan_display_clients_updated` WebSocket 事件（`src/lan_display/`、`src/server/lan_display.rs`） |
| OSC Chatbox / UniText / Mute Sync | 已实现麦克风字幕与译文的本机 UDP 输出、限长、限速、静音发送门、UniText 道具输出（`src/unitext/`）、OSC 输入接管中继（`src/osc/inbound.rs`），以及通过 OSCQuery 发现并同步 VRChat 麦克风静音状态（`src/osc/`、`src/vrchat_mute_sync.rs`） |

SQLite 数据库已演进至 schema v19（兼容已有 `vrcs.db` 自动迁移，v19 新增 `automations` 与 `automation_runs` 表）。配置文件格式、环境变量（`VRCS_CONFIG` / `VRCS_HOST` / `VRCS_PORT` / `VRCS_SESSION_TOKEN`）与原版一致，另支持 `VRCS_LOG_DIR` 覆盖默认的日志目录。回环监听未设置 token 时会自动生成临时 token；监听非回环地址时必须显式设置非空的 `VRCS_SESSION_TOKEN`。Yomitan 压缩包上限为 128 MiB，并额外限制解压大小、压缩比、单文件大小和词条文本总量。

Core 首次启动时会从 Silero 官方仓库下载固定的 v6.2.1 模型到配置文件同目录的 `models/`。下载文件仅在大小为 2,327,524 字节且 SHA-256 为 `1a153a22f4509e292a94e67d6f9b85e8deb25b4988682b7e174c65279d8788e3` 时安装；已有文件也会在启动和加载时校验。`VRCS_SILERO_MODEL` 可将同一固定版本放在自行管理的位置，此路径不会触发自动下载。模型下载、校验、初始化或推理失败时自动回退到能量检测，`/health` 的 `vad_backend` 和 `vad_model_version` 会报告实际状态。

托管本地模型与词典资产默认存放在配置文件同目录的 `models/asr/`，可通过设置页或 `storage.model_directory` 自定义；相对路径以配置文件目录为基准。旧配置保留原目录，包括 `models/whisper/` 和其中的 Qwen 包。修改保存位置时，Core 会先停止运行中的 Qwen 与 PLaMo 运行时，并一起迁移 Qwen、PLaMo、PP-OCRv6（`<storage.model_directory>/ocr/ppocrv6-small`）和 Ruby（`<storage.model_directory>/ruby`）四个托管目录；目标冲突或迁移失败时回滚已迁移目录并保留原设置与原目录。旧 Whisper 文件和其他非托管文件留在原目录，不会自动删除。`VRCS_ASR_MODEL_DIR` 可在启动时覆盖该共享托管模型目录。

Qwen 模型包通过 `/api/asr/local-models/qwen` 管理，支持 0.6B Q8_0 和 1.7B Q8_0；默认包仍为 0.6B，1.7B 的主权重与音频投影器合计约 2.52 GB。下载源固定到已知仓库版本，官方 Hugging Face 和 ModelScope 镜像使用同一组预期大小与 SHA-256；校验通过后才激活模型包。文件未变化时复用校验记录。

同一来源最多尝试 4 次。连接失败、超时、HTTP 408／429／5xx 和响应体中断会在有界等待后重试；已接收前缀在当前下载任务内通过 HTTP Range 续传。`206` 响应的范围起点、终点、总量必须与请求及模型清单一致，错误范围不会写入文件；来源忽略 Range 并返回完整响应时从头下载。取消、任务重启或切换来源不保留未完成文件的续传进度，已校验完成的同包文件可复用。

模型目录的后台刷新使用 Core 初始化时保存的 Tokio runtime；同步配置／诊断调用与
Linux 凭据工作线程不会因缺少调用线程的 runtime 而触发刷新崩溃。

Core 默认构建和 `--no-default-features` 均支持云端功能和托管 Qwen CPU 识别。`--features vulkan` 允许独立 `llama-server` 运行时使用 Vulkan GPU，无需 Vulkan SDK 或着色器编译器。自动设备模式优先使用可用 GPU；GPU 启动失败且启动时限仍有剩余时尝试 CPU。未启用 Vulkan 时不探测 GPU，自动模式使用 CPU，显式选择 GPU 会报告 Vulkan 后端不可用。语音在本机处理。

Linux GNU x86_64 的 Vulkan 构建下载对应的固定 Vulkan 运行包，包含 CPU 后端，无需 Vulkan SDK 或编译着色器；系统需安装 Vulkan loader（Debian/Ubuntu/openSUSE 为 `libvulkan1`，Fedora 为 `vulkan-loader`）及显卡驱动。桌面开发用 `npm run dev:vulkan`，独立 Core 用 `cargo run --manifest-path core/Cargo.toml --features vulkan`。默认开发构建仍仅使用 CPU，Linux 发布/预览包已启用 Vulkan。CPU/Vulkan 运行包按后端分别存放；首次切换到 Vulkan 构建需在模型设置中下载该运行组件，已有 ASR 模型不需重下。

升级配置时，旧本地 Whisper 选择迁移为托管 Qwen；已有 Qwen 设置、目录及校验记录保留。缺少 Qwen 模型或运行时时，需要先安装再开始识别。云端连接失败继续重连，不再回退到 Whisper。远程服务的 Whisper 模型仍可使用。

Windows 构建的本地 PP-OCRv6 small 支持 ONNX Runtime DirectML，无需 CUDA 或 Vulkan SDK。`ocr.device` 默认为 `cpu`，设为 `directml` 时会按全局 GPU 偏好或 `ocr.gpu_device` 选择兼容 GPU（默认优先高性能显卡）；模型加载或推理失败后回退 CPU。回退后的 CPU 会话保持使用，直到切换推理设备或重新启动服务。`GET /api/ocr/runtime` 返回最近请求的设备、实际加载的设备和回退原因。其他平台会回退 CPU。

Windows x64、Linux GNU x86_64 与 macOS `aarch64` 上的本地 PLaMo 翻译使用固定 `plamo-3-translate-0.8b-Q4_K_M.gguf`
（revision `7de4409f84a9d70e3a5e87b81e84883d49f77b58`，573,126,848 字节），
下载后验证 SHA-256 与许可证文件；使用前须确认对应 revision 的 PLaMo Community License。
在 API 和模型设置中下载共享 llama.cpp 运行组件与 PLaMo 模型，将翻译模型设为 Local PLaMo。
Windows 与 Linux 默认使用 CPU（可通过 `local_translation.device` 与 GPU 偏好启用 Vulkan 加速），macOS `aarch64` 使用 Metal 加速，无需云端凭据；完整安装后可离线翻译。Linux 启动子进程不继承
`LD_LIBRARY_PATH`／`LD_PRELOAD`，不需要手工指定系统库路径。
PLaMo 与 Qwen 使用独立进程、loopback 端口和会话 token，共享已校验的 runtime 文件。
Linux ARM64 目前暂缓发布，Linux ARM64 的 PLaMo 与网络接收保持禁用（macOS `x86_64` 亦不支持）。

## 实验性视野优先

开启 VRChat 网络采集并使用分玩家独立音轨后，可在桌面或 VR 的「捕获管理」开启「优先处理视野内玩家」。配置为 `audio.output.player_audio.view_priority`，默认关闭，水平总视角默认 120°、可设 30°–180°，支持热更新。

此功能仅估算水平视野，不能判断俯仰或墙体遮挡；姿态缺失／过期时恢复普通优先级，视野外玩家仍正常处理。来源规则、距离筛选及原有并发限制继续有效，不因转头取消已经执行的请求。共享 ASR／翻译资源繁忙时优先分配等待名额；远端服务内部排队和模型推理速度不受本地权重保证。候选 yaw 的真实头部／相机语义仍需实机校准。

## API Profile 接口

API 管理使用 `/api/profile`。旧路径 `/api/asr/profiles` 已移除，调用方需要同步更新。

| 方法 | 路径 | 用途 |
|---|---|---|
| GET / POST | `/api/profile` | 列出 / 创建配置 |
| PUT / DELETE | `/api/profile/{profile_id}` | 更新 / 删除配置 |
| PUT / DELETE | `/api/profile/{profile_id}/credential` | 保存 / 删除密钥 |
| POST | `/api/profile/{profile_id}/test` | 测试连接 |
| GET | `/api/profile/{profile_id}/models` | 获取模型列表 |
| GET | `/api/profile/{profile_id}/services/{service_id}/models` | 获取服务模型列表 |
| PUT | `/api/asr/active` | 设置默认语音识别配置 |

更新时，省略的字段保持原值，`region`、`workspace_id`、`base_url`、`tls_cert_sha256` 和 `thinking_mode` 可用 `null` 清空。更新请求可包含 `api_key`，配置与密钥在同一次操作中保存，失败时回滚。列表中的 `usages` 列出关联功能；翻译关联包含 `scope`、`index` 和 `target_language`，语言预设还包含 `preset_id` 和 `preset_name`。单个配置不可用时只标记该项，不影响其他配置加载。

更新和删除支持 `?dry_run=true`，仅校验并返回 `side_effects`，不修改配置、凭据或运行管线。正式提交会重新计算影响。诊断请求断开时，上游请求随处理任务释放。

模型列表按连接配置、服务和凭据缓存 10 分钟。`?refresh=true` 强制刷新，`?cached_only=true` 只读缓存，未命中时返回空列表及 `updated_at: null`；有缓存时 `updated_at` 为 Unix 秒时间戳。更新和删除的响应包含实际清除的 `side_effects`。Profile 参数、查找和凭据错误统一使用 `profile.*` 错误码；可定位的参数校验错误还包含 `field`。诊断结果包含 `ok`、`latency_ms` 和 `checks`。

## 运行与测试

在 Windows 上安装 Rustup、Visual Studio C++ Build Tools，并将 CMake 加入 `PATH`。Rustup 会使用仓库根目录 `rust-toolchain.toml` 指定的版本和组件。CPU 和 Vulkan 构建均无需 GPU SDK。从仓库根目录的 PowerShell 开始：

```powershell
cd core
cargo test
cargo run
```

此时 Core 监听 `127.0.0.1:8766`，配置写入 `core/config.json`。

若要启用 Vulkan，从仓库根目录运行：

```powershell
cargo test --manifest-path core/Cargo.toml --features vulkan
cargo run --manifest-path core/Cargo.toml --features vulkan
```

Vulkan 推理直接调用系统 Vulkan 加载器与显卡驱动，无需安装 Vulkan SDK 或修改系统 `PATH`。使用 GPU 还需要兼容的显卡和驱动。

若要使用托管本地 Qwen，先在仓库根目录准备其运行时，并安装模型包；桌面应用会通过识别设置按需下载：

```powershell
& .\scripts\prepare-qwen-runtime.ps1
```

仅使用 CPU 时可使用默认构建，或显式运行：

```powershell
cargo run --manifest-path core/Cargo.toml --no-default-features
```

对工作区的三个 Rust crate（`core`、`apps/desktop/src-tauri`、`crates/player-audio-scan`）执行格式检查、Clippy 和测试，在仓库根目录运行：

```powershell
.\scripts\check-rust.ps1
.\scripts\check-rust.ps1 -Vulkan
```

可用 `-Check format`、`-Check clippy` 或 `-Check test` 单独执行一个阶段。`.\scripts\check-rust.ps1 -Vulkan` 会传入 `--features vulkan` 并使用系统 Vulkan 加载器，无需 SDK。发布包支持 CPU/Vulkan。

会话标题生成的集成测试在模拟服务收到 HTTP 请求后才推进 Tokio 的虚拟时钟。这样既能验证请求超时的错误码，也不会把 Windows CI 上的本地网络调度耗时计入超时场景。

## 音频实现要点

- `AudioCapture`（`src/audio/`）替代 Python 版 PyAudioWPatch 封装与 `vrcs-process-audio` 子进程：采集线程内完成 COM 初始化、事件驱动读取、原生 PCM/Float→f32、多声道混平均与线性插值重采样，按 512 采样块经 channel 交给下游。
- 系统回环/麦克风按**设备混音格式**打开（共享模式回环不支持 autoconvert，已实测验证）；进程回环保留 autoconvert 直接请求 16 kHz 单声道（原 helper 方案）。
- 设备 id 为 WASAPI 端点 ID 的 FNV-1a 散列，跨重启稳定（Python 版的 PortAudio 序号重启后可能变化）。**迁移注意**：Python 时代配置里存的数值型 device_id 在 Rust Core 下会校验失败，用户在设置页重新选择一次即可。
- `GetNextPacketSize == 0` 表示无排队包（wasapi 映射为 `Some(0)`），drain 循环必须显式退出。

## 集成方式

- `src/lib.rs` 暴露 `start(CoreOptions)` 与 `CoreHandle`，由 Tauri 负责启动和优雅停止。
- `src/main.rs` 是轻量独立入口，便于只调试 Core API。
- 桌面端和 Core 保持现有 HTTP/WebSocket 边界，前端无需感知后端已改为进程内运行。
