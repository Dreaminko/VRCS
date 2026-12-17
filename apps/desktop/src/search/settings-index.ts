import { visibleSettingsCategories } from "../settings/feature-availability.ts";
import type { FeatureSettings } from "../settings/types";
import type { QuickActionItem, SettingsSearchTarget } from "./types";

const SETTINGS_TARGETS: SettingsSearchTarget[] = [
  // Top-level categories (shown when query is empty, also searchable by name)
  {
    id: "cat-system",
    category: "system",
    titleKey: "settings.categories.system",
    pathKeys: ["settings.categories.system"],
    keywords: ["system", "general", "系统", "常规"],
  },
  {
    id: "cat-audio",
    category: "audio",
    titleKey: "settings.categories.audio",
    pathKeys: ["settings.categories.audio"],
    keywords: ["audio", "capture", "音频", "采集"],
  },
  {
    id: "cat-recognition",
    category: "recognition",
    titleKey: "settings.categories.recognition",
    pathKeys: ["settings.categories.recognition"],
    keywords: ["asr", "recognition", "speech", "语音识别", "识别"],
  },
  {
    id: "cat-translation",
    category: "translation",
    titleKey: "settings.categories.translation",
    pathKeys: ["settings.categories.translation"],
    keywords: ["translation", "translate", "翻译"],
  },
  {
    id: "cat-vr-overlay",
    category: "vr_overlay",
    titleKey: "settings.vrOverlay.title",
    pathKeys: ["settings.categories.vrOverlay"],
    keywords: ["vr", "overlay", "steamvr", "openxr", "openvr", "头显"],
    feature: "vr_overlay",
  },
  {
    id: "cat-vision",
    category: "vision",
    titleKey: "settings.categories.vision",
    pathKeys: ["settings.categories.vision"],
    keywords: ["vision", "ocr", "visual", "视觉"],
    feature: "ocr",
    secondaryFeature: "visual_question_answering",
  },
  {
    id: "cat-glossary",
    category: "glossary",
    titleKey: "settings.categories.glossary",
    pathKeys: ["settings.categories.glossary"],
    keywords: ["glossary", "terminology", "术语表"],
    feature: "glossary",
  },
  {
    id: "cat-api",
    category: "api",
    apiTab: "models",
    titleKey: "settings.categories.api",
    pathKeys: ["settings.categories.api"],
    keywords: ["api", "model", "模型", "接口"],
  },
  {
    id: "cat-learning",
    category: "learning",
    titleKey: "settings.learning.title",
    pathKeys: ["settings.categories.learning"],
    keywords: ["learning", "study", "学习"],
    feature: "learning",
  },
  {
    id: "cat-connections",
    category: "connections",
    titleKey: "settings.connections.title",
    pathKeys: ["settings.categories.connections"],
    keywords: ["connection", "vrchat", "integration", "连接", "集成"],
  },
  {
    id: "cat-about",
    category: "about",
    titleKey: "settings.categories.about",
    pathKeys: ["settings.categories.about"],
    keywords: ["about", "version", "license", "github", "关于", "版本"],
  },

  // Vision & OCR
  {
    id: "ocr-enable",
    category: "vision",
    titleKey: "settings.ocr.enable",
    pathKeys: ["settings.categories.vision", "settings.vrOcr.title"],
    detail: true,
    keywords: ["ocr", "text recognition", "pp-ocr", "文字识别"],
    feature: "ocr",
  },
  {
    id: "ocr-use-vision-model",
    category: "vision",
    titleKey: "settings.vrOcr.useVisionModel",
    pathKeys: ["settings.categories.vision", "settings.vrOcr.title"],
    descriptionKey: "settings.vrOcr.useVisionModelDescription",
    detail: true,
    keywords: ["ocr", "vision model", "llm", "multimodal", "视觉模型", "多模态"],
    feature: "ocr",
  },
  {
    id: "ocr-vision-model",
    category: "vision",
    titleKey: "settings.vrOcr.visionModel",
    pathKeys: ["settings.categories.vision", "settings.vrOcr.title"],
    detail: true,
    keywords: ["ocr", "vision model", "视觉识别模型", "视觉模型"],
    feature: "ocr",
  },
  {
    id: "ocr-device",
    category: "vision",
    titleKey: "settings.vrOcr.device",
    pathKeys: ["settings.categories.vision", "settings.vrOcr.title"],
    detail: true,
    keywords: ["ocr", "directml", "cpu", "gpu", "设备", "加速"],
    feature: "ocr",
  },
  {
    id: "ocr-keep-loaded",
    category: "vision",
    titleKey: "settings.vrOcr.keepLoaded",
    pathKeys: ["settings.categories.vision", "settings.vrOcr.title"],
    detail: true,
    keywords: ["ocr", "memory", "keep loaded", "内存", "常驻"],
    feature: "ocr",
  },
  {
    id: "ocr-shortcut",
    category: "vision",
    titleKey: "settings.ocr.shortcut",
    pathKeys: ["settings.categories.vision", "settings.vrOcr.title", "settings.ocr.desktop"],
    detail: true,
    keywords: ["ocr", "shortcut", "hotkey", "screenshot", "快捷键", "截图"],
    feature: "ocr",
  },
  {
    id: "ocr-target-languages",
    category: "vision",
    titleKey: "settings.vrOcr.targetLanguages",
    pathKeys: ["settings.categories.vision", "settings.vrOcr.title"],
    detail: true,
    keywords: ["ocr", "translation", "language", "目标语言", "翻译语言"],
    feature: "ocr",
  },
  {
    id: "ocr-vr-enable",
    category: "vision",
    titleKey: "settings.vrOcr.enable",
    pathKeys: ["settings.categories.vision", "settings.vrOcr.title", "settings.ocr.vr"],
    detail: true,
    keywords: ["vr ocr", "headset", "头显"],
    feature: "ocr",
  },
  {
    id: "ocr-vr-gesture",
    category: "vision",
    titleKey: "settings.vrOcr.gesture",
    pathKeys: ["settings.categories.vision", "settings.vrOcr.title", "settings.ocr.vr"],
    detail: true,
    keywords: ["vr ocr", "gesture", "grip", "手势", "握持"],
    feature: "ocr",
  },
  {
    id: "vision-enable",
    category: "vision",
    titleKey: "settings.vision.enable",
    pathKeys: ["settings.categories.vision", "settings.vision.title"],
    descriptionKey: "settings.vision.description",
    detail: true,
    keywords: ["vision", "vqa", "visual qa", "视觉问答"],
    feature: "visual_question_answering",
  },
  {
    id: "vision-shortcut",
    category: "vision",
    titleKey: "settings.vision.desktopShortcut",
    pathKeys: ["settings.categories.vision", "settings.vision.title", "settings.vision.desktopTitle"],
    detail: true,
    keywords: ["vision", "vqa", "shortcut", "screenshot", "视觉问答", "快捷键"],
    feature: "visual_question_answering",
  },
  {
    id: "vision-model",
    category: "vision",
    titleKey: "settings.vision.model",
    pathKeys: ["settings.categories.vision", "settings.vision.title"],
    detail: true,
    keywords: ["vision", "vqa", "vision model", "视觉问答", "视觉模型"],
    feature: "visual_question_answering",
  },
  {
    id: "vision-answer-language",
    category: "vision",
    titleKey: "settings.vision.answerLanguage",
    pathKeys: ["settings.categories.vision", "settings.vision.title"],
    detail: true,
    keywords: ["vision", "vqa", "answer language", "回答语言"],
    feature: "visual_question_answering",
  },
  {
    id: "vision-system-prompt",
    category: "vision",
    titleKey: "settings.vision.systemPrompt",
    pathKeys: ["settings.categories.vision", "settings.vision.title"],
    detail: true,
    keywords: ["vision", "prompt", "提示词"],
    feature: "visual_question_answering",
  },

  // API & Models
  {
    id: "api-text-default",
    category: "api",
    apiTab: "models",
    titleKey: "settings.modelAssignments.textDefault",
    pathKeys: ["settings.categories.api", "settings.modelAssignments.models"],
    detail: true,
    keywords: ["default", "text model", "llm", "默认文本模型"],
  },
  {
    id: "api-translation-default",
    category: "api",
    apiTab: "models",
    titleKey: "settings.modelAssignments.translationDefault",
    pathKeys: ["settings.categories.api", "settings.modelAssignments.models"],
    detail: true,
    keywords: ["default", "translation model", "默认翻译模型"],
  },
  {
    id: "api-vision-default",
    category: "api",
    apiTab: "models",
    titleKey: "settings.modelAssignments.visionDefault",
    pathKeys: ["settings.categories.api", "settings.modelAssignments.models"],
    detail: true,
    keywords: ["default", "vision model", "multimodal", "默认视觉模型", "视觉模型"],
  },
  {
    id: "api-task-translation",
    category: "api",
    apiTab: "models",
    titleKey: "settings.modelAssignments.translation",
    pathKeys: ["settings.categories.api", "settings.modelAssignments.models", "settings.modelAssignments.tasks"],
    detail: true,
    keywords: ["subtitle translation", "model", "字幕翻译模型"],
  },
  {
    id: "api-task-ocr-vision",
    category: "api",
    apiTab: "models",
    titleKey: "settings.modelAssignments.ocrVision",
    pathKeys: ["settings.categories.api", "settings.modelAssignments.models", "settings.modelAssignments.tasks"],
    detail: true,
    keywords: ["ocr", "vision", "model", "ocr 视觉识别", "视觉模型"],
    feature: "ocr",
  },
  {
    id: "api-task-ocr-translation",
    category: "api",
    apiTab: "models",
    titleKey: "settings.modelAssignments.ocrTranslation",
    pathKeys: ["settings.categories.api", "settings.modelAssignments.models", "settings.modelAssignments.tasks"],
    detail: true,
    keywords: ["ocr", "translation", "ocr 翻译"],
    feature: "ocr",
  },
  {
    id: "api-task-vision-qa",
    category: "api",
    apiTab: "models",
    titleKey: "settings.modelAssignments.visionQuestions",
    pathKeys: ["settings.categories.api", "settings.modelAssignments.models", "settings.modelAssignments.tasks"],
    detail: true,
    keywords: ["vision", "vqa", "model", "视觉问答", "视觉模型"],
    feature: "visual_question_answering",
  },
  {
    id: "api-task-learning-ai",
    category: "api",
    apiTab: "models",
    titleKey: "settings.modelAssignments.learningAi",
    pathKeys: ["settings.categories.api", "settings.modelAssignments.models", "settings.modelAssignments.tasks"],
    detail: true,
    keywords: ["learning", "ai", "analysis", "学习 ai"],
    feature: "learning",
  },
  {
    id: "api-task-titles",
    category: "api",
    apiTab: "models",
    titleKey: "settings.modelAssignments.conversationTitles",
    pathKeys: ["settings.categories.api", "settings.modelAssignments.models", "settings.modelAssignments.tasks"],
    detail: true,
    keywords: ["title", "summary", "对话标题"],
  },
  {
    id: "api-local-gpu",
    category: "api",
    apiTab: "local",
    titleKey: "settings.localGpu.defaultDevice",
    pathKeys: ["settings.categories.api", "settings.recognition.localModels", "settings.localGpu.title"],
    detail: true,
    keywords: ["gpu", "vulkan", "cuda", "device", "显卡", "本地推理"],
  },
  {
    id: "api-local-dir",
    category: "api",
    apiTab: "local",
    titleKey: "settings.modelAssignments.globalModelDirectory",
    pathKeys: ["settings.categories.api", "settings.recognition.localModels"],
    detail: true,
    keywords: ["model directory", "path", "folder", "模型目录"],
  },
  {
    id: "api-local-qwen",
    category: "api",
    apiTab: "local",
    titleKey: "settings.recognition.qwenModels",
    pathKeys: ["settings.categories.api", "settings.recognition.localModels"],
    detail: true,
    keywords: ["qwen", "asr", "local", "runtime", "下载", "本地识别"],
  },
  {
    id: "api-local-plamo",
    category: "api",
    apiTab: "local",
    titleKey: "settings.translation.localTranslation",
    pathKeys: ["settings.categories.api", "settings.recognition.localModels"],
    detail: true,
    keywords: ["plamo", "local translation", "本地翻译"],
  },
  {
    id: "api-local-gguf",
    category: "api",
    apiTab: "local",
    titleKey: "settings.localLlama.title",
    pathKeys: ["settings.categories.api", "settings.recognition.localModels"],
    detail: true,
    keywords: ["gguf", "llama", "mmproj", "custom", "本地模型", "自定义模型"],
  },
  {
    id: "api-profiles",
    category: "api",
    apiTab: "profiles",
    titleKey: "settings.modelAssignments.profiles",
    pathKeys: ["settings.categories.api"],
    detail: true,
    keywords: ["api", "profile", "key", "provider", "openai", "gemini", "deepseek", "接口", "密钥"],
  },

  // System
  {
    id: "sys-language",
    category: "system",
    titleKey: "settings.system.language",
    pathKeys: ["settings.categories.system", "settings.system.general"],
    detail: true,
    keywords: ["ui language", "locale", "界面语言", "中文", "english", "日本語"],
  },
  {
    id: "sys-theme",
    category: "system",
    titleKey: "settings.system.theme",
    pathKeys: ["settings.categories.system", "settings.system.general"],
    detail: true,
    keywords: ["theme", "dark", "light", "appearance", "主题", "深色", "浅色"],
  },
  {
    id: "sys-font",
    category: "system",
    titleKey: "settings.system.font",
    pathKeys: ["settings.categories.system", "settings.system.general"],
    detail: true,
    keywords: ["font", "typeface", "custom font", "字体", "自定义字体", "字體", "フォント"],
  },
  {
    id: "sys-time-format",
    category: "system",
    titleKey: "settings.system.timeFormat",
    pathKeys: ["settings.categories.system", "settings.system.general"],
    detail: true,
    keywords: ["time", "12h", "24h", "时间格式"],
  },
  {
    id: "sys-scale",
    category: "system",
    titleKey: "settings.system.interfaceScale",
    pathKeys: ["settings.categories.system", "settings.system.general"],
    detail: true,
    keywords: ["scale", "zoom", "size", "font", "界面大小", "缩放"],
  },
  {
    id: "sys-reduce-motion",
    category: "system",
    titleKey: "settings.system.reduceMotion",
    pathKeys: ["settings.categories.system", "settings.system.general"],
    detail: true,
    keywords: ["motion", "animation", "减少动态效果", "动画"],
  },
  {
    id: "sys-compact-lock",
    category: "system",
    titleKey: "settings.system.compactLockShortcut",
    pathKeys: ["settings.categories.system", "settings.system.general"],
    detail: true,
    keywords: ["compact", "lock", "shortcut", "floating", "悬浮字幕", "锁定快捷键"],
  },
  {
    id: "sys-start-behavior",
    category: "system",
    titleKey: "settings.system.transcriptionStartBehavior",
    pathKeys: ["settings.categories.system", "settings.conversationTitles.title"],
    detail: true,
    keywords: ["conversation", "start", "new conversation", "开始转录", "新对话"],
  },
  {
    id: "sys-auto-title",
    category: "system",
    titleKey: "settings.conversationTitles.autoGenerate",
    pathKeys: ["settings.categories.system", "settings.conversationTitles.title"],
    detail: true,
    keywords: ["summary title", "auto title", "自动生成对话标题", "摘要标题"],
  },
  {
    id: "sys-auto-summary",
    category: "system",
    titleKey: "settings.conversationTitles.autoGenerateSummary",
    pathKeys: ["settings.categories.system", "settings.conversationTitles.title"],
    detail: true,
    keywords: ["conversation summary", "auto summary", "自动生成对话总结", "会话总结"],
  },
  {
    id: "sys-include-player-names",
    category: "system",
    titleKey: "settings.conversationTitles.includePlayerNames",
    pathKeys: ["settings.categories.system", "settings.conversationTitles.title"],
    detail: true,
    keywords: ["player names", "summary privacy", "玩家名称", "对话总结"],
  },
  {
    id: "sys-storage-quota",
    category: "system",
    titleKey: "settings.storage.quota",
    pathKeys: ["settings.categories.system", "settings.storage.title"],
    detail: true,
    keywords: ["storage", "quota", "database", "history limit", "空间上限", "数据库"],
  },
  {
    id: "sys-clear-history",
    category: "system",
    titleKey: "settings.storage.clearHistory",
    pathKeys: ["settings.categories.system", "settings.storage.title"],
    detail: true,
    keywords: ["clear", "delete", "history", "清空历史", "字幕记录"],
  },
  {
    id: "sys-autostart",
    category: "system",
    titleKey: "settings.system.launchAtStartup",
    pathKeys: ["settings.categories.system"],
    detail: true,
    keywords: ["autostart", "boot", "startup", "开机自启"],
  },
  {
    id: "sys-tray",
    category: "system",
    titleKey: "settings.system.minimizeToTray",
    pathKeys: ["settings.categories.system"],
    detail: true,
    keywords: ["tray", "minimize", "系统托盘"],
  },
  {
    id: "sys-admin",
    category: "system",
    titleKey: "settings.system.runAsAdministrator",
    pathKeys: ["settings.categories.system"],
    detail: true,
    keywords: ["admin", "administrator", "管理员"],
  },
  {
    id: "sys-downloads",
    category: "system",
    titleKey: "settings.downloads.source",
    pathKeys: ["settings.categories.system"],
    detail: true,
    keywords: ["download", "mirror", "official", "下载源", "镜像"],
  },
  {
    id: "sys-features",
    category: "system",
    titleKey: "settings.features.title",
    pathKeys: ["settings.categories.system"],
    detail: true,
    keywords: ["features", "preset", "module", "功能预设", "开关"],
  },
  {
    id: "sys-onboarding",
    category: "system",
    titleKey: "settings.system.runOnboarding",
    pathKeys: ["settings.categories.system"],
    detail: true,
    keywords: ["onboarding", "guide", "wizard", "首次使用指南", "引导"],
  },
  {
    id: "sys-debug-export",
    category: "system",
    titleKey: "settings.debug.export",
    pathKeys: ["settings.categories.system", "settings.debug.title"],
    detail: true,
    keywords: ["debug", "log", "error report", "导出错误报告", "日志"],
  },

  // Capture / Audio
  {
    id: "audio-other-voice",
    category: "audio",
    titleKey: "settings.audio.otherVoice",
    pathKeys: ["settings.categories.audio"],
    detail: true,
    keywords: ["speaker", "loopback", "output device", "system audio", "对方语音", "系统输出"],
  },
  {
    id: "audio-own-voice",
    category: "audio",
    titleKey: "settings.audio.ownVoice",
    pathKeys: ["settings.categories.audio"],
    detail: true,
    keywords: ["microphone", "mic", "input device", "test", "麦克风"],
  },
  {
    id: "audio-mic-threshold",
    category: "audio",
    titleKey: "settings.audio.triggerThreshold",
    pathKeys: ["settings.categories.audio", "settings.audio.ownVoice"],
    detail: true,
    keywords: ["threshold", "gain", "sensitivity", "触发阈值", "音量"],
  },
  {
    id: "audio-network-capture",
    category: "audio",
    titleKey: "settings.capture.networkTitle",
    pathKeys: ["settings.categories.audio"],
    detail: true,
    keywords: ["vrchat", "network", "player audio", "per-player", "网络采集", "分玩家音轨"],
  },

  // Recognition
  {
    id: "rec-source",
    category: "recognition",
    titleKey: "settings.recognition.source",
    pathKeys: ["settings.categories.recognition"],
    detail: true,
    keywords: ["asr", "qwen", "cloud", "whisper", "fun-asr", "识别来源", "语音识别"],
  },
  {
    id: "rec-language",
    category: "recognition",
    titleKey: "settings.recognition.recognitionLanguage",
    pathKeys: ["settings.categories.recognition"],
    detail: true,
    keywords: ["spoken language", "preferred", "识别语言", "说话语言"],
  },
  {
    id: "rec-keep-loaded",
    category: "recognition",
    titleKey: "settings.recognition.qwenKeepLoaded",
    pathKeys: ["settings.categories.recognition"],
    detail: true,
    keywords: ["qwen", "memory", "keep loaded", "保持加载"],
  },
  {
    id: "rec-context",
    category: "recognition",
    titleKey: "settings.recognition.context",
    pathKeys: ["settings.categories.recognition"],
    detail: true,
    keywords: ["context", "prompt", "识别上下文"],
  },

  // Translation
  {
    id: "trans-mode",
    category: "translation",
    titleKey: "settings.translation.mode",
    pathKeys: ["settings.categories.translation"],
    detail: true,
    keywords: ["translation mode", "plamo", "llm", "deepl", "翻译模式"],
  },
  {
    id: "trans-target-other",
    category: "translation",
    titleKey: "settings.translation.targetLanguageForOtherParty",
    pathKeys: ["settings.categories.translation", "settings.translation.targetLanguageSettings"],
    detail: true,
    keywords: ["target language", "speaker", "翻译对方说话", "目标语言"],
  },
  {
    id: "trans-target-self",
    category: "translation",
    titleKey: "settings.translation.targetLanguageForSelf",
    pathKeys: ["settings.categories.translation", "settings.translation.targetLanguageSettings"],
    detail: true,
    keywords: ["target language", "microphone", "chatbox", "翻译我的说话", "目标语言"],
  },

  // VR Overlay
  {
    id: "vr-enable",
    category: "vr_overlay",
    titleKey: "settings.vrOverlay.enable",
    pathKeys: ["settings.categories.vrOverlay"],
    detail: true,
    keywords: ["vr", "overlay", "steamvr", "启用 vr overlay"],
    feature: "vr_overlay",
  },
  {
    id: "vr-headset",
    category: "vr_overlay",
    titleKey: "settings.vrOverlay.enableHeadset",
    pathKeys: ["settings.categories.vrOverlay"],
    detail: true,
    keywords: ["headset", "hmd", "subtitles", "头显字幕"],
    feature: "vr_overlay",
  },
  {
    id: "vr-wrist",
    category: "vr_overlay",
    titleKey: "settings.vrOverlay.enableWrist",
    pathKeys: ["settings.categories.vrOverlay"],
    detail: true,
    keywords: ["wrist", "hand", "手腕对话"],
    feature: "vr_overlay",
  },
  {
    id: "vr-display-seconds",
    category: "vr_overlay",
    titleKey: "settings.vrOverlay.displaySeconds",
    pathKeys: ["settings.categories.vrOverlay"],
    detail: true,
    keywords: ["duration", "fade", "显示时长"],
    feature: "vr_overlay",
  },

  // Glossaries
  {
    id: "glossary-llm",
    category: "glossary",
    titleKey: "settings.glossary.llmEnabled",
    pathKeys: ["settings.categories.glossary"],
    detail: true,
    keywords: ["glossary", "llm", "translation", "术语表", "用于翻译"],
    feature: "glossary",
  },
  {
    id: "glossary-asr",
    category: "glossary",
    titleKey: "settings.glossary.asrEnabled",
    pathKeys: ["settings.categories.glossary"],
    detail: true,
    keywords: ["glossary", "asr", "recognition", "术语表", "用于语音识别"],
    feature: "glossary",
  },
  {
    id: "glossary-sub",
    category: "glossary",
    titleKey: "settings.glossary.addSubscription",
    pathKeys: ["settings.categories.glossary", "settings.glossary.sourcesTitle"],
    detail: true,
    keywords: ["subscription", "url", "import", "添加订阅", "术语表"],
    feature: "glossary",
  },

  // Learning
  {
    id: "learning-selection-lookup",
    category: "learning",
    titleKey: "settings.dictionary.selectionLookup",
    pathKeys: ["settings.categories.learning", "settings.dictionary.title"],
    detail: true,
    keywords: ["yomitan", "dictionary", "lookup", "划词查词", "词典"],
    feature: "learning",
  },
  {
    id: "learning-import-dict",
    category: "learning",
    titleKey: "settings.dictionary.importYomitan",
    pathKeys: ["settings.categories.learning", "settings.dictionary.title"],
    detail: true,
    keywords: ["yomitan", "zip", "import", "导入词典"],
    feature: "learning",
  },

  // Connections
  {
    id: "conn-osc",
    category: "connections",
    titleKey: "settings.osc.enable",
    pathKeys: ["settings.categories.connections", "settings.osc.title"],
    detail: true,
    keywords: ["osc", "chatbox", "vrchat", "启用 osc"],
  },
  {
    id: "conn-osc-mute",
    category: "connections",
    titleKey: "settings.osc.muteSync",
    pathKeys: ["settings.categories.connections", "settings.osc.title"],
    detail: true,
    keywords: ["osc", "mute", "sync", "静音同步"],
  },
  {
    id: "conn-osc-inbound",
    category: "connections",
    titleKey: "settings.oscInbound.title",
    pathKeys: ["settings.categories.connections"],
    detail: true,
    keywords: ["osc", "inbound", "relay", "third party", "中继", "第三方"],
  },
  {
    id: "conn-unitext",
    category: "connections",
    titleKey: "settings.unitext.enable",
    pathKeys: ["settings.categories.connections", "settings.unitext.title"],
    detail: true,
    keywords: ["unitext", "avatar", "prop"],
  },
  {
    id: "conn-anki",
    category: "connections",
    titleKey: "settings.anki.enable",
    pathKeys: ["settings.categories.connections", "settings.anki.title"],
    detail: true,
    keywords: ["anki", "ankiconnect", "flashcard", "启用 ankiconnect"],
    feature: "anki",
  },
  {
    id: "conn-anki-deck",
    category: "connections",
    titleKey: "settings.anki.deck",
    pathKeys: ["settings.categories.connections", "settings.anki.title"],
    detail: true,
    keywords: ["anki", "deck", "note type", "牌组"],
    feature: "anki",
  },
  {
    id: "conn-vrcx",
    category: "connections",
    titleKey: "settings.vrcx.enabled",
    pathKeys: ["settings.categories.connections", "settings.vrcx.title"],
    detail: true,
    keywords: ["vrcx", "world", "room", "成员", "世界"],
    feature: "vrcx",
  },
  {
    id: "conn-mcp",
    category: "connections",
    titleKey: "settings.system.mcp.enabled",
    pathKeys: ["settings.categories.connections", "settings.system.mcp.title"],
    detail: true,
    keywords: ["mcp", "stdio", "sse", "server", "token"],
    feature: "mcp",
  },
  {
    id: "conn-external-api",
    category: "connections",
    titleKey: "settings.system.externalApi.title",
    pathKeys: ["settings.categories.connections"],
    detail: true,
    keywords: ["external", "http", "api", "token", "外部接口"],
    feature: "external_api",
  },
];

export const QUICK_ACTIONS: QuickActionItem[] = [
  {
    id: "newConversation",
    titleKey: "conversations.create",
    keywords: ["new", "conversation", "session", "新建", "对话"],
  },
  {
    id: "toggleChatbox",
    titleKey: "navigation.chatbox",
    keywords: ["chatbox", "osc", "send", "消息", "发送"],
  },
  {
    id: "enterCompact",
    titleKey: "navigation.compact",
    keywords: ["compact", "floating", "overlay", "悬浮", "紧凑"],
  },
];

function tokenizeFuzzyQuery(query: string): string[] {
  const spaced = query
    .trim()
    .toLocaleLowerCase()
    .replace(/([a-z0-9])([^\x00-\x7f])/gi, "$1 $2")
    .replace(/([^\x00-\x7f])([a-z0-9])/gi, "$1 $2");
  return spaced.split(/\s+/).filter(Boolean);
}

function isSubsequence(needle: string, haystack: string): boolean {
  if (needle.length < 2 || needle.length > haystack.length) return false;
  let needleIdx = 0;
  for (let i = 0; i < haystack.length && needleIdx < needle.length; i += 1) {
    if (haystack[i] === needle[needleIdx]) needleIdx += 1;
  }
  return needleIdx === needle.length;
}

type IndexedSettingsTarget = {
  target: SettingsSearchTarget;
  title: string;
  path: string;
  desc: string;
  keywords: string[];
  combined: string;
  compactTitle: string;
  compactPathTitle: string;
};

const indexedTargetsCache = new WeakMap<(key: string) => string, IndexedSettingsTarget[]>();

function getIndexedTargets(t: (key: string) => string): IndexedSettingsTarget[] {
  let cached = indexedTargetsCache.get(t);
  if (!cached) {
    cached = SETTINGS_TARGETS.map((target) => {
      const title = t(target.titleKey).toLocaleLowerCase();
      const path = target.pathKeys.map((key) => t(key)).join(" ").toLocaleLowerCase();
      const desc = target.descriptionKey ? t(target.descriptionKey).toLocaleLowerCase() : "";
      const keywords = target.keywords.map((kw) => kw.toLocaleLowerCase());
      return {
        target,
        title,
        path,
        desc,
        keywords,
        combined: `${path} ${title} ${desc} ${keywords.join(" ")}`,
        compactTitle: title.replace(/\s+/g, ""),
        compactPathTitle: `${path}${title}`.replace(/\s+/g, ""),
      };
    });
    indexedTargetsCache.set(t, cached);
  }
  return cached;
}

function scoreTarget(
  indexed: IndexedSettingsTarget,
  needle: string,
  tokens: string[],
): number {
  const { target, title, path, desc, keywords, combined, compactTitle, compactPathTitle } = indexed;

  let score = 0;
  if (title === needle) score = 100;
  else if (title.startsWith(needle)) score = 92;
  else if (title.includes(needle)) score = 84;
  else if (`${path} ${title}`.includes(needle)) score = 70;
  else if (desc.includes(needle)) score = 60;
  else if (keywords.some((kw) => kw.includes(needle))) score = 55;
  else if (tokens.length > 1 && tokens.every((token) => combined.includes(token))) {
    const titleHits = tokens.filter((token) => title.includes(token)).length;
    const descHits = tokens.filter((token) => desc.includes(token)).length;
    score = 62 + titleHits * 6 + descHits * 2;
  } else {
    const compactNeedle = needle.replace(/\s+/g, "");
    if (isSubsequence(compactNeedle, compactTitle)) score = 46;
    else if (isSubsequence(compactNeedle, compactPathTitle)) score = 38;
  }

  if (score === 0) return 0;
  return score + (target.detail ? 4 : 0);
}

export function matchSettingsTargets(
  query: string,
  features: FeatureSettings | undefined,
  t: (key: string) => string,
): SettingsSearchTarget[] {
  const visible = features ? new Set(visibleSettingsCategories(features)) : null;
  const available = getIndexedTargets(t).filter(({ target }) => {
    if (visible && !visible.has(target.category)) return false;
    if (!features || !target.feature) return true;
    return Boolean(features[target.feature] || (target.secondaryFeature && features[target.secondaryFeature]));
  });
  const needle = query.trim().toLocaleLowerCase();
  if (!needle) return available.filter(({ target }) => !target.detail).map(({ target }) => target);

  const tokens = tokenizeFuzzyQuery(needle);
  return available
    .map((indexed) => ({ item: indexed.target, score: scoreTarget(indexed, needle, tokens) }))
    .filter((entry) => entry.score > 0)
    .sort((a, b) => b.score - a.score)
    .map((entry) => entry.item);
}

export function matchQuickActions(
  query: string,
  t: (key: string) => string,
): QuickActionItem[] {
  const needle = query.trim().toLocaleLowerCase();
  if (!needle) return QUICK_ACTIONS;
  return QUICK_ACTIONS.filter((item) => {
    const title = t(item.titleKey).toLocaleLowerCase();
    return title.includes(needle)
      || item.keywords.some((kw) => kw.toLocaleLowerCase().includes(needle));
  });
}
