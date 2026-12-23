import { visibleSettingsCategories } from "../settings/feature-availability.ts";
import type { FeatureSettings } from "../settings/types";
import type { QuickActionItem, SettingsSearchTarget } from "./types";

export const SETTINGS_TARGETS: SettingsSearchTarget[] = [
  // Top-level categories (shown when query is empty, also searchable by name)
  {
    id: "cat-system",
    category: "system",
    titleKey: "settings.categories.system",
    pathKeys: ["settings.categories.system"],
    keywordsKey: "globalSearch.settingsKeywords.cat-system",
    keywords: [],
  },
  {
    id: "cat-audio",
    category: "audio",
    titleKey: "settings.categories.audio",
    pathKeys: ["settings.categories.audio"],
    keywordsKey: "globalSearch.settingsKeywords.cat-audio",
    keywords: [],
  },
  {
    id: "cat-recognition",
    category: "recognition",
    titleKey: "settings.categories.recognition",
    pathKeys: ["settings.categories.recognition"],
    keywordsKey: "globalSearch.settingsKeywords.cat-recognition",
    keywords: ["asr"],
  },
  {
    id: "cat-translation",
    category: "translation",
    titleKey: "settings.categories.translation",
    pathKeys: ["settings.categories.translation"],
    keywordsKey: "globalSearch.settingsKeywords.cat-translation",
    keywords: [],
  },
  {
    id: "cat-vr-overlay",
    category: "vr_overlay",
    titleKey: "settings.vrOverlay.title",
    pathKeys: ["settings.categories.vrOverlay"],
    keywordsKey: "globalSearch.settingsKeywords.cat-vr-overlay",
    keywords: ["vr", "overlay", "steamvr", "openxr", "openvr"],
    feature: "vr_overlay",
  },
  {
    id: "cat-vision",
    category: "vision",
    titleKey: "settings.categories.vision",
    pathKeys: ["settings.categories.vision"],
    keywordsKey: "globalSearch.settingsKeywords.cat-vision",
    keywords: ["ocr"],
    feature: "ocr",
    secondaryFeature: "visual_question_answering",
  },
  {
    id: "cat-glossary",
    category: "glossary",
    titleKey: "settings.categories.glossary",
    pathKeys: ["settings.categories.glossary"],
    keywordsKey: "globalSearch.settingsKeywords.cat-glossary",
    keywords: [],
    feature: "glossary",
  },
  {
    id: "cat-api",
    category: "api",
    apiTab: "models",
    titleKey: "settings.categories.api",
    pathKeys: ["settings.categories.api"],
    keywordsKey: "globalSearch.settingsKeywords.cat-api",
    keywords: ["api"],
  },
  {
    id: "cat-learning",
    category: "learning",
    titleKey: "settings.learning.title",
    pathKeys: ["settings.categories.learning"],
    keywordsKey: "globalSearch.settingsKeywords.cat-learning",
    keywords: [],
    feature: "learning",
  },
  {
    id: "cat-connections",
    category: "connections",
    titleKey: "settings.connections.title",
    pathKeys: ["settings.categories.connections"],
    keywordsKey: "globalSearch.settingsKeywords.cat-connections",
    keywords: ["vrchat"],
  },
  {
    id: "cat-about",
    category: "about",
    titleKey: "settings.categories.about",
    pathKeys: ["settings.categories.about"],
    keywordsKey: "globalSearch.settingsKeywords.cat-about",
    keywords: ["github"],
  },

  // Vision & OCR
  {
    id: "ocr-enable",
    category: "vision",
    titleKey: "settings.ocr.enable",
    pathKeys: ["settings.categories.vision", "settings.vrOcr.title"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.ocr-enable",
    keywords: ["ocr", "pp-ocr"],
    feature: "ocr",
  },
  {
    id: "ocr-use-vision-model",
    category: "vision",
    titleKey: "settings.vrOcr.useVisionModel",
    pathKeys: ["settings.categories.vision", "settings.vrOcr.title"],
    descriptionKey: "settings.vrOcr.useVisionModelDescription",
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.ocr-use-vision-model",
    keywords: ["ocr", "llm"],
    feature: "ocr",
  },
  {
    id: "ocr-vision-model",
    category: "vision",
    titleKey: "settings.vrOcr.visionModel",
    pathKeys: ["settings.categories.vision", "settings.vrOcr.title"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.ocr-vision-model",
    keywords: ["ocr"],
    feature: "ocr",
  },
  {
    id: "ocr-device",
    category: "vision",
    titleKey: "settings.vrOcr.device",
    pathKeys: ["settings.categories.vision", "settings.vrOcr.title"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.ocr-device",
    keywords: ["ocr", "directml", "cpu", "gpu"],
    feature: "ocr",
  },
  {
    id: "ocr-keep-loaded",
    category: "vision",
    titleKey: "settings.vrOcr.keepLoaded",
    pathKeys: ["settings.categories.vision", "settings.vrOcr.title"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.ocr-keep-loaded",
    keywords: ["ocr"],
    feature: "ocr",
  },
  {
    id: "ocr-shortcut",
    category: "vision",
    titleKey: "settings.ocr.shortcut",
    pathKeys: ["settings.categories.vision", "settings.vrOcr.title", "settings.ocr.desktop"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.ocr-shortcut",
    keywords: ["ocr"],
    feature: "ocr",
  },
  {
    id: "ocr-target-languages",
    category: "vision",
    titleKey: "settings.vrOcr.targetLanguages",
    pathKeys: ["settings.categories.vision", "settings.vrOcr.title"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.ocr-target-languages",
    keywords: ["ocr"],
    feature: "ocr",
  },
  {
    id: "ocr-vr-enable",
    category: "vision",
    titleKey: "settings.vrOcr.enable",
    pathKeys: ["settings.categories.vision", "settings.vrOcr.title", "settings.ocr.vr"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.ocr-vr-enable",
    keywords: ["vr", "ocr"],
    feature: "ocr",
  },
  {
    id: "ocr-vr-gesture",
    category: "vision",
    titleKey: "settings.vrOcr.gesture",
    pathKeys: ["settings.categories.vision", "settings.vrOcr.title", "settings.ocr.vr"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.ocr-vr-gesture",
    keywords: ["vr", "ocr"],
    feature: "ocr",
  },
  {
    id: "vision-enable",
    category: "vision",
    titleKey: "settings.vision.enable",
    pathKeys: ["settings.categories.vision", "settings.vision.title"],
    descriptionKey: "settings.vision.description",
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.vision-enable",
    keywords: ["vqa"],
    feature: "visual_question_answering",
  },
  {
    id: "vision-shortcut",
    category: "vision",
    titleKey: "settings.vision.desktopShortcut",
    pathKeys: ["settings.categories.vision", "settings.vision.title", "settings.vision.desktopTitle"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.vision-shortcut",
    keywords: ["vqa"],
    feature: "visual_question_answering",
  },
  {
    id: "vision-model",
    category: "vision",
    titleKey: "settings.vision.model",
    pathKeys: ["settings.categories.vision", "settings.vision.title"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.vision-model",
    keywords: ["vqa"],
    feature: "visual_question_answering",
  },
  {
    id: "vision-answer-language",
    category: "vision",
    titleKey: "settings.vision.answerLanguage",
    pathKeys: ["settings.categories.vision", "settings.vision.title"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.vision-answer-language",
    keywords: ["vqa"],
    feature: "visual_question_answering",
  },
  {
    id: "vision-system-prompt",
    category: "vision",
    titleKey: "settings.vision.systemPrompt",
    pathKeys: ["settings.categories.vision", "settings.vision.title"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.vision-system-prompt",
    keywords: [],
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
    keywordsKey: "globalSearch.settingsKeywords.api-text-default",
    keywords: ["llm"],
  },
  {
    id: "api-translation-default",
    category: "api",
    apiTab: "models",
    titleKey: "settings.modelAssignments.translationDefault",
    pathKeys: ["settings.categories.api", "settings.modelAssignments.models"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.api-translation-default",
    keywords: [],
  },
  {
    id: "api-vision-default",
    category: "api",
    apiTab: "models",
    titleKey: "settings.modelAssignments.visionDefault",
    pathKeys: ["settings.categories.api", "settings.modelAssignments.models"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.api-vision-default",
    keywords: [],
  },
  {
    id: "api-task-translation",
    category: "api",
    apiTab: "models",
    titleKey: "settings.modelAssignments.translation",
    pathKeys: ["settings.categories.api", "settings.modelAssignments.models", "settings.modelAssignments.tasks"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.api-task-translation",
    keywords: [],
  },
  {
    id: "api-task-ocr-vision",
    category: "api",
    apiTab: "models",
    titleKey: "settings.modelAssignments.ocrVision",
    pathKeys: ["settings.categories.api", "settings.modelAssignments.models", "settings.modelAssignments.tasks"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.api-task-ocr-vision",
    keywords: ["ocr"],
    feature: "ocr",
  },
  {
    id: "api-task-ocr-translation",
    category: "api",
    apiTab: "models",
    titleKey: "settings.modelAssignments.ocrTranslation",
    pathKeys: ["settings.categories.api", "settings.modelAssignments.models", "settings.modelAssignments.tasks"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.api-task-ocr-translation",
    keywords: ["ocr"],
    feature: "ocr",
  },
  {
    id: "api-task-vision-qa",
    category: "api",
    apiTab: "models",
    titleKey: "settings.modelAssignments.visionQuestions",
    pathKeys: ["settings.categories.api", "settings.modelAssignments.models", "settings.modelAssignments.tasks"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.api-task-vision-qa",
    keywords: ["vqa"],
    feature: "visual_question_answering",
  },
  {
    id: "api-task-learning-ai",
    category: "api",
    apiTab: "models",
    titleKey: "settings.modelAssignments.learningAi",
    pathKeys: ["settings.categories.api", "settings.modelAssignments.models", "settings.modelAssignments.tasks"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.api-task-learning-ai",
    keywords: ["ai"],
    feature: "learning",
  },
  {
    id: "api-task-titles",
    category: "api",
    apiTab: "models",
    titleKey: "settings.modelAssignments.conversationTitles",
    pathKeys: ["settings.categories.api", "settings.modelAssignments.models", "settings.modelAssignments.tasks"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.api-task-titles",
    keywords: [],
  },
  {
    id: "api-local-gpu",
    category: "api",
    apiTab: "local",
    titleKey: "settings.localGpu.defaultDevice",
    pathKeys: ["settings.categories.api", "settings.recognition.localModels", "settings.localGpu.title"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.api-local-gpu",
    keywords: ["gpu", "vulkan", "cuda"],
  },
  {
    id: "api-local-dir",
    category: "api",
    apiTab: "local",
    titleKey: "settings.modelAssignments.globalModelDirectory",
    pathKeys: ["settings.categories.api", "settings.recognition.localModels"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.api-local-dir",
    keywords: [],
  },
  {
    id: "api-local-qwen",
    category: "api",
    apiTab: "local",
    titleKey: "settings.recognition.qwenModels",
    pathKeys: ["settings.categories.api", "settings.recognition.localModels"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.api-local-qwen",
    keywords: ["qwen", "asr"],
  },
  {
    id: "api-local-plamo",
    category: "api",
    apiTab: "local",
    titleKey: "settings.translation.localTranslation",
    pathKeys: ["settings.categories.api", "settings.recognition.localModels"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.api-local-plamo",
    keywords: ["plamo"],
  },
  {
    id: "api-local-gguf",
    category: "api",
    apiTab: "local",
    titleKey: "settings.localLlama.title",
    pathKeys: ["settings.categories.api", "settings.recognition.localModels"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.api-local-gguf",
    keywords: ["gguf", "llama", "mmproj"],
  },
  {
    id: "api-profiles",
    category: "api",
    apiTab: "profiles",
    titleKey: "settings.modelAssignments.profiles",
    pathKeys: ["settings.categories.api"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.api-profiles",
    keywords: ["api", "openai", "gemini", "deepseek"],
  },

  // System
  {
    id: "sys-language",
    category: "system",
    titleKey: "settings.system.language",
    pathKeys: ["settings.categories.system", "settings.system.general"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.sys-language",
    keywords: ["english", "日本語"],
  },
  {
    id: "sys-theme",
    category: "system",
    titleKey: "settings.system.theme",
    pathKeys: ["settings.categories.system", "settings.system.general"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.sys-theme",
    keywords: [],
  },
  {
    id: "sys-font",
    category: "system",
    titleKey: "settings.system.font",
    pathKeys: ["settings.categories.system", "settings.system.general"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.sys-font",
    keywords: [],
  },
  {
    id: "sys-time-format",
    category: "system",
    titleKey: "settings.system.timeFormat",
    pathKeys: ["settings.categories.system", "settings.system.general"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.sys-time-format",
    keywords: ["12h", "24h"],
  },
  {
    id: "sys-scale",
    category: "system",
    titleKey: "settings.system.interfaceScale",
    pathKeys: ["settings.categories.system", "settings.system.general"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.sys-scale",
    keywords: [],
  },
  {
    id: "sys-reduce-motion",
    category: "system",
    titleKey: "settings.system.reduceMotion",
    pathKeys: ["settings.categories.system", "settings.system.general"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.sys-reduce-motion",
    keywords: [],
  },
  {
    id: "sys-compact-lock",
    category: "system",
    titleKey: "settings.system.compactLockShortcut",
    pathKeys: ["settings.categories.system", "settings.system.general"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.sys-compact-lock",
    keywords: [],
  },
  {
    id: "sys-start-behavior",
    category: "system",
    titleKey: "settings.system.transcriptionStartBehavior",
    pathKeys: ["settings.categories.system", "settings.conversationTitles.title"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.sys-start-behavior",
    keywords: [],
  },
  {
    id: "sys-auto-title",
    category: "system",
    titleKey: "settings.conversationTitles.autoGenerate",
    pathKeys: ["settings.categories.system", "settings.conversationTitles.title"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.sys-auto-title",
    keywords: [],
  },
  {
    id: "sys-auto-summary",
    category: "system",
    titleKey: "settings.conversationTitles.autoGenerateSummary",
    pathKeys: ["settings.categories.system", "settings.conversationTitles.title"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.sys-auto-summary",
    keywords: [],
  },
  {
    id: "sys-include-player-names",
    category: "system",
    titleKey: "settings.conversationTitles.includePlayerNames",
    pathKeys: ["settings.categories.system", "settings.conversationTitles.title"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.sys-include-player-names",
    keywords: [],
  },
  {
    id: "sys-storage-quota",
    category: "system",
    titleKey: "settings.storage.quota",
    pathKeys: ["settings.categories.system", "settings.storage.title"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.sys-storage-quota",
    keywords: [],
  },
  {
    id: "sys-clear-history",
    category: "system",
    titleKey: "settings.storage.clearHistory",
    pathKeys: ["settings.categories.system", "settings.storage.title"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.sys-clear-history",
    keywords: [],
  },
  {
    id: "sys-autostart",
    category: "system",
    titleKey: "settings.system.launchAtStartup",
    pathKeys: ["settings.categories.system"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.sys-autostart",
    keywords: [],
  },
  {
    id: "sys-tray",
    category: "system",
    titleKey: "settings.system.minimizeToTray",
    pathKeys: ["settings.categories.system"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.sys-tray",
    keywords: [],
  },
  {
    id: "sys-admin",
    category: "system",
    titleKey: "settings.system.runAsAdministrator",
    pathKeys: ["settings.categories.system"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.sys-admin",
    keywords: [],
  },
  {
    id: "sys-downloads",
    category: "system",
    titleKey: "settings.downloads.source",
    pathKeys: ["settings.categories.system"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.sys-downloads",
    keywords: [],
  },
  {
    id: "sys-features",
    category: "system",
    titleKey: "settings.features.title",
    pathKeys: ["settings.categories.system"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.sys-features",
    keywords: [],
  },
  {
    id: "sys-onboarding",
    category: "system",
    titleKey: "settings.system.runOnboarding",
    pathKeys: ["settings.categories.system"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.sys-onboarding",
    keywords: [],
  },
  {
    id: "sys-debug-export",
    category: "system",
    titleKey: "settings.debug.export",
    pathKeys: ["settings.categories.system", "settings.debug.title"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.sys-debug-export",
    keywords: [],
  },

  // Capture / Audio
  {
    id: "audio-other-voice",
    category: "audio",
    titleKey: "settings.audio.otherVoice",
    pathKeys: ["settings.categories.audio"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.audio-other-voice",
    keywords: [],
  },
  {
    id: "audio-own-voice",
    category: "audio",
    titleKey: "settings.audio.ownVoice",
    pathKeys: ["settings.categories.audio"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.audio-own-voice",
    keywords: [],
  },
  {
    id: "audio-mic-threshold",
    category: "audio",
    titleKey: "settings.audio.triggerThreshold",
    pathKeys: ["settings.categories.audio", "settings.audio.ownVoice"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.audio-mic-threshold",
    keywords: [],
  },
  {
    id: "audio-network-capture",
    category: "audio",
    titleKey: "settings.capture.networkTitle",
    pathKeys: ["settings.categories.audio"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.audio-network-capture",
    keywords: ["vrchat"],
  },

  // Recognition
  {
    id: "rec-source",
    category: "recognition",
    titleKey: "settings.recognition.source",
    pathKeys: ["settings.categories.recognition"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.rec-source",
    keywords: ["asr", "qwen", "whisper", "fun-asr"],
  },
  {
    id: "rec-language",
    category: "recognition",
    titleKey: "settings.recognition.recognitionLanguage",
    pathKeys: ["settings.categories.recognition"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.rec-language",
    keywords: [],
  },
  {
    id: "rec-keep-loaded",
    category: "recognition",
    titleKey: "settings.recognition.qwenKeepLoaded",
    pathKeys: ["settings.categories.recognition"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.rec-keep-loaded",
    keywords: ["qwen"],
  },
  {
    id: "rec-context",
    category: "recognition",
    titleKey: "settings.recognition.context",
    pathKeys: ["settings.categories.recognition"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.rec-context",
    keywords: [],
  },

  // Translation
  {
    id: "trans-mode",
    category: "translation",
    titleKey: "settings.translation.mode",
    pathKeys: ["settings.categories.translation"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.trans-mode",
    keywords: ["plamo", "llm", "deepl"],
  },
  {
    id: "trans-target-other",
    category: "translation",
    titleKey: "settings.translation.targetLanguageForOtherParty",
    pathKeys: ["settings.categories.translation", "settings.translation.targetLanguageSettings"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.trans-target-other",
    keywords: [],
  },
  {
    id: "trans-target-self",
    category: "translation",
    titleKey: "settings.translation.targetLanguageForSelf",
    pathKeys: ["settings.categories.translation", "settings.translation.targetLanguageSettings"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.trans-target-self",
    keywords: ["chatbox"],
  },

  // VR Overlay
  {
    id: "vr-enable",
    category: "vr_overlay",
    titleKey: "settings.vrOverlay.enable",
    pathKeys: ["settings.categories.vrOverlay"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.vr-enable",
    keywords: ["vr", "overlay", "steamvr"],
    feature: "vr_overlay",
  },
  {
    id: "vr-headset",
    category: "vr_overlay",
    titleKey: "settings.vrOverlay.enableHeadset",
    pathKeys: ["settings.categories.vrOverlay"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.vr-headset",
    keywords: ["hmd"],
    feature: "vr_overlay",
  },
  {
    id: "vr-wrist",
    category: "vr_overlay",
    titleKey: "settings.vrOverlay.enableWrist",
    pathKeys: ["settings.categories.vrOverlay"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.vr-wrist",
    keywords: [],
    feature: "vr_overlay",
  },
  {
    id: "vr-display-seconds",
    category: "vr_overlay",
    titleKey: "settings.vrOverlay.displaySeconds",
    pathKeys: ["settings.categories.vrOverlay"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.vr-display-seconds",
    keywords: [],
    feature: "vr_overlay",
  },

  // Glossaries
  {
    id: "glossary-llm",
    category: "glossary",
    titleKey: "settings.glossary.llmEnabled",
    pathKeys: ["settings.categories.glossary"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.glossary-llm",
    keywords: ["llm"],
    feature: "glossary",
  },
  {
    id: "glossary-asr",
    category: "glossary",
    titleKey: "settings.glossary.asrEnabled",
    pathKeys: ["settings.categories.glossary"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.glossary-asr",
    keywords: ["asr"],
    feature: "glossary",
  },
  {
    id: "glossary-sub",
    category: "glossary",
    titleKey: "settings.glossary.addSubscription",
    pathKeys: ["settings.categories.glossary", "settings.glossary.sourcesTitle"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.glossary-sub",
    keywords: ["url"],
    feature: "glossary",
  },

  // Learning
  {
    id: "learning-selection-lookup",
    category: "learning",
    titleKey: "settings.dictionary.selectionLookup",
    pathKeys: ["settings.categories.learning", "settings.dictionary.title"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.learning-selection-lookup",
    keywords: ["yomitan"],
    feature: "learning",
  },
  {
    id: "learning-import-dict",
    category: "learning",
    titleKey: "settings.dictionary.importYomitan",
    pathKeys: ["settings.categories.learning", "settings.dictionary.title"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.learning-import-dict",
    keywords: ["yomitan", "zip"],
    feature: "learning",
  },

  // Connections
  {
    id: "conn-osc",
    category: "connections",
    titleKey: "settings.osc.enable",
    pathKeys: ["settings.categories.connections", "settings.osc.title"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.conn-osc",
    keywords: ["osc", "chatbox", "vrchat"],
  },
  {
    id: "conn-osc-mute",
    category: "connections",
    titleKey: "settings.osc.muteSync",
    pathKeys: ["settings.categories.connections", "settings.osc.title"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.conn-osc-mute",
    keywords: ["osc"],
  },
  {
    id: "conn-osc-inbound",
    category: "connections",
    titleKey: "settings.oscInbound.title",
    pathKeys: ["settings.categories.connections"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.conn-osc-inbound",
    keywords: ["osc"],
    feature: "osc_inbound",
  },
  {
    id: "conn-unitext",
    category: "connections",
    titleKey: "settings.unitext.enable",
    pathKeys: ["settings.categories.connections", "settings.unitext.title"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.conn-unitext",
    keywords: ["unitext"],
    feature: "unitext",
  },
  {
    id: "conn-anki",
    category: "connections",
    titleKey: "settings.anki.enable",
    pathKeys: ["settings.categories.connections", "settings.anki.title"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.conn-anki",
    keywords: ["anki", "ankiconnect"],
    feature: "anki",
  },
  {
    id: "conn-anki-deck",
    category: "connections",
    titleKey: "settings.anki.deck",
    pathKeys: ["settings.categories.connections", "settings.anki.title"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.conn-anki-deck",
    keywords: ["anki"],
    feature: "anki",
  },
  {
    id: "conn-vrcx",
    category: "connections",
    titleKey: "settings.vrcx.enabled",
    pathKeys: ["settings.categories.connections", "settings.vrcx.title"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.conn-vrcx",
    keywords: ["vrcx"],
    feature: "vrcx",
  },
  {
    id: "conn-mcp",
    category: "connections",
    titleKey: "settings.system.mcp.enabled",
    pathKeys: ["settings.categories.connections", "settings.system.mcp.title"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.conn-mcp",
    keywords: ["mcp", "stdio", "sse"],
    feature: "mcp",
  },
  {
    id: "conn-external-api",
    category: "connections",
    titleKey: "settings.system.externalApi.title",
    pathKeys: ["settings.categories.connections"],
    detail: true,
    keywordsKey: "globalSearch.settingsKeywords.conn-external-api",
    keywords: ["http", "api"],
    feature: "external_api",
  },
];

export const QUICK_ACTIONS: QuickActionItem[] = [
  {
    id: "newConversation",
    titleKey: "conversations.create",
    keywordsKey: "globalSearch.quickActionKeywords.newConversation",
    keywords: [],
  },
  {
    id: "toggleChatbox",
    titleKey: "navigation.chatbox",
    keywordsKey: "globalSearch.quickActionKeywords.toggleChatbox",
    keywords: ["chatbox", "osc"],
  },
  {
    id: "enterCompact",
    titleKey: "navigation.compact",
    keywordsKey: "globalSearch.quickActionKeywords.enterCompact",
    keywords: [],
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

function resolveLocalizedKeywords(keywordsKey: string | undefined, t: (key: string) => string): string[] {
  if (!keywordsKey) return [];
  const raw = t(keywordsKey);
  if (!raw || raw === keywordsKey) return [];
  const lowerKey = keywordsKey.toLocaleLowerCase();
  return raw
    .split(/[,，、]/)
    .map((token) => token.trim().toLocaleLowerCase())
    .filter((token) => token.length > 0 && token !== lowerKey);
}

function mergeKeywords(
  item: { keywords: string[]; keywordsKey?: string },
  t: (key: string) => string,
): string[] {
  const merged = new Set<string>();
  for (const kw of item.keywords) {
    const normalized = kw.trim().toLocaleLowerCase();
    if (normalized) merged.add(normalized);
  }
  for (const kw of resolveLocalizedKeywords(item.keywordsKey, t)) {
    merged.add(kw);
  }
  return [...merged];
}

function getIndexedTargets(t: (key: string) => string): IndexedSettingsTarget[] {
  let cached = indexedTargetsCache.get(t);
  if (!cached) {
    cached = SETTINGS_TARGETS.map((target) => {
      const title = t(target.titleKey).toLocaleLowerCase();
      const path = target.pathKeys.map((key) => t(key)).join(" ").toLocaleLowerCase();
      const desc = target.descriptionKey ? t(target.descriptionKey).toLocaleLowerCase() : "";
      const keywords = mergeKeywords(target, t);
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
    const keywords = mergeKeywords(item, t);
    return title.includes(needle)
      || keywords.some((kw) => kw.includes(needle));
  });
}
