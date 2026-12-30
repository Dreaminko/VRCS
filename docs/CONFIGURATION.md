# VRCS Configuration, Environment Variables, and CLI Reference

This document is the primary reference for configuring VRCS Core (`vrcs-core`) and the VRCS desktop application (`vrcs-desktop`), including `config.json` settings, environment variable overrides, credential precedence, and command-line modes.

- **Current `config.json` schema version**: `57`
- **Automatic migration**: VRCS Core automatically migrates older `config.json` files (v1 → v57) on load.
- **Credential security**: API keys and integration tokens are never stored in `config.json`. They are resolved from environment variables first, then from the operating system keyring (Windows Credential Manager, Linux Secret Service, or macOS Keychain).

---

## Table of Contents

1. [`config.json` Reference (Schema v57)](#configjson-reference-schema-v57)
   - [Top-Level Sections Summary](#top-level-sections-summary)
   - [Detailed Section Reference](#detailed-section-reference)
2. [`custom-local-models.json` Sidecar Reference](#custom-local-modelsjson-sidecar-reference)
   - [`LocalLlamaOptions` Reference](#localllamaoptions-reference)
   - [`translation_protocol` Values](#translation_protocol-values)
3. [Core Startup Environment Variables](#core-startup-environment-variables)
4. [Credential & API Key Environment Overrides](#credential--api-key-environment-overrides)
   - [Precedence Rules](#precedence-rules)
   - [Integration Tokens](#integration-tokens)
   - [Provider API Key Overrides](#provider-api-key-overrides)
5. [Network Proxy Configuration](#network-proxy-configuration)
   - [Environment Variables & Precedence](#environment-variables--precedence)
   - [Supported Proxy Schemes & `NO_PROXY` Rules](#supported-proxy-schemes--no_proxy-rules)
   - [Operating System Proxy Detection](#operating-system-proxy-detection)
   - [Client Coverage & Loopback Exemptions](#client-coverage--loopback-exemptions)
6. [Runtime & Developer Environment Variables](#runtime--developer-environment-variables)
7. [CLI Flags & Submodes](#cli-flags--submodes)

---

## `config.json` Reference (Schema v57)

By default, standalone `vrcs-core` reads and writes `config.json` in the current working directory (override with `VRCS_CONFIG`). The desktop application stores `config.json` in its platform application data directory.

Relative paths inside `config.json` (such as `storage.database_path` and `storage.model_directory`) are resolved relative to the directory containing `config.json`.

### Top-Level Sections Summary

Schema version: `57` defines 31 top-level keys in `AppConfig`:

| Key | Type | Default / Summary |
|---|---|---|
| `schema_version` | integer | `57` — configuration schema version used for automatic migrations. |
| `features` | object | Top-level module enable/disable gates (`glossary`, `learning`, `automation`, `anki`, `vrcx`, `ocr`, `vr_overlay`, `osc_inbound`, `unitext`, `external_api`, `mcp`, `lan_server`, `lan_display` default `true`; `visual_question_answering` defaults `false`). |
| `model_defaults` | object | Shared default model bindings for `text`, `translation`, and `vision` tasks. |
| `learning_ai` | object | Model and reasoning settings for Ask AI, word breakdown, and sentence analysis. |
| `server` | object | Core HTTP/WebSocket bind address (`127.0.0.1:8766`). |
| `storage` | object | SQLite database path, shared managed local model directory (Qwen, PLaMo, PP-OCRv6, and Ruby), history retention size, and download mirror preference. |
| `conversation_titles` | object | Automatic conversation title/summary generation settings. |
| `audio` | object | Sample rate, output/loopback capture, microphone capture, and experimental VRChat network player audio. |
| `vrchat_chatbox` | object | Incoming VRChat Chatbox network capture toggle (gated by `audio.output.player_audio.enabled`). |
| `vrchat_context` | object | Controls whether VRChat world/room context is injected into ASR and translation prompts. |
| `vrchat_player_id` | string | `""` — optional local VRChat player identifier used for display/attribution. |
| `vad` | object | Voice activity detection endpointing mode, silence timeout, and max utterance length. |
| `asr` | object | Speech recognition backend, per-source language lists, managed local Qwen ASR, API profiles, and per-service settings. |
| `dictionary` | object | Dictionary lookup behavior (`selection_lookup_enabled`: `true`). |
| `glossary` | object | Custom terminology switches for LLM/ASR and local or subscribed glossary sources. |
| `translation` | object | Translation mode, model selection, speaker/microphone target lists, and prompt/context settings. |
| `local_inference` | object | Shared local inference GPU preference (`gpu_preference`: `"auto"`). |
| `local_translation` | object | Local PLaMo translation device (`"cpu"` or Vulkan GPU) and optional GPU device selector. |
| `mcp` | object | Built-in MCP server bind address (`127.0.0.1:8768`), token requirement, and granular tool permissions. |
| `lan_server` | object | Optional TLS-pinned LAN inference server (`0.0.0.0:8769`, disabled by default) sharing local Qwen3 ASR, PLaMo, and custom GGUF models. |
| `lan_display` | object | Optional LAN secondary screen web server (`0.0.0.0:8770`, disabled by default) for browser-based subtitle/translation viewing, Chatbox compose, and quick language controls across LAN devices. |
| `language_presets` | array | `[]` — saved one-click language/translation/OSC presets. |
| `osc` | object | VRChat OSC Chatbox output, formatting, overflow chunking, mute sync, and inbound OSC relay. |
| `unitext` | object | UniText avatar prop OSC output settings. |
| `anki` | object | AnkiConnect integration (`port`: `8765`, deck, note model, front/back fields). |
| `external_api` | object | Optional External HTTP/WebSocket API listener (`127.0.0.1:8767`, disabled by default). |
| `vrcx` | object | Optional VRCX-0 integration (`port`: `8799`, disabled by default) for room context. |
| `vr_overlay` | object | SteamVR (OpenXR / OpenVR) headset subtitle overlay, wrist overlay, and wrist quick menu. |
| `ocr` | object | Local PP-OCRv6 and vision-model OCR settings for desktop and VR. |
| `vision` | object | Visual Q&A settings for desktop and VR image queries. |
| `ruby` | object | Offline Japanese phonetic Ruby (furigana / katakana / Hepburn romaji) display settings across desktop, compact, VR, LAN display, and Anki surfaces. |

---

### Detailed Section Reference

#### `schema_version`
- **Default**: `57`
- Integer version marker for `config.json`. When loading an older file, Core applies sequential migrations up to `57`.

#### `features`
- **Defaults**: `glossary: true`, `learning: true`, `automation: true`, `anki: true`, `vrcx: true`, `ocr: true`, `visual_question_answering: false`, `vr_overlay: true`, `osc_inbound: true`, `unitext: true`, `external_api: true`, `mcp: true`, `lan_server: true`, `lan_display: true`.
- Acts as master module availability switches. Disabling a feature gates its effective runtime behavior without deleting or overwriting your saved nested preferences (for example, disabling `features.vr_overlay` also gates VR OCR and VR Vision at runtime while preserving their stored settings).

#### `model_defaults`
- **Defaults**: `text`, `translation`, and `vision` each default to `{ "backend": "api", "profile_id": null, "model": "" }`.
- Central default model bindings inherited by tasks whose `use_default_model` flag is `true` (`translation`, `learning_ai`, `conversation_titles`, `ocr`, and `vision`).

#### `learning_ai`
- **Defaults**: `use_default_model: true`, `profile_id: null`, `model: ""`, `thinking_enabled: false`, `reasoning_control: null`.
- Controls the model and optional reasoning effort/budget (`reasoning_control`) used for language learning features (Ask AI, word breakdown, and sentence analysis). When `use_default_model` is `true`, inherits from `model_defaults.text`.

#### `server`
- **Defaults**: `host: "127.0.0.1"`, `port: 8766`.
- Bind host and port for the Core HTTP/WebSocket API. Can be overridden at startup with `VRCS_HOST` and `VRCS_PORT`. When binding to a non-loopback address, a non-empty `VRCS_SESSION_TOKEN` is required.

#### `storage`
- **Defaults**:
  - `database_path`: `"data/vrcs.db"` (SQLite subtitle, dictionary, and learning database)
  - `model_directory`: `"models/asr"` (shared managed local model storage for Qwen, PLaMo, PP-OCRv6 under `ocr/ppocrv6-small`, and Ruby under `ruby/`; changing it stops Qwen and PLaMo runtimes and migrates all four managed directories with rollback on failure; overridden by `VRCS_ASR_MODEL_DIR`)
  - `subtitle_history_max_bytes`: `536870912` (512 MiB)
  - `model_download_source`: `"auto"` (`"auto"`, `"official"`, or `"mirror"`; legacy alias `"modelscope"` maps to `"mirror"`)

#### `conversation_titles`
- **Defaults**: `auto_generate: false`, `auto_generate_summary: false`, `include_player_names: true`, `use_default_model: true`, `profile_id: null`, `model: ""`, `output_language: "auto"`.
- Controls automatic AI title and summary generation for saved conversations. Supported explicit `output_language` values include `"en-US"`, `"ja-JP"`, `"zh-CN"`, `"zh-Hant"`, or `"auto"`.

#### `audio`
- **Defaults**: `sample_rate: 16000`, `output` (`mode: "system"`, `device_id: null`, `trigger_threshold_dbfs: -45.0`), `microphone` (`mode: "disabled"`, `device_id: null`, `trigger_threshold_dbfs: -45.0`).
- Platform audio devices may also persist a stable `device_key` (used on Linux PipeWire).
- `audio.output.player_audio` configures experimental VRChat network per-player capture:
  - `enabled`: `false` (master gate for both `vrchat_players` audio mode and `vrchat_chatbox`)
  - `enhanced_capture_mode`: `false` (opt-in Windows enhanced capture for process-mode game accelerators; when enabled, dynamically loads Npcap's `wpcap.dll` strictly from Windows `System32` — `<System32>\Npcap\wpcap.dll` or `<System32>\wpcap.dll` — in strictly read-only sniff mode, EAC-safe, to capture loopback and pre-proxy UDP traffic, and automatically falls back to driverless `SIO_RCVALL` + challenge-matched outbound fallback if Npcap is unavailable; protected from MCP settings patches)
  - `pagefile_drive`: `"C:"` (Windows), `opus_library_path`: `""`, `max_players`: `0` (unlimited), `max_visible_players`: `4`
  - `source_mode`: `"allowlist"` (`"allowlist"` or `"everyone"`) and `source_overrides`: map keyed by VRChat `usr_...` IDs (`chatbox_disabled`, `voice_disabled`)
  - `proximity`: `{ "enabled": false, "radius_m": 10.0 }`
  - `view_priority`: `{ "enabled": false, "horizontal_fov_deg": 120.0 }` (valid range 30°–180°)

#### `vrchat_chatbox`
- **Defaults**: `enabled: false`.
- Enables receiving and translating incoming VRChat Chatbox messages via experimental network capture. Effectively disabled whenever `audio.output.player_audio.enabled` is `false`.

#### `vrchat_context`
- **Defaults**: `include_in_asr_context: false`, `include_in_translation_context: false`, `include_world_name: true`.
- Controls whether VRChat world and room metadata observed from logs is injected into ASR or translation context.

#### `vrchat_player_id`
- **Default**: `""`
- Optional local VRChat player display name or ID used for speaker attribution and UniText display.

#### `vad`
- **Defaults**: `endpointing: "silence"`, `silence_seconds: 0.4`, `max_speech_seconds: 6.0`.
- Configures Voice Activity Detection segmentation (Silero ONNX v6.2.1 with automatic energy-based fallback).

#### `asr`
- **Defaults**:
  - `backend`: `"qwen_realtime"` (other options include `"qwen_local_managed"` and cloud/local provider service IDs)
  - `speaker_languages`: `[]`, `microphone_languages`: `[]`
  - `managed_qwen`: `{ "package_id": "qwen3-asr-0.6b-q8_0", "device": "auto" }` (optional `gpu_device`, `keep_loaded: false`)
  - `api_profiles`: `[]` — configured provider profiles (URL, provider ID, region, workspace, custom headers, optional `tls_cert_sha256`, and optional `thinking_mode`; for HTTPS `vrcs_lan` profiles, `tls_cert_sha256` is required as a 64-hex SHA-256 certificate fingerprint; for `openai_compatible` profiles, `thinking_mode` accepts `default` *(default, omitted — does not send `reasoning_effort`)*, `enabled` *(sends `"reasoning_effort": "medium"`)*, or `disabled` *(sends `"reasoning_effort": "none"`)*; secrets stay in keyring/env)
  - `active_profile_id`: `null`
  - `service_settings`: per-service map of `{ "model", "context" }` defaults for streaming and segmented ASR/live-translate services.

##### Regional Alibaba / Qwen `api_profiles` Rules

Regional providers derive their HTTP/WebSocket endpoints from `region` (and `workspace_id` where supported) and enforce strict profile field restrictions:

| Provider ID | Valid `region` Wire Values (Default) | `base_url` | `workspace_id` |
|---|---|---|---|
| `alibaba_cloud` | `singapore` *(default)*, `china_beijing`, `germany_frankfurt` | Rejected | Required for `germany_frankfurt` and for all speech recognition (`asr`); optional for `singapore` / `china_beijing` chat/translation (max 128 ASCII alphanumeric or `-` chars when set). |
| `alibaba_token_plan` | `china_beijing` *(default)*, `singapore` | Rejected | Rejected |
| `qwen_cloud` | `ap-southeast-1` *(default)*, `cn-beijing`, `eu-central-1`, `cn-hongkong`, `ap-northeast-1`, `us-east-1` | Rejected | Rejected |

##### Alibaba & Qwen `asr.service_settings` Models and Validation

| Service ID | Default Model | Supported Models | Validation / Constraints |
|---|---|---|---|
| `qwen_realtime` | `qwen3-asr-flash-realtime` | `qwen3-asr-flash-realtime` | Single preferred language; optional `context` up to 2,000 chars; min `vad.silence_seconds`: `0.1`. |
| `qwen_live_translate` | `qwen3.8-livetranslate-flash-realtime` | `qwen3.8-livetranslate-flash-realtime` | Auto-detect source language only; `context` not supported; rejects legacy `qwen3.5-livetranslate*` and `qwen3-livetranslate*` model names (upgrade to `qwen3.8-livetranslate-flash-realtime`). |
| `fun_asr_realtime` | `qwen-audio-3.1-asr-flash-streaming` | `qwen-audio-3.1-asr-flash-streaming`, `qwen-audio-3.1-asr-flash-message`, `qwen-audio-3.0-asr-flash-streaming`, `fun-asr-realtime` | Preferred language list; optional `context` up to 400 chars; requires `vad.silence_seconds >= 0.2`. |
| `token_plan_realtime` | `qwen-audio-3.0-realtime-plus` | `qwen-audio-3.0-realtime-plus` | Auto-detect source language only; `context` not supported; min `vad.silence_seconds`: `0.1`. |

#### `dictionary`
- **Defaults**: `selection_lookup_enabled: true`.
- Enables instant Yomitan dictionary lookup when selecting words in subtitles (gated by `features.learning`).

#### `glossary`
- **Defaults**: `llm_enabled: true`, `asr_enabled: true`, `sources: []`.
- Configures custom terminology applied to ASR and LLM translation. Each item in `sources` is a tagged object with `"type": "local"` (`id`, `name`, `enabled`) or `"type": "subscription"` (`id`, `url`, `display_name`, `enabled`).

#### `translation`
- **Defaults**:
  - `mode`: `"disabled"`
  - `model_selection`: `{ "use_default_model": true, "backend": "api", "profile_id": null, "model": "" }`
  - `speaker_targets`: `[ { "target_language": "zh-Hans", "use_default_model": true, "backend": "api", "profile_id": null, "model": "", "thinking_enabled": false } ]`
  - `microphone_targets`: `[ { "target_language": "en", ... } ]`
  - `prompt`: `system_prompt` (default translation prompt with `{glossary}{context}` placeholders), `cache_optimization_enabled: true`, `context_enabled: true`, `include_speaker: true`, `include_microphone: true`, `include_chatbox: true`, `max_messages: 5`, `max_chars: 4000`.
- Supports `backend: "api"` or `backend: "plamo_local"` and optional `reasoning_control`.

#### `local_inference`
- **Defaults**: `gpu_preference: "auto"`.
- Global GPU selection preference shared by local inference runtimes (Vulkan `llama.cpp`, DirectML OCR).

#### `local_translation`
- **Defaults**: `device: "cpu"`, `gpu_device: null` (omitted when `null`).
- Device configuration for offline local PLaMo translation (`plamo-3-translate-0.8b-Q4_K_M.gguf`).

#### `mcp`
- **Defaults**:
  - `enabled`: `false`
  - `host`: `"127.0.0.1"`, `port`: `8768`
  - `require_token`: `true` (token resolved from `VRCS_MCP_TOKEN` or OS keyring)
  - `permissions`: `allow_read: true`, `allow_learning_write: true`, `allow_automation_write: false` (gates MCP automation write tools for creating, updating, enabling/disabling, and deleting automation rules), `allow_chatbox_send: false`, `allow_runtime_control: false`, `allow_settings_write: false`.
- Exposes the built-in Streamable HTTP/SSE MCP server used by external AI clients and the `--mcp-stdio` bridge.

#### `lan_server`
- **Defaults**:
  - `enabled`: `false`
  - `host`: `"0.0.0.0"`, `port`: `8769`
  - `node_name`: `""`
  - `mdns_enabled`: `true`
  - `allow_private_networks_only`: `true` (allows loopback, RFC 1918, link-local, IPv6 ULA, and `100.64.0.0/10` CGNAT/Tailscale/ZeroTier)
  - `exports`: `asr_qwen`: `true`, `translation_plamo`: `true`, `llm_llama`: `true`
- Exposes the TLS-pinned HTTPS LAN inference server (token resolved from `VRCS_LAN_SERVER_TOKEN` or OS keyring).
- **TLS identity**: Automatically generates and stores an ECDSA P-256 self-signed certificate and PKCS#8 private key in `lan_tls/cert.der` and `lan_tls/key.pk8` beside `config.json`.
- **mDNS discovery**: Advertises and discovers peers using service type `_vrcs-infer._tcp.local.` when `mdns_enabled` is `true`.
- **HTTPS endpoints**: Exposes `/v1/lan/health`, `/v1/lan/pair/request`, and `/v1/lan/pair/claim` (unauthenticated health/pairing routes), plus Bearer-authenticated `/v1/lan/catalog`, `/v1/lan/asr/transcriptions`, `/v1/lan/plamo/translate`, and `/v1/lan/llm/chat/completions`.

#### `lan_display`
- **Defaults**:
  - `enabled`: `false`
  - `host`: `"0.0.0.0"`, `port`: `8770`
  - `require_auth`: `true` (QR token / 6-digit PIN authentication derived from `VRCS_LAN_DISPLAY_TOKEN` or OS keyring secret `VRCS/LanDisplay/secret`)
  - `allow_private_networks_only`: `true` (allows loopback, RFC 1918, link-local, IPv6 ULA, and `100.64.0.0/10` CGNAT/Tailscale/ZeroTier)
  - `show_partials`: `true`, `show_translation_partials`: `true`
  - `include_speaker`: `true`, `include_microphone`: `true`, `include_chatbox`: `true`
  - `history_limit`: `100` (`10`..=`500`)
  - `permissions`: `allow_chatbox_send: true`, `allow_translation_control: true` (automatically projected to `false` when `require_auth` is `false`; protected from MCP settings patches)
- Serves the embedded LAN secondary screen web application over HTTP and WebSocket.
- **Session auth & limits**: Exchanging a QR token or 6-digit PIN via `POST /api/v1/session` issues the `vrcs_display_session` session cookie (rate-limited to 5 failed attempts per 60 seconds per client IP). Up to `8` concurrent WebSocket display clients (`MAX_DISPLAY_CLIENTS = 8`) are supported simultaneously.
- **HTTP & WebSocket endpoints**: Serves `GET /` and `GET /assets/{file}` (embedded web app), `GET /api/v1/auth/status` and `POST /api/v1/session` (auth), plus `GET /api/v1/bootstrap`, `GET /api/v1/subtitles`, `GET /api/v1/ws`, `POST /api/v1/ruby`, `PUT /api/v1/chatbox/preferences`, `POST /api/v1/chatbox/translate`, `POST /api/v1/chatbox/preview`, `POST /api/v1/chatbox/send`, `POST /api/v1/chatbox/clear-unitext`, `POST /api/v1/subtitles/{subtitle_id}/translate`, `POST /api/v1/language-session`, and `PATCH /api/v1/translation-settings`.

#### `language_presets`
- **Default**: `[]`
- Array of saved language presets (`id`, `name`, `speaker_recognition_languages`, `microphone_recognition_languages`, `translation_mode`, `speaker_targets`, `microphone_targets`, `osc_translation_strategy`).

#### `osc`
- **Defaults**:
  - `enabled`: `false`, `port`: `9000`
  - `mute_sync_enabled`: `true`, `preserve_original_text`: `true`
  - `translation_strategy`: `"preferred_only"`, `message_format` (default Chatbox format), `custom_format`: `null`
  - `overflow_policy`: `"split"`, `chunk_interval_seconds`: `8`
  - `inbound`: `{ "enabled": false, "port": 9002, "intercept_chatbox_input": true, "forward_unmatched": true }` (OSC inbound relay, gated by `features.osc_inbound`).

#### `unitext`
- **Defaults**: `enabled: false`, `port: 9000`, `tier: "auto"`, `interval_ms: 150`, `include_microphone: true`, `include_speaker: true`, `preserve_original_text: true`, `show_player_id: true`, `mute_sync_enabled: true`, `clear_after_seconds: 30`.
- Sends captions to an avatar-mounted UniText prop over local OSC (gated by `features.unitext`).

#### `anki`
- **Defaults**: `enabled: true`, `port: 8765`, `deck: ""`, `model: ""`, `front_field: ""`, `back_field: ""`.
- Configures AnkiConnect export (gated by `features.anki`).

#### `external_api`
- **Defaults**: `enabled: false`, `host: "127.0.0.1"`, `port: 8767`, `require_token: false`.
- Exposes a separate HTTP/WebSocket API for third-party integrations (gated by `features.external_api`; token resolved via `VRCS_EXTERNAL_API_TOKEN` or OS keyring).

#### `vrcx`
- **Defaults**: `enabled: false`, `port: 8799`, `include_in_asr_context: false`, `include_in_llm_context: false`.
- Connects to VRCX-0 for room/player context (gated by `features.vrcx`; token resolved via `VRCS_VRCX_INTEGRATION_TOKEN` or OS keyring).

#### `vr_overlay`
- **Defaults**: `enabled: false`, `backend: "auto"` (`"auto"`, `"openvr"`, or `"openxr"`), `translation_display: "all_languages"`.
- Contains three nested layout/behavior blocks:
  - `headset`: enabled by default when `vr_overlay.enabled` is true; configures distance (`distance_m: 1.2`), offsets, angles, opacity, `display_seconds`, `fade_seconds`, `font_size_px`, `lines_per_language`, partials, and `vr_drag_edit_enabled`.
  - `wrist`: wrist-attached subtitle panel (`anchor_mode`, `hand`, `dominant_hand`, `follow_view`, `max_entries: 5`, `idle_hide_seconds`, offsets/angles, opacity).
  - `wrist_menu`: quick-toggle wrist menu (`enabled: false`, `hand`, pose/size/opacity, and up to 10 `items` from `WristMenuItemId`, including pinned automations using `"automation:<id>"` where `<id>` is 1–128 ASCII characters from `a-z`, `A-Z`, `0-9`, `-`, `_`, or `.`).

#### `ocr`
- **Defaults**: `master_enabled: true`, `enabled: false`, `desktop_enabled: false`, `shortcut: "Ctrl+Alt+O"`, `device: "cpu"` (`"cpu"` or `"directml"` on Windows), `display_mode: "stereo"` (`"stereo"` or `"wrist"`), `timeout_seconds: 30`, `minimum_confidence: 0.6`, `region_fraction: 0.6`, `targets: [zh-Hans]`, `model_selection` (inherits default translation model), `use_vision_model: false`, `vision_model` (inherits default vision model), `hand_gesture_enabled: true`, `display_seconds: 15.0`, `background_opacity: 1.0`, `wrist` (defaults to `VrOcrWristConfig` in `AppConfig::default()`).

#### `vision`
- **Defaults**: `enabled: false`, `vr_enabled: true`, `display_mode: "world"` (`"world"` or `"wrist"`), `desktop_enabled: false`, `desktop_shortcut: "Ctrl+Alt+V"`, `use_default_model: true`, `profile_id: null`, `model: ""`, `thinking_enabled: false`, `answer_language: "zh-Hans"`, `system_prompt` (default concise visual Q&A prompt), `max_capture_seconds: 30`, `asr_finalize_timeout_ms: 10000`, `request_timeout_seconds: 60`, `max_output_tokens: 0`, `image_max_edge: 2048`, `image_max_bytes: 4194304`, `display_seconds: 30.0`, `wrist` (`VrOcrWristConfig`).

#### `ruby`
- **Defaults**: `enabled: false`, `font_scale: 0.55` (`0.40`..=`0.80`), `surfaces: { desktop: true, compact: true, vr_headset: true, vr_panel: true, lan_display: true, anki_export: "back_only" }`, `languages: { ja: { enabled: true, script: "hiragana" } }`.
- Controls local offline Ruby phonetic annotations above Japanese text (`script`: `"hiragana"`, `"katakana"`, or `"romaji_hepburn"`). `surfaces.anki_export` supports `"off"`, `"back_only"`, and `"front_and_back"`. Requires the managed `ja-sudachi` dictionary (`<storage.model_directory>/ruby/ja-sudachi/`).

---

## `custom-local-models.json` Sidecar Reference

User-imported custom local GGUF models are stored in a sidecar registry file named `custom-local-models.json` placed **beside `config.json`** (in the same directory resolved from `VRCS_CONFIG` or the platform application data directory).

Top-level JSON structure:
- `version`: integer registry format version (default: `1`).
- `models`: array of `CustomLocalModelRecord` entries (`id`, `name`, `model_path`, `shard_files`, optional `mmproj_path`, `total_bytes`, `metadata`, `capabilities`, `options`, `imported_at`).
- When importing without explicit `capabilities`, general models default to `["text_generation", "text_translation"]`, while dedicated translation models default to `["text_translation"]` only (plus `"image_understanding"` whenever `mmproj_path` is attached).

### `LocalLlamaOptions` Reference

Each entry's `options` object deserializes as `LocalLlamaOptions` (`#[serde(default, deny_unknown_fields)]`):

| Key | Type | Default | Validation / Allowed Values |
|---|---|---|---|
| `device` | string | `"auto"` | `"auto"`, `"gpu"`, or `"cpu"`. |
| `gpu_device` | string \| null | `null` *(omitted when `null`)* | Optional GPU preference string validated by `validate_gpu_preference` (follows `local_inference.gpu_preference` when unset). |
| `gpu_layers` | integer | `-1` | `-1` (offload all layers) or `0`..=`999`. |
| `ctx_size` | integer | `4096` | `512`..=`65536` tokens. |
| `parallel` | integer | `1` | `1`..=`4` concurrent request slots. |
| `threads` | integer \| null | `null` | Optional CPU thread override (`1`..=`64` when set). |
| `jinja` | boolean | `true` | Enables GGUF embedded Jinja chat templates. |
| `reasoning_format` | string | `"auto"` | `"auto"`, `"deepseek"`, or `"none"`. |
| `request_timeout_ms` | integer | `60000` | `5000`..=`300000` milliseconds. |
| `idle_unload_seconds` | integer | `300` | `0`..=`86400` seconds (`0` disables idle auto-unload). |
| `translation_protocol` | string | `"auto"` | Canonical `LocalTranslationProtocolSetting` wire value (see below). |

### `translation_protocol` Values

Valid canonical Rust serde wire values for `LocalTranslationProtocolSetting`:

| Value | Behavior |
|---|---|
| `auto` | Auto-detects the translation protocol from GGUF `tokenizer.chat_template`, `general.architecture`, `general.name`, or filename (falls back to `standard_chat`). |
| `standard_chat` | Uses standard OpenAI-compatible chat completions with VRCS's configured translation system prompt. |
| `plamo_pfml3` | Uses native PLaMo 3 (`PFML3`) raw `/v1/completions` prompt formatting; does not require a GGUF `chat_template`. |
| `translate_gemma` | Uses native TranslateGemma raw `/v1/completions` prompt formatting; does not require a GGUF `chat_template`. |
| `index_translate` | Uses native Index-Translate single-user chat prompt formatting with glossary handling. |
| `hunyuan_mt` | Uses native HY-MT / Hunyuan-MT single-user chat prompt formatting with glossary and context handling. |

---

## Core Startup Environment Variables

Standalone `vrcs-core` reads these 6 startup variables in `CoreOptions::from_env()` (`core/src/lib.rs`):

| Variable | Default | Description |
|---|---|---|
| `VRCS_CONFIG` | `config.json` | Path to the JSON configuration file. Also consulted by `--mcp-stdio` when `--url` and `VRCS_MCP_URL` are not set. |
| `VRCS_HOST` | `server.host` (`127.0.0.1`) | Overrides the Core HTTP/WebSocket listen host. |
| `VRCS_PORT` | `server.port` (`8766`) | Overrides the Core HTTP/WebSocket listen port (parsed as `u16`). |
| `VRCS_SESSION_TOKEN` | Ephemeral random token (loopback only) | Bearer token required by Core HTTP/WebSocket clients. **Required and must be non-empty** when listening on a non-loopback address. |
| `VRCS_SILERO_MODEL` | `<config_dir>/models/silero_vad.onnx` (auto-downloaded) | Path to a user-managed Silero VAD v6.2.1 ONNX model. Disables automatic download; SHA-256 and size are still verified, falling back to energy VAD on failure. |
| `VRCS_ASR_MODEL_DIR` | `storage.model_directory` (`models/asr`) | Overrides the shared directory used for managed local models and assets (Qwen, PLaMo, PP-OCRv6, and Ruby) at startup. |

### Headless Core Example

```bash
export VRCS_CONFIG=/etc/vrcs/config.json
export VRCS_HOST=0.0.0.0
export VRCS_PORT=8766
export VRCS_SESSION_TOKEN="replace-with-a-strong-session-token"
export VRCS_OPENAI_API_KEY="replace-with-your-openai-key"
./vrcs-core
```

---

## Credential & API Key Environment Overrides

### Precedence Rules

Credential resolution in `core/src/credentials.rs` follows a strict priority order:

1. **Primary environment variables** (checked in listed order; whitespace-only values are ignored).
2. **Legacy environment variables** (checked in listed order; whitespace-only values are ignored).
3. **Operating system keyring** (Windows Credential Manager, Linux Secret Service, or macOS Keychain).

When a matching environment variable is set to a non-empty value, it takes precedence over any key stored in the OS keyring and applies to all API profiles using that provider.

### Integration Tokens

| Variable | Keyring Target | Description |
|---|---|---|
| `VRCS_EXTERNAL_API_TOKEN` | `VRCS/ExternalAPI/token` | Bearer token for the External API (`external_api.require_token`). |
| `VRCS_MCP_TOKEN` | `VRCS/MCP/token` | Bearer token for the built-in MCP server (`mcp.require_token`) and the `--mcp-stdio` bridge. |
| `VRCS_LAN_SERVER_TOKEN` | `VRCS/LanServer/token` | Mandatory Bearer token for the LAN inference server (`lan_server.enabled`). |
| `VRCS_LAN_DISPLAY_TOKEN` | `VRCS/LanDisplay/secret` | Secret override for the LAN secondary screen QR token and 6-digit access code (`lan_display.require_auth`). |
| `VRCS_VRCX_INTEGRATION_TOKEN` | `VRCS/VRCXIntegration/token` | Shared authentication token for the VRCX-0 integration. |

### Provider API Key Overrides

All endpoints registered in `core/src/providers/registry.rs` (`ALL_ENDPOINTS`) resolve credentials as follows:

| Provider ID | Display Name | Primary Env Vars (in priority order) | Legacy Env Vars |
|---|---|---|---|
| `alibaba_cloud` | Alibaba Cloud Model Studio | `VRCS_QWEN_API_KEY`, `DASHSCOPE_API_KEY` | — |
| `qwen_ai` | Qwen AI (千问AI平台) | `VRCS_QWEN_AI_API_KEY` | — |
| `qwen_cloud` | QwenCloud | `VRCS_QWEN_CLOUD_API_KEY` | — |
| `alibaba_token_plan` | Alibaba Cloud Token Plan | `VRCS_ALIBABA_TOKEN_PLAN_API_KEY` | — |
| `openai` | OpenAI | `VRCS_OPENAI_API_KEY`, `OPENAI_API_KEY` | — |
| `groq` | Groq | `VRCS_GROQ_API_KEY`, `GROQ_API_KEY` | `VRCS_OPENAI_COMPATIBLE_API_KEY` |
| `openrouter` | OpenRouter | `VRCS_OPENROUTER_API_KEY`, `OPENROUTER_API_KEY` | `VRCS_OPENAI_COMPATIBLE_API_KEY` |
| `deepseek` | DeepSeek | `VRCS_DEEPSEEK_API_KEY`, `DEEPSEEK_API_KEY` | `VRCS_OPENAI_COMPATIBLE_API_KEY` |
| `mimo` | Xiaomi MiMo | `VRCS_MIMO_API_KEY`, `MIMO_API_KEY` | — |
| `gemini` | Google Gemini | `VRCS_GEMINI_API_KEY`, `GEMINI_API_KEY` | — |
| `deepl` | DeepL | `VRCS_DEEPL_API_KEY`, `DEEPL_API_KEY` | — |
| `microsoft_translator` | Microsoft Translator | `VRCS_MICROSOFT_TRANSLATOR_KEY` | — |
| `openai_compatible` | Custom OpenAI Compatible | `VRCS_OPENAI_COMPATIBLE_API_KEY` | — |
| `lm_studio` | LM Studio (local) | — | `VRCS_OPENAI_COMPATIBLE_API_KEY` |
| `ollama` | Ollama (local) | — | `VRCS_OPENAI_COMPATIBLE_API_KEY` |
| `index_translate` | Index-Translate | — *(no API key required)* | — |
| `qwen_local` | Local Qwen ASR (HTTP) | — *(no API key required)* | — |
| `llama_local` | Local Models (llama.cpp) | — *(no API key required)* | — |
| `vrcs_lan` | LAN Server | *(profile bearer token in keyring)* | — |

---

## Network Proxy Configuration

VRCS supports outbound HTTP, HTTPS, and SOCKS proxies configured via standard environment variables or operating system proxy settings (`core/src/proxy/`).

### Environment Variables & Precedence

| Variables (Lookup Order) | Applies To | Description |
|---|---|---|
| `HTTP_PROXY`, `http_proxy` | `http`, `ws` | Proxy URL for unencrypted HTTP and WebSocket requests. Falls back to `ALL_PROXY` / `all_proxy` when unset. |
| `HTTPS_PROXY`, `https_proxy` | `https`, `wss` | Proxy URL for TLS-encrypted HTTPS and WebSocket requests. Falls back to `ALL_PROXY` / `all_proxy` when unset. |
| `ALL_PROXY`, `all_proxy` | `http`, `https`, `ws`, `wss` | Fallback proxy URL used when the scheme-specific variable (`HTTP_PROXY` or `HTTPS_PROXY`) is unset or empty. |
| `NO_PROXY`, `no_proxy` | All schemes | Comma-separated list of bypass rules. Matching targets connect directly without using environment or OS proxies. |

**Precedence rules** (`core/src/proxy/resolve.rs`):

1. **Uppercase before lowercase**: For each pair, the uppercase variable is checked before the lowercase variable (for example, `HTTPS_PROXY` wins over `https_proxy` if both are set). Whitespace-only values are ignored.
2. **Loopback always bypasses proxies**: Requests targeting loopback hosts always connect directly regardless of proxy settings.
3. **`NO_PROXY` / `no_proxy` bypass**: If the target matches any rule in `NO_PROXY` / `no_proxy`, VRCS connects directly (skipping both environment and OS proxies).
4. **Environment variables over OS settings**: A valid environment proxy variable takes precedence over operating system proxy settings (`HTTPS_PROXY` / `https_proxy` → `ALL_PROXY` / `all_proxy` for `https`/`wss`; `HTTP_PROXY` / `http_proxy` → `ALL_PROXY` / `all_proxy` for `http`/`ws`).
5. **Operating system proxy fallback**: When no matching environment variable is set (or its value cannot be parsed), VRCS falls back to the OS proxy snapshot on Windows and macOS.

### Supported Proxy Schemes & `NO_PROXY` Rules

- **Supported schemes**: `http`, `https`, `socks4`, `socks4a`, `socks5`, and `socks5h`.
- **`socks://` normalization**: `socks://` is normalized to `socks5h://` so DNS resolution occurs through the SOCKS5 proxy.
- **Defaults & credentials**: Proxy values without an explicit scheme default to `http://` for environment variables (and `socks5h://` for OS SOCKS entries). SOCKS URLs without an explicit port default to port `1080`. Percent-encoded `user:pass@` proxy credentials are supported and redacted in debug logs.

**`NO_PROXY` / `no_proxy` matching rules** (comma-separated, case-insensitive, optional scheme prefix stripped):

| Rule Syntax | Example | Behavior |
|---|---|---|
| `*` | `*` | Matches all hosts and disables proxying globally. |
| `<local>` | `<local>` | Matches simple hostnames containing no dots or colons (for example, `intranet`). |
| Domain / suffix | `example.com`, `.example.com` | Matches the exact domain and any subdomain (for example, `api.example.com`). |
| Wildcard | `*.local`, `127.*` | Matches hostnames using `*` as a multi-character wildcard. |
| `host:port` / `[ipv6]:port` | `api.example.com:8443`, `[::1]:8766` | Matches only when both host and target port match. |
| IPv4 / IPv6 CIDR | `10.0.0.0/8`, `192.168.0.0/16`, `fd00::/8` | Matches target IP addresses within the CIDR range (including IPv4-mapped IPv6 addresses against IPv4 CIDRs). |

### Operating System Proxy Detection

- **Windows** (`core/src/proxy/platform.rs`): Reads `HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings` (`ProxyEnable`, `ProxyServer`, and `ProxyOverride`). Supports both single-endpoint `ProxyServer` values (applied to HTTP and HTTPS) and semicolon-separated per-protocol entries (`http=...;https=...;socks=...` or `socks5=...`), as well as semicolon-separated `ProxyOverride` rules (including `<local>`).
- **macOS** (`core/src/proxy/platform.rs`): Queries SystemConfiguration `SCDynamicStore` (`get_proxies()`) for HTTP, HTTPS, and SOCKS proxy settings, `ExceptionsList` bypass rules, and `ExcludeSimpleHostnames`.
- **Snapshot caching**: On Windows and macOS, OS proxy snapshots are cached in memory for `1500ms` (`SYSTEM_PROXY_CACHE_TTL`), so system proxy toggles take effect without restarting VRCS.
- **Linux (and other platforms)**: OS system proxy detection is disabled (`resolve_system_proxy` returns `None`). Proxy configuration on Linux is **environment-variable-only** (`HTTP_PROXY`, `HTTPS_PROXY`, `ALL_PROXY`, `NO_PROXY`, and their lowercase counterparts).

### Client Coverage & Loopback Exemptions

**Traffic routed through proxy resolution:**

- **Core HTTP clients** (`vrcs_core::configure_http_proxy` / `http_client_builder()` in `core/src/lib.rs`): Cloud ASR, translation, LLM, model downloads, and other outbound HTTP requests.
- **Streaming ASR WebSockets** (`connect_websocket` in `core/src/proxy/tunnel.rs`): Tunnels `ws://` and `wss://` connections through HTTP `CONNECT` or SOCKS proxies.
- **Desktop application updater** (`apps/desktop/src-tauri/src/app_updates.rs`): Routes update checks and downloads through `vrcs_core::configure_http_proxy`.
- **Remote glossary SSRF allowlisting** (`core/src/proxy/mod.rs`, `core/src/glossary/remote.rs`): Remote glossary subscription fetches enforce SSRF IP filtering, but exempt hosts matching `is_active_proxy_host` so routing through a local or LAN proxy is not blocked.

**Loopback bypasses and explicit exemptions:**

- **Automatic loopback bypass** (`core/src/proxy/resolve.rs`): Loopback destinations (`localhost`, `*.localhost`, IPv4 `127.0.0.0/8`, IPv6 `::1`, and IPv4-mapped IPv6 loopback addresses) always connect directly so local services (Core API, managed local models, VRCX, etc.) keep working when a proxy is enabled.
- **Explicit `.no_proxy()` exemptions**: Local loopback integrations explicitly disable proxying on their HTTP clients via `.no_proxy()`:
  - **AnkiConnect** (`core/src/anki/client.rs`)
  - **UniText** OSCQuery discovery (`core/src/unitext/mod.rs`)
  - **VRChat OSCQuery mute sync** (`core/src/vrchat_mute_sync.rs`)
  - **VRChat OSCQuery port-probe fallback** (`core/src/osc/oscquery_fallback.rs`, where `probe_candidate_ports` bypasses proxies when probing local `127.0.0.1` ports)

---

## Runtime & Developer Environment Variables

These 19 variables control logging, local runtimes, CLI remote targeting, MCP bridging, Linux privilege guards, VR/OpenVR/OpenXR paths, and developer/debug diagnostics across Core and Desktop:

| Variable | Scope | Platform | Description |
|---|---|---|---|
| `VRCS_LOG_DIR` | Core | All | Overrides the directory for daily rotating `errorlog.*.log` files (defaults to `~/.local/state/vrcs/logs` on Linux, `~/Library/Logs/VRCS` on macOS, or `<config_dir>/logs` on Windows). |
| `RUST_LOG` | Core & Desktop | All | `tracing_subscriber::EnvFilter` directive controlling log verbosity (default: `vrcs_core=info,vrcs_desktop_lib=info,tower_http=info`). |
| `VRCS_REMOTE_URL` | CLI (`vrcs`) | All | Explicit VRCS Core HTTP base URL for `vrcs` (`--connect` overrides this variable; requires `--token` or `VRCS_SESSION_TOKEN`). |
| `VRCS_MCP_URL` | Core & Desktop (`--mcp-stdio`) | All | Overrides the target MCP HTTP endpoint URL for the `--mcp-stdio` bridge (lower precedence than `--url`, higher than `config.json`). |
| `VRCS_LLAMA_SERVER` | Core | All | Overrides the `llama-server` executable path used for managed local Qwen ASR / local GGUF inference instead of the downloaded or bundled runtime. |
| `ORT_DYLIB_PATH` | Core | All | Overrides the ONNX Runtime shared library path (`onnxruntime.dll` / `libonnxruntime.so` / `libonnxruntime.dylib`) used for Silero VAD and local OCR. |
| `PKEXEC_UID` | Core & Desktop | Linux | Set by `pkexec` during polkit elevation. Both `vrcs-core` and `vrcs-desktop` refuse normal startup when `PKEXEC_UID` is present and only permit `--network-helper`. |
| `VRCS_VR_PREVIEW` | Desktop (`vr-preview` feature) | Windows / Linux | Enables the developer VR overlay preview harness. Accepts `mock` (offline mock state) or `live` (connected to live state). |
| `VRCS_PREVIEW_RUBY_DIC` | Desktop (`vr-preview` feature) | Windows / Linux | Enables `RubyService` on `VrUiDriver` in VR preview builds. Accepts either a Sudachi `system.dic` file path (resolving two parent directories up to the Ruby root) or a Ruby root directory. |
| `VRCS_VR_SURFACE_SMOKE` | Desktop (`vr-preview` feature) | Windows (debug) | When set, runs the GPU UI surface smoke test across VR preview panels during preview setup. |
| `VRCS_OCR_DEBUG_DIR` | Desktop | All | Directory where stereo VR OCR debug captures and eye metadata JSON files are dumped when set to a non-empty path. |
| `VRCS_GPU_UI_DUMP_DIR` | Desktop (tests) | Windows | Output directory for rendered GPU UI surface RGBA dumps during D3D11 surface rendering tests. |
| `VRCS_SURFACE_SMOKE_DIR` | Desktop (`vr-preview` feature) | Windows (debug) | Output directory for rendered panel images produced by `VRCS_VR_SURFACE_SMOKE`. |
| `VRCS_DEV_REEXEC` | Desktop (debug) | macOS | Internal guard set to `1` after macOS dev builds hard-link and re-exec as `VRCS` for proper Dock naming; set manually to skip re-exec. |
| `VR_OVERRIDE` | Desktop | Linux | OpenVR runtime root override. When set and no OpenVR path registry file exists, VRCS automatically populates `VR_CONFIG_PATH` and `VR_LOG_PATH` if unset. |
| `VR_PATHREG_OVERRIDE` | Desktop | Linux | Overrides the path to `openvrpaths.vrpath` checked alongside `VR_OVERRIDE` (default: `$XDG_CONFIG_HOME/openvr/openvrpaths.vrpath` or `~/.config/openvr/openvrpaths.vrpath`). |
| `VR_CONFIG_PATH` | Desktop | Linux | OpenVR configuration directory. Automatically defaulted to `$XDG_CONFIG_HOME/openvr` (or `~/.config/openvr`) when `VR_OVERRIDE` is set without a path registry. |
| `VR_LOG_PATH` | Desktop | Linux | OpenVR log directory. Automatically defaulted to `$XDG_CACHE_HOME/openvr` (or `~/.cache/openvr` / `/tmp/openvr`) when `VR_OVERRIDE` is set without a path registry. |
| `XR_RUNTIME_JSON` | Desktop | All (OpenXR) | Explicit path to the active OpenXR runtime manifest JSON file; inspected when probing OpenXR availability. |

---

## CLI Flags & Submodes

VRCS provides an interactive terminal UI and command-line interface via **`vrcs`** (bundled inside the desktop installation without duplicating `vrcs-core`: a 0-byte `vrcs -> vrcs-desktop` symlink on Linux/macOS and a thin `vrcs.exe` console client on Windows). Running `vrcs` in an interactive terminal launches the TUI directly, automatically attaching to a running desktop/Core instance via `<data_dir>/runtime-session.json` or starting a headless local Core when none is running.

Both `vrcs-core` (`core/src/main.rs`) and `vrcs-desktop` (`apps/desktop/src-tauri/src/main.rs`) also support dedicated low-level submodes invoked via command-line flags (`--network-helper`, `--mcp-stdio`, and `--headless-core` must be passed as `argv[1]`):

| Flag / Command | Binary | Platform | Description |
|---|---|---|---|
| `vrcs [tui [--compact] [--ascii] [--theme dark\|light]]` | `vrcs` / `vrcs-desktop` | All | Launches the interactive Ratatui TUI (Live subtitles, Chatbox, Learning/Dictionary, Automations, Settings/Models, Diagnostics, `Ctrl+K` Search/Command AI, `Ctrl+P` Presets). Honors `NO_COLOR`; mouse capture starts off (toggle with `M`). |
| `vrcs <status\|capture\|tail\|chatbox\|preset\|translate\|dict\|search\|ai\|models\|ocr\|vision\|daemon\|completions>` | `vrcs` / `vrcs-desktop` | All | Non-interactive CLI subcommands (support `--json`, `--config`, `--connect`, `--token`, `--standalone`). |
| `--headless-core [--config <PATH>] [--host <HOST>] [--port <PORT>] [--stdin-eof-exit]` | `vrcs-desktop` | All | Runs `vrcs-core` without initializing GUI/WebView/tray; used internally by Windows `vrcs.exe` and `vrcs daemon`. |
| `--network-helper` | `vrcs-core`, `vrcs-desktop` | Linux (`vrcs-core`), Linux & macOS (`vrcs-desktop`) | Runs the privileged VRChat network capture helper submode (invoked via polkit/pkexec on Linux) to attribute packets and extract session keys in an isolated process. |
| `--mcp-stdio [--url <URL>]` | `vrcs-core`, `vrcs-desktop` | All | Runs a stdio-to-Streamable-HTTP MCP bridge for external AI clients (Claude Desktop, Cursor, etc.). |
| `--release-self-test` | `vrcs-desktop` | All | Starts Core in a temporary directory on an ephemeral loopback port, verifies first-start Silero VAD v6.2.1 download/load, shuts down cleanly, and exits with status `0` on success or `1` on failure. |

### Connecting an External AI Client with `--mcp-stdio`

1. Enable the built-in MCP server in VRCS (`mcp.enabled = true`, default endpoint `http://127.0.0.1:8768/mcp`) and configure an MCP token in VRCS Settings (or set `VRCS_MCP_TOKEN`).
2. Endpoint URL resolution order for `--mcp-stdio`:
   1. `--url <ENDPOINT_URL>` CLI argument (highest priority)
   2. `VRCS_MCP_URL` environment variable
   3. `mcp.host` and `mcp.port` from `VRCS_CONFIG` (or `config.json`), defaulting to `http://127.0.0.1:8768/mcp`
3. Authentication token resolution order:
   1. `VRCS_MCP_TOKEN` environment variable
   2. Stored token in OS keyring (`VRCS/MCP/token`)

Example MCP client configuration:

```json
{
  "mcpServers": {
    "vrcs": {
      "command": "/path/to/vrcs-core",
      "args": ["--mcp-stdio", "--url", "http://127.0.0.1:8768/mcp"],
      "env": {
        "VRCS_MCP_TOKEN": "replace-with-your-mcp-token"
      }
    }
  }
}
```
