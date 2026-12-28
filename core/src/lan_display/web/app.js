(() => {
  "use strict";

  const STORAGE_KEY = "vrcs.lanDisplay.prefs.v1";
  const COMPANION_HEADERS = {
    "Content-Type": "application/json",
    "X-VRCS-Companion": "1",
  };
  const KANJI_RE = /[\u3400-\u4DBF\u4E00-\u9FFF\uF900-\uFAFF々ヶヵ〆]/u;
  const JA_SCRIPT_RE = /[\u3041-\u3096\u309D-\u309E\u30A1-\u30FA\u30FD-\u30FE\u3400-\u4DBF\u4E00-\u9FFF\uF900-\uFAFF々ヶヵ〆]/u;

  const I18N = {
    "zh-CN": {
      connected: "实时同步中",
      connecting: "连接中…",
      disconnected: "已断开 · 重连中",
      authTitle: "VRCS 局域网副屏",
      authHint: "请输入桌面端「设置 → 连接 → 局域网副屏」显示的 6 位访问码，或直接扫描二维码连接。",
      authInvalid: "访问码无效或已过期，请核对后重试",
      authRateLimited: "尝试过于频繁，请稍候一分钟再试",
      emptyTitle: "等待字幕与翻译",
      emptyHint: "开始语音采集或收到对话后，识别结果与译文将实时同步至此副屏。",
      jumpLatest: "回到最新",
      chatboxPlaceholder: "点击输入并发送 VRChat Chatbox…",
      mutedBadge: "游戏内已静音",
      muteBlockedNotice: "当前 VRChat 处于静音状态，静音同步门控将暂缓发送 OSC 消息。",
      viewDrawerTitle: "副屏显示与排版",
      transDrawerTitle: "翻译与语言快捷控制",
      chatDrawerTitle: "发送 Chatbox / UniText",
      displayMode: "字幕主次排版",
      modeTransFirst: "译文主显",
      modeTransOnly: "仅看译文",
      modeOrigFirst: "原文主显",
      fontSize: "字号档位",
      scaleSm: "紧凑",
      scaleMd: "标准",
      scaleLg: "大字",
      scaleXl: "提词器",
      theme: "界面主题",
      themeDark: "深色",
      themeOled: "纯黑 OLED",
      themeLight: "浅色",
      keepAwake: "保持屏幕常亮",
      keepAwakeHint: "防止游玩途中手机自动锁屏息屏",
      showPartials: "显示实时识别与流式译文",
      rubyTitle: "日语假名注音",
      rubyScript: "注音样式",
      scriptHiragana: "平假名",
      scriptKatakana: "片假名",
      scriptRomaji: "罗马音",
      sourceFilter: "本机显示音源",
      srcSpeaker: "他人语音",
      srcMic: "我的麦克风",
      srcChatbox: "Chatbox",
      langAll: "全部译文",
      globalPreset: "全局默认",
      presetsTitle: "一键切换语言预设（即时生效）",
      savePresetPlaceholder: "输入名称另存为新预设…",
      savePresetBtn: "保存预设",
      translationMode: "翻译模式",
      tModeAuto: "自动实时",
      tModeManual: "手动点按",
      tModeOff: "关闭",
      speakerTargets: "他人语音 → 翻译目标语言",
      micTargets: "我的麦克风 → 翻译目标语言",
      addTarget: "+ 添加目标语言",
      removeTarget: "移除",
      defaultRoute: "跟随默认翻译模型",
      plamoLocal: "本地 PLaMo 离线翻译",
      oscQuickTitle: "OSC / UniText 自动输出",
      oscEnable: "自动发送麦克风字幕至 OSC",
      oscPreserveOrig: "OSC 发送保留原文（双语）",
      unitextEnable: "启用 Avatar UniText 输出",
      applySettings: "保存并应用翻译设置",
      applying: "应用中…",
      savedToast: "设置已同步生效",
      translateBtn: "翻译",
      translating: "翻译中…",
      transFailed: "翻译失败",
      retryBtn: "重试",
      sendModeBilingual: "双语",
      sendModeTrans: "仅译文",
      sendModeOrig: "仅原文",
      chatInputPlaceholder: "输入要发送的内容（支持手机键盘语音听写）…",
      chatTransPlaceholder: "译文预览（可点击上方预览生成或手动微调）…",
      previewTransBtn: "生成译文预览",
      autoSendBtn: "直接翻译并发送",
      sendNowBtn: "立即发送",
      clearUnitextBtn: "清空 UniText",
      sentToast: "已发送至 VRChat",
      recentSent: "本次会话快捷重发",
      me: "我",
      speakerFallback: "说话人",
      uiLang: "界面语言",
    },
    "zh-Hant": {
      connected: "即時同步中",
      connecting: "連線中…",
      disconnected: "已中斷 · 重連中",
      authTitle: "VRCS 區域網路副螢幕",
      authHint: "請輸入桌面端「設定 → 連線 → 區域網路副螢幕」顯示的 6 位數存取碼，或直接掃描 QR Code。",
      authInvalid: "存取碼無效或已過期，請確認後重試",
      authRateLimited: "嘗試過於頻繁，請稍候一分鐘再試",
      emptyTitle: "等待字幕與翻譯",
      emptyHint: "開始語音擷取或收到對話後，辨識結果與譯文將即時同步至此副螢幕。",
      jumpLatest: "回到最新",
      chatboxPlaceholder: "點擊輸入並傳送 VRChat Chatbox…",
      mutedBadge: "遊戲內已靜音",
      muteBlockedNotice: "目前 VRChat 處於靜音狀態，靜音同步門控將暫緩傳送 OSC 訊息。",
      viewDrawerTitle: "副螢幕顯示與排版",
      transDrawerTitle: "翻譯與語言快捷控制",
      chatDrawerTitle: "傳送 Chatbox / UniText",
      displayMode: "字幕主次排版",
      modeTransFirst: "譯文主顯",
      modeTransOnly: "僅看譯文",
      modeOrigFirst: "原文主顯",
      fontSize: "字級大小",
      scaleSm: "緊湊",
      scaleMd: "標準",
      scaleLg: "大字",
      scaleXl: "提詞器",
      theme: "介面主題",
      themeDark: "深色",
      themeOled: "純黑 OLED",
      themeLight: "淺色",
      keepAwake: "保持螢幕常亮",
      keepAwakeHint: "防止遊玩途中手機自動鎖定螢幕",
      showPartials: "顯示即時辨識與串流譯文",
      rubyTitle: "日語假名注音",
      rubyScript: "注音樣式",
      scriptHiragana: "平假名",
      scriptKatakana: "片假名",
      scriptRomaji: "羅馬音",
      sourceFilter: "本機顯示音源",
      srcSpeaker: "他人語音",
      srcMic: "我的麥克風",
      srcChatbox: "Chatbox",
      langAll: "全部譯文",
      globalPreset: "全域預設",
      presetsTitle: "一鍵切換語言預設（即時生效）",
      savePresetPlaceholder: "輸入名稱另存為新預設…",
      savePresetBtn: "儲存預設",
      translationMode: "翻譯模式",
      tModeAuto: "自動即時",
      tModeManual: "手動點按",
      tModeOff: "關閉",
      speakerTargets: "他人語音 → 翻譯目標語言",
      micTargets: "我的麥克風 → 翻譯目標語言",
      addTarget: "+ 新增目標語言",
      removeTarget: "移除",
      defaultRoute: "跟隨預設翻譯模型",
      plamoLocal: "本機 PLaMo 離線翻譯",
      oscQuickTitle: "OSC / UniText 自動輸出",
      oscEnable: "自動傳送麥克風字幕至 OSC",
      oscPreserveOrig: "OSC 傳送保留原文（雙語）",
      unitextEnable: "啟用 Avatar UniText 輸出",
      applySettings: "儲存並套用翻譯設定",
      applying: "套用中…",
      savedToast: "設定已同步生效",
      translateBtn: "翻譯",
      translating: "翻譯中…",
      transFailed: "翻譯失敗",
      retryBtn: "重試",
      sendModeBilingual: "雙語",
      sendModeTrans: "僅譯文",
      sendModeOrig: "僅原文",
      chatInputPlaceholder: "輸入要傳送的內容…",
      chatTransPlaceholder: "譯文預覽（可點擊上方預覽產生或手動微調）…",
      previewTransBtn: "產生譯文預覽",
      autoSendBtn: "直接翻譯並傳送",
      sendNowBtn: "立即傳送",
      clearUnitextBtn: "清空 UniText",
      sentToast: "已傳送至 VRChat",
      recentSent: "本次會話快捷重發",
      me: "我",
      speakerFallback: "說話者",
      uiLang: "介面語言",
    },
    "ja-JP": {
      connected: "リアルタイム同期中",
      connecting: "接続中…",
      disconnected: "切断 · 再接続中",
      authTitle: "VRCS LAN サブ画面",
      authHint: "デスクトップ版「設定 → 接続 → LAN サブ画面」の6桁アクセスコードを入力するか、QRコードを読み取ってください。",
      authInvalid: "アクセスコードが無効または期限切れです",
      authRateLimited: "試行回数が多すぎます。しばらくしてから再試行してください",
      emptyTitle: "字幕と翻訳を待機中",
      emptyHint: "音声キャプチャを開始すると、認識結果と翻訳がリアルタイムに表示されます。",
      jumpLatest: "最新へ移動",
      chatboxPlaceholder: "タップして VRChat Chatbox に送信…",
      mutedBadge: "VRChat ミュート中",
      muteBlockedNotice: "現在 VRChat がミュート中のため、ミュート同期により OSC 送信がブロックされます。",
      viewDrawerTitle: "サブ画面の表示設定",
      transDrawerTitle: "翻訳・言語クイック設定",
      chatDrawerTitle: "Chatbox / UniText 送信",
      displayMode: "表示レイアウト",
      modeTransFirst: "翻訳メイン",
      modeTransOnly: "翻訳のみ",
      modeOrigFirst: "原文メイン",
      fontSize: "文字サイズ",
      scaleSm: "小",
      scaleMd: "標準",
      scaleLg: "大",
      scaleXl: "特大",
      theme: "テーマ",
      themeDark: "ダーク",
      themeOled: "漆黒 OLED",
      themeLight: "ライト",
      keepAwake: "画面を常時オン",
      keepAwakeHint: "プレイ中の画面スリープを防止します",
      showPartials: "途中認識とストリーミング翻訳を表示",
      rubyTitle: "日本語ルビ（ふりがな）",
      rubyScript: "ルビ表記",
      scriptHiragana: "ひらがな",
      scriptKatakana: "カタカナ",
      scriptRomaji: "ローマ字",
      sourceFilter: "表示する音声ソース",
      srcSpeaker: "相手の音声",
      srcMic: "自分のマイク",
      srcChatbox: "Chatbox",
      langAll: "すべて",
      globalPreset: "全体設定",
      presetsTitle: "言語プリセット切替（即時反映）",
      savePresetPlaceholder: "新規プリセット名…",
      savePresetBtn: "保存",
      translationMode: "翻訳モード",
      tModeAuto: "自動",
      tModeManual: "手動タップ",
      tModeOff: "オフ",
      speakerTargets: "相手の音声 → 翻訳先言語",
      micTargets: "自分のマイク → 翻訳先言語",
      addTarget: "+ 翻訳先を追加",
      removeTarget: "削除",
      defaultRoute: "既定の翻訳モデルを使用",
      plamoLocal: "ローカル PLaMo 翻訳",
      oscQuickTitle: "OSC / UniText 自動出力",
      oscEnable: "マイク字幕を OSC に自動送信",
      oscPreserveOrig: "原文も一緒に送信（二ヶ国語）",
      unitextEnable: "Avatar UniText 出力を有効化",
      applySettings: "翻訳設定を保存して適用",
      applying: "適用中…",
      savedToast: "設定を反映しました",
      translateBtn: "翻訳",
      translating: "翻訳中…",
      transFailed: "翻訳失敗",
      retryBtn: "再試行",
      sendModeBilingual: "二ヶ国語",
      sendModeTrans: "翻訳のみ",
      sendModeOrig: "原文のみ",
      chatInputPlaceholder: "送信するテキストを入力…",
      chatTransPlaceholder: "翻訳プレビュー（手動で編集も可能）…",
      previewTransBtn: "翻訳プレビュー",
      autoSendBtn: "翻訳して送信",
      sendNowBtn: "送信",
      clearUnitextBtn: "UniText 消去",
      sentToast: "VRChat に送信しました",
      recentSent: "最近の送信履歴",
      me: "自分",
      speakerFallback: "話者",
      uiLang: "表示言語",
    },
    "en-US": {
      connected: "Live",
      connecting: "Connecting…",
      disconnected: "Reconnecting…",
      authTitle: "VRCS LAN Companion",
      authHint: "Enter the 6-digit access code shown in VRCS Desktop (Settings → Connections → LAN Secondary Screen) or scan the QR code.",
      authInvalid: "Invalid or expired access code",
      authRateLimited: "Too many attempts; please wait a minute",
      emptyTitle: "Waiting for Subtitles",
      emptyHint: "Start audio capture in VRCS to view live speech transcripts and translations here.",
      jumpLatest: "Latest",
      chatboxPlaceholder: "Type a message for VRChat Chatbox…",
      mutedBadge: "VRChat Muted",
      muteBlockedNotice: "VRChat is currently muted; mute-sync gating will block OSC Chatbox delivery.",
      viewDrawerTitle: "Display & Appearance",
      transDrawerTitle: "Translation & Language",
      chatDrawerTitle: "Send Chatbox / UniText",
      displayMode: "Caption Layout",
      modeTransFirst: "Translation First",
      modeTransOnly: "Translation Only",
      modeOrigFirst: "Original First",
      fontSize: "Font Scale",
      scaleSm: "Compact",
      scaleMd: "Standard",
      scaleLg: "Large",
      scaleXl: "Teleprompter",
      theme: "Theme",
      themeDark: "Dark",
      themeOled: "Pure OLED",
      themeLight: "Light",
      keepAwake: "Keep Screen Awake",
      keepAwakeHint: "Prevent mobile screen sleep while playing",
      showPartials: "Show live speech & streaming partials",
      rubyTitle: "Japanese Furigana (Ruby)",
      rubyScript: "Phonetic Script",
      scriptHiragana: "Hiragana",
      scriptKatakana: "Katakana",
      scriptRomaji: "Romaji",
      sourceFilter: "Visible Sources",
      srcSpeaker: "Others",
      srcMic: "My Mic",
      srcChatbox: "Chatbox",
      langAll: "All Languages",
      globalPreset: "Global Default",
      presetsTitle: "Quick Language Presets",
      savePresetPlaceholder: "New preset name…",
      savePresetBtn: "Save Preset",
      translationMode: "Translation Mode",
      tModeAuto: "Automatic",
      tModeManual: "Tap to Translate",
      tModeOff: "Off",
      speakerTargets: "Others → Target Languages",
      micTargets: "My Mic → Target Languages",
      addTarget: "+ Add Target Language",
      removeTarget: "Remove",
      defaultRoute: "Follow Default Model",
      plamoLocal: "Local PLaMo Offline",
      oscQuickTitle: "OSC / UniText Output",
      oscEnable: "Auto-send mic captions to OSC",
      oscPreserveOrig: "Include original text (Bilingual)",
      unitextEnable: "Enable Avatar UniText output",
      applySettings: "Save & Apply Settings",
      applying: "Applying…",
      savedToast: "Settings applied",
      translateBtn: "Translate",
      translating: "Translating…",
      transFailed: "Translation failed",
      retryBtn: "Retry",
      sendModeBilingual: "Bilingual",
      sendModeTrans: "Translation",
      sendModeOrig: "Original",
      chatInputPlaceholder: "Enter message to send…",
      chatTransPlaceholder: "Translation preview (editable)…",
      previewTransBtn: "Preview Translation",
      autoSendBtn: "Translate & Send",
      sendNowBtn: "Send",
      clearUnitextBtn: "Clear UniText",
      sentToast: "Sent to VRChat",
      recentSent: "Recent Messages",
      me: "Me",
      speakerFallback: "Speaker",
      uiLang: "UI Language",
    },
  };

  const LANG_NAMES = {
    "zh-Hans": "简体中文",
    "zh-Hant": "繁體中文",
    "en": "English",
    "ja": "日本語",
    "ko": "한국어",
    "ru": "Русский",
    "fr": "Français",
    "de": "Deutsch",
    "es": "Español",
    "pt-BR": "Português (BR)",
    "it": "Italiano",
    "th": "ไทย",
    "vi": " Tiếng Việt",
    "id": "Bahasa Indonesia",
  };

  const ICONS = {
    speaker: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polygon points="11 5 6 9 2 9 2 15 6 15 11 19 11 5"/><path d="M15.54 8.46a5 5 0 0 1 0 7.07"/><path d="M19.07 4.93a10 10 0 0 1 0 14.14"/></svg>',
    mic: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 2a3 3 0 0 0-3 3v7a3 3 0 0 0 6 0V5a3 3 0 0 0-3-3Z"/><path d="M19 10v2a7 7 0 0 1-14 0v-2"/><line x1="12" x2="12" y1="19" y2="22"/></svg>',
    chatbox: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2z"/></svg>',
    globe: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><path d="M12 2a14.5 14.5 0 0 0 0 20 14.5 14.5 0 0 0 0-20"/><path d="M2 12h20"/></svg>',
    languages: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m5 8 6 6"/><path d="m4 14 6-6 2-3"/><path d="M2 5h12"/><path d="M7 2h1"/><path d="m22 22-5-10-5 10"/><path d="M14 18h6"/></svg>',
    sliders: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><line x1="4" x2="4" y1="21" y2="14"/><line x1="4" x2="4" y1="10" y2="3"/><line x1="12" x2="12" y1="21" y2="12"/><line x1="12" x2="12" y1="8" y2="3"/><line x1="20" x2="20" y1="21" y2="16"/><line x1="20" x2="20" y1="12" y2="3"/><line x1="2" x2="6" y1="14" y2="14"/><line x1="10" x2="14" y1="8" y2="8"/><line x1="18" x2="22" y1="16" y2="16"/></svg>',
    sun: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="4"/><path d="M12 2v2"/><path d="M12 20v2"/><path d="m4.93 4.93 1.41 1.41"/><path d="m17.66 17.66 1.41 1.41"/><path d="M2 12h2"/><path d="M20 12h2"/><path d="m6.34 17.66-1.41 1.41"/><path d="m19.07 4.93-1.41 1.41"/></svg>',
    send: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m22 2-7 20-4-9-9-4Z"/><path d="M22 2 11 13"/></svg>',
    down: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 5v14"/><path d="m19 12-7 7-7-7"/></svg>',
    close: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M18 6 6 18"/><path d="m6 6 12 12"/></svg>',
  };

  function detectDefaultLocale() {
    const nav = (navigator.language || "zh-CN").toLowerCase();
    if (nav.startsWith("ja")) return "ja-JP";
    if (nav.includes("hant") || nav.includes("tw") || nav.includes("hk")) return "zh-Hant";
    if (nav.startsWith("zh")) return "zh-CN";
    return "en-US";
  }

  function loadPrefs() {
    try {
      const parsed = JSON.parse(localStorage.getItem(STORAGE_KEY) || "{}");
      return {
        locale: I18N[parsed.locale] ? parsed.locale : detectDefaultLocale(),
        theme: ["dark", "oled", "light"].includes(parsed.theme) ? parsed.theme : "dark",
        scale: ["sm", "md", "lg", "xl"].includes(parsed.scale) ? parsed.scale : "md",
        displayMode: ["translation_first", "translation_only", "original_first"].includes(parsed.displayMode)
          ? parsed.displayMode
          : "translation_first",
        showPartials: parsed.showPartials !== false,
        rubyEnabled: typeof parsed.rubyEnabled === "boolean" ? parsed.rubyEnabled : null,
        rubyScript: ["hiragana", "katakana", "romaji_hepburn"].includes(parsed.rubyScript)
          ? parsed.rubyScript
          : null,
        targetFilter: typeof parsed.targetFilter === "string" ? parsed.targetFilter : "all",
        showSpeaker: parsed.showSpeaker !== false,
        showMic: parsed.showMic !== false,
        showChatbox: parsed.showChatbox !== false,
      };
    } catch {
      return {
        locale: detectDefaultLocale(),
        theme: "dark",
        scale: "md",
        displayMode: "translation_first",
        showPartials: true,
        rubyEnabled: null,
        rubyScript: null,
        targetFilter: "all",
        showSpeaker: true,
        showMic: true,
        showChatbox: true,
      };
    }
  }

  const prefs = loadPrefs();
  function savePrefs() {
    try { localStorage.setItem(STORAGE_KEY, JSON.stringify(prefs)); } catch { /* ignore */ }
  }
  function t(key) {
    return (I18N[prefs.locale] && I18N[prefs.locale][key]) || I18N["en-US"][key] || key;
  }
  function langLabel(code) {
    return LANG_NAMES[code] || code;
  }

  // Application State
  const state = {
    authChecked: false,
    requireAuth: true,
    authenticated: false,
    pinInput: "",
    pinError: "",
    pinBusy: false,
    connection: "connecting", // connecting | connected | disconnected
    conversationId: null,
    subtitles: [],
    partials: new Map(), // key -> { utterance_id, source, text, language, translation?, target_language?, speaker? }
    translationPartials: new Map(), // subtitle_id -> Map<target_language, text>
    translatingIds: new Set(),
    failedTranslations: new Map(), // subtitle_id -> Set<target_language>
    hostConfig: {
      show_partials: true,
      show_translation_partials: true,
      include_speaker: true,
      include_microphone: true,
      include_chatbox: true,
      effective_permissions: {
        allow_chatbox_send: false,
        allow_translation_control: false,
      },
    },
    ruby: {
      enabled: false,
      surface_enabled: true,
      dictionary_ready: false,
      font_scale: 0.55,
      script: "hiragana",
    },
    chatboxState: null,
    translationState: null,
    activeDrawer: null, // "view" | "translation" | "chatbox" | null
    pinnedBottom: true,
    unreadCount: 0,
    keepAwake: false,
    toast: "",
    chatDraft: {
      original: "",
      translation: "",
      translationOrigin: null,
      targetLanguage: "",
      sendMode: "bilingual",
      outputTarget: "both",
      preview: null,
      busy: false,
      error: "",
      recent: [],
    },
    transDraft: null,
    transBusy: false,
    transError: "",
  };

  // Ruby LRU Cache & Batch Queue
  const rubyCache = new Map(); // `${script}:${text}` -> runs | null
  const rubyPending = new Set();
  let rubyTimer = null;

  function effectiveRubyEnabled() {
    if (!state.ruby.dictionary_ready) return false;
    if (prefs.rubyEnabled !== null) return prefs.rubyEnabled;
    return Boolean(state.ruby.enabled && state.ruby.surface_enabled);
  }
  function effectiveRubyScript() {
    return prefs.rubyScript || state.ruby.script || "hiragana";
  }

  function needsJapaneseRuby(text, script) {
    if (!text || text.length > 1800) return false;
    return script === "romaji_hepburn" ? JA_SCRIPT_RE.test(text) : KANJI_RE.test(text);
  }

  function requestRubyForText(text) {
    if (!effectiveRubyEnabled()) return null;
    const script = effectiveRubyScript();
    if (!needsJapaneseRuby(text, script)) return null;
    const key = `${script}:${text}`;
    if (rubyCache.has(key)) return rubyCache.get(key);
    if (!rubyPending.has(key)) {
      rubyPending.add(key);
      scheduleRubyFlush();
    }
    return undefined;
  }

  function scheduleRubyFlush() {
    if (rubyTimer !== null) return;
    rubyTimer = window.setTimeout(async () => {
      rubyTimer = null;
      if (!rubyPending.size || !effectiveRubyEnabled()) {
        rubyPending.clear();
        return;
      }
      const script = effectiveRubyScript();
      const batchKeys = Array.from(rubyPending).slice(0, 24);
      batchKeys.forEach((k) => rubyPending.delete(k));
      const items = batchKeys.map((k) => ({
        text: k.slice(script.length + 1),
        script_override: script,
      }));
      try {
        const res = await apiFetch("/api/v1/ruby", {
          method: "POST",
          body: JSON.stringify({ items }),
        });
        if (res.ok) {
          const data = await res.json();
          if (Array.isArray(data.results)) {
            data.results.forEach((ann, idx) => {
              const cacheKey = batchKeys[idx];
              if (rubyCache.size > 300) {
                const oldest = rubyCache.keys().next().value;
                rubyCache.delete(oldest);
              }
              rubyCache.set(cacheKey, ann && ann.has_ruby ? ann.runs : null);
            });
            renderStageOnly();
          }
        }
      } catch { /* ignore transient */ }
      if (rubyPending.size > 0) scheduleRubyFlush();
    }, 90);
  }

  function escapeHtml(str) {
    return String(str || "")
      .replace(/&/g, "&amp;")
      .replace(/</g, "&lt;")
      .replace(/>/g, "&gt;")
      .replace(/"/g, "&quot;");
  }

  function renderTextWithOptionalRuby(text) {
    const runs = requestRubyForText(text);
    if (!Array.isArray(runs) || !runs.length) {
      return { html: escapeHtml(text), hasRuby: false };
    }
    const html = runs
      .map((run) => (run.k === "ruby"
        ? `<ruby class="vrcs-ruby">${escapeHtml(run.b)}<rt aria-hidden="true">${escapeHtml(run.r)}</rt></ruby>`
        : escapeHtml(run.t)))
      .join("");
    return { html, hasRuby: true };
  }

  // Wake Lock + Silent Canvas Video Fallback for HTTP LAN contexts
  let wakeLockSentinel = null;
  let fallbackVideo = null;

  async function setKeepAwake(enable) {
    if (!enable) {
      state.keepAwake = false;
      if (wakeLockSentinel) {
        try { await wakeLockSentinel.release(); } catch { /* ignore */ }
        wakeLockSentinel = null;
      }
      if (fallbackVideo) {
        try { fallbackVideo.pause(); } catch { /* ignore */ }
      }
      renderApp();
      return;
    }
    if (navigator.wakeLock && typeof navigator.wakeLock.request === "function") {
      try {
        wakeLockSentinel = await navigator.wakeLock.request("screen");
        wakeLockSentinel.addEventListener("release", () => {
          wakeLockSentinel = null;
        });
        state.keepAwake = true;
        renderApp();
        return;
      } catch { /* fall through to canvas stream fallback on plain HTTP */ }
    }
    try {
      if (!fallbackVideo) {
        const canvas = document.createElement("canvas");
        canvas.width = 2;
        canvas.height = 2;
        const ctx = canvas.getContext("2d");
        if (ctx) ctx.fillRect(0, 0, 2, 2);
        const video = document.createElement("video");
        video.muted = true;
        video.loop = true;
        video.playsInline = true;
        video.setAttribute("playsinline", "");
        video.style.position = "fixed";
        video.style.width = "1px";
        video.style.height = "1px";
        video.style.opacity = "0.01";
        video.style.pointerEvents = "none";
        if (typeof canvas.captureStream === "function") {
          video.srcObject = canvas.captureStream(1);
        }
        document.body.appendChild(video);
        fallbackVideo = video;
      }
      await fallbackVideo.play();
      state.keepAwake = true;
    } catch {
      state.keepAwake = false;
    }
    renderApp();
  }

  function applyThemeAndScale() {
    const root = document.documentElement;
    root.setAttribute("data-theme", prefs.theme);
    root.setAttribute("data-scale", prefs.scale);
    root.setAttribute("lang", prefs.locale);
    root.style.setProperty("--vrcs-ruby-scale", String(state.ruby.font_scale || 0.55));
    const metaTheme = document.getElementById("meta-theme-color");
    if (metaTheme) {
      metaTheme.setAttribute(
        "content",
        prefs.theme === "light" ? "#f5f8fb" : prefs.theme === "oled" ? "#000000" : "#282c33",
      );
    }
  }

  function showToast(msg) {
    state.toast = msg;
    renderToastOnly();
    window.setTimeout(() => {
      if (state.toast === msg) {
        state.toast = "";
        renderToastOnly();
      }
    }, 2200);
  }

  async function apiFetch(path, options = {}) {
    const headers = Object.assign({}, options.headers || {});
    if (options.method && options.method !== "GET" && options.method !== "HEAD") {
      Object.assign(headers, COMPANION_HEADERS);
    }
    return fetch(path, Object.assign({}, options, {
      headers,
      credentials: "same-origin",
    }));
  }

  // Extract QR `#key=...` from URL Fragment immediately and scrub URL bar
  function consumeHashQrKey() {
    const hash = window.location.hash || "";
    if (!hash.startsWith("#")) return null;
    const params = new URLSearchParams(hash.slice(1));
    const key = params.get("key");
    if (key) {
      history.replaceState(null, "", window.location.pathname + window.location.search);
    }
    return key;
  }

  let ws = null;
  let wsReconnectTimer = null;
  let wsBackoffMs = 800;

  async function boot() {
    applyThemeAndScale();
    const qrKey = consumeHashQrKey();
    if (qrKey) {
      try {
        await apiFetch("/api/v1/session", {
          method: "POST",
          body: JSON.stringify({ key: qrKey }),
        });
      } catch { /* check auth status next */ }
    }
    await checkAuthAndLoad();
  }

  async function checkAuthAndLoad() {
    try {
      const res = await apiFetch("/api/v1/auth/status");
      if (!res.ok) throw new Error("status_failed");
      const data = await res.json();
      state.authChecked = true;
      state.requireAuth = Boolean(data.require_auth);
      state.authenticated = Boolean(data.authenticated);
      if (state.authenticated) {
        await loadBootstrap();
        connectWebSocket();
      } else {
        disconnectWebSocket();
        renderApp();
      }
    } catch {
      state.authChecked = true;
      state.connection = "disconnected";
      renderApp();
      scheduleWsReconnect();
    }
  }

  async function submitPin() {
    if (state.pinBusy || state.pinInput.length !== 6) return;
    state.pinBusy = true;
    state.pinError = "";
    renderApp();
    try {
      const res = await apiFetch("/api/v1/session", {
        method: "POST",
        body: JSON.stringify({ pin: state.pinInput }),
      });
      if (res.ok) {
        state.pinInput = "";
        state.authenticated = true;
        state.pinBusy = false;
        await loadBootstrap();
        connectWebSocket();
        return;
      }
      state.pinInput = "";
      state.pinError = res.status === 429 ? t("authRateLimited") : t("authInvalid");
    } catch {
      state.pinError = t("disconnected");
    }
    state.pinBusy = false;
    renderApp();
  }

  function applyControlSnapshot(data) {
    if (data.host_config) state.hostConfig = data.host_config;
    if (data.ruby) {
      state.ruby = data.ruby;
      document.documentElement.style.setProperty("--vrcs-ruby-scale", String(state.ruby.font_scale || 0.55));
    }
    if (data.chatbox_state) {
      state.chatboxState = data.chatbox_state;
      const p = data.chatbox_state.preferences;
      if (p && !state.chatDraft.original) {
        state.chatDraft.sendMode = p.send_mode || "bilingual";
        state.chatDraft.outputTarget = p.output_target || "both";
        state.chatDraft.targetLanguage = p.follow_translation_settings
          ? ((data.translation_state && data.translation_state.microphone_targets && data.translation_state.microphone_targets[0] && data.translation_state.microphone_targets[0].target_language) || p.target_language || "en")
          : (p.target_language || "en");
      }
    }
    if (data.translation_state) {
      state.translationState = data.translation_state;
    }
    const perms = state.hostConfig.effective_permissions || {};
    if (state.activeDrawer === "chatbox" && !perms.allow_chatbox_send) state.activeDrawer = null;
    if (state.activeDrawer === "translation" && !perms.allow_translation_control) state.activeDrawer = null;
  }

  async function loadBootstrap() {
    const res = await apiFetch("/api/v1/bootstrap");
    if (res.status === 401) {
      state.authenticated = false;
      disconnectWebSocket();
      renderApp();
      return;
    }
    if (!res.ok) throw new Error("bootstrap_failed");
    const data = await res.json();
    state.conversationId = data.conversation_id || null;
    state.subtitles = Array.isArray(data.subtitles) ? data.subtitles : [];
    state.partials.clear();
    state.translationPartials.clear();
    state.translatingIds.clear();
    state.failedTranslations.clear();
    applyControlSnapshot(data);
    renderApp();
    scrollToBottom(true);
  }

  function disconnectWebSocket() {
    if (wsReconnectTimer !== null) {
      window.clearTimeout(wsReconnectTimer);
      wsReconnectTimer = null;
    }
    if (ws) {
      ws.onclose = null;
      try { ws.close(); } catch { /* ignore */ }
      ws = null;
    }
  }

  function scheduleWsReconnect() {
    if (wsReconnectTimer !== null) return;
    const delay = wsBackoffMs + Math.floor(Math.random() * 200);
    wsBackoffMs = Math.min(wsBackoffMs * 1.8, 6000);
    wsReconnectTimer = window.setTimeout(() => {
      wsReconnectTimer = null;
      if (!state.authenticated && state.requireAuth) {
        void checkAuthAndLoad();
      } else {
        connectWebSocket(true);
      }
    }, delay);
  }

  function connectWebSocket(isReconnect = false) {
    disconnectWebSocket();
    state.connection = "connecting";
    renderTopbarOnly();
    const proto = window.location.protocol === "https:" ? "wss:" : "ws:";
    const socket = new WebSocket(`${proto}//${window.location.host}/api/v1/ws`);
    ws = socket;

    socket.onopen = () => {
      wsBackoffMs = 800;
      state.connection = "connected";
      renderTopbarOnly();
      if (isReconnect) {
        void loadBootstrap().catch(() => undefined);
      }
    };

    socket.onmessage = (ev) => {
      try {
        const msg = JSON.parse(ev.data);
        handleWsMessage(msg);
      } catch { /* ignore malformed */ }
    };

    socket.onclose = () => {
      if (ws !== socket) return;
      ws = null;
      state.connection = "disconnected";
      renderTopbarOnly();
      scheduleWsReconnect();
    };
  }

  function handleWsMessage(msg) {
    switch (msg.type) {
      case "connected":
        if (msg.host_config) state.hostConfig = msg.host_config;
        renderApp();
        break;
      case "auth_revoked":
        state.authenticated = false;
        disconnectWebSocket();
        void checkAuthAndLoad();
        break;
      case "resync_required":
      case "conversation_switched":
        void loadBootstrap().catch(() => undefined);
        break;
      case "vrchat_mute_status":
        if (state.chatboxState) {
          state.chatboxState.vrchat_mute_status = msg.status;
          renderBottomBarOnly();
          if (state.activeDrawer === "chatbox") renderDrawerOnly();
        }
        break;
      case "translation_state_updated":
        applyControlSnapshot(msg);
        renderApp();
        break;
      case "speaker_updated":
        if (msg.speaker && msg.speaker.id) {
          state.subtitles.forEach((s) => {
            if (s.speaker && s.speaker.id === msg.speaker.id) s.speaker = msg.speaker;
          });
          state.partials.forEach((p) => {
            if (p.speaker && p.speaker.id === msg.speaker.id) p.speaker = msg.speaker;
          });
          renderStageOnly();
        }
        break;
      case "partial":
        state.partials.set(`${msg.source}:${msg.utterance_id}`, {
          utterance_id: msg.utterance_id,
          source: msg.source || "speaker",
          text: msg.text || "",
          language: msg.language || null,
          speaker: msg.speaker || null,
        });
        onStageContentUpdated(false);
        break;
      case "live_translation_updated": {
        const uid = msg.source_utterance_id || msg.utterance_id;
        const previewOrig = (msg.conversation_preview && msg.conversation_preview.text)
          || msg.completed_original
          || msg.text
          || "";
        const previewTrans = (msg.conversation_preview && msg.conversation_preview.translation)
          || msg.translation
          || "";
        state.partials.set(`${msg.source || "speaker"}:${uid}`, {
          utterance_id: uid,
          source: msg.source || "speaker",
          text: previewOrig,
          translation: previewTrans,
          target_language: msg.target_language || "",
          speaker: msg.speaker || null,
        });
        onStageContentUpdated(false);
        break;
      }
      case "recognition_cancelled":
      case "failed":
        if (msg.utterance_id) {
          state.partials.delete(`${msg.source || "speaker"}:${msg.utterance_id}`);
          renderStageOnly();
        }
        break;
      case "recognition_reset":
        for (const key of Array.from(state.partials.keys())) {
          if (!msg.source || key.startsWith(`${msg.source}:`)) state.partials.delete(key);
        }
        renderStageOnly();
        break;
      case "subtitle": {
        const sub = msg.subtitle;
        if (!sub) break;
        if (msg.utterance_id) {
          state.partials.delete(`${sub.source || "speaker"}:${msg.utterance_id}`);
        } else {
          for (const [k, p] of Array.from(state.partials.entries())) {
            if (p.source === sub.source) state.partials.delete(k);
          }
        }
        const existingIdx = sub.id != null ? state.subtitles.findIndex((x) => x.id === sub.id) : -1;
        if (existingIdx >= 0) {
          state.subtitles[existingIdx] = sub;
        } else {
          state.subtitles.push(sub);
          const maxKeep = 500;
          if (state.subtitles.length > maxKeep) {
            state.subtitles.splice(0, state.subtitles.length - maxKeep);
          }
        }
        onStageContentUpdated(true);
        break;
      }
      case "translation_started":
        if (msg.subtitle_id != null) {
          state.translatingIds.add(msg.subtitle_id);
          const failedSet = state.failedTranslations.get(msg.subtitle_id);
          if (failedSet) failedSet.delete(msg.target_language);
          renderStageOnly();
        }
        break;
      case "translation_partial":
        if (msg.subtitle_id != null) {
          let map = state.translationPartials.get(msg.subtitle_id);
          if (!map) {
            map = new Map();
            state.translationPartials.set(msg.subtitle_id, map);
          }
          map.set(msg.target_language, msg.text || "");
          onStageContentUpdated(false);
        }
        break;
      case "translation_completed":
        if (msg.subtitle_id != null && msg.translation) {
          state.translatingIds.delete(msg.subtitle_id);
          const pMap = state.translationPartials.get(msg.subtitle_id);
          if (pMap) pMap.delete(msg.translation.target_language);
          const sub = state.subtitles.find((s) => s.id === msg.subtitle_id);
          if (sub) {
            sub.translations = Array.isArray(sub.translations) ? sub.translations : [];
            const idx = sub.translations.findIndex((tItem) => tItem.target_language === msg.translation.target_language);
            if (idx >= 0) sub.translations[idx] = msg.translation;
            else sub.translations.push(msg.translation);
          }
          onStageContentUpdated(false);
        }
        break;
      case "translations_replaced":
        if (msg.subtitle_id != null && Array.isArray(msg.translations)) {
          state.translatingIds.delete(msg.subtitle_id);
          state.translationPartials.delete(msg.subtitle_id);
          state.failedTranslations.delete(msg.subtitle_id);
          const sub = state.subtitles.find((s) => s.id === msg.subtitle_id);
          if (sub) sub.translations = msg.translations;
          onStageContentUpdated(false);
        }
        break;
      case "translation_failed":
        if (msg.subtitle_id != null) {
          state.translatingIds.delete(msg.subtitle_id);
          const pMap = state.translationPartials.get(msg.subtitle_id);
          if (pMap) pMap.delete(msg.target_language);
          let set = state.failedTranslations.get(msg.subtitle_id);
          if (!set) {
            set = new Set();
            state.failedTranslations.set(msg.subtitle_id, set);
          }
          set.add(msg.target_language || "default");
          renderStageOnly();
        }
        break;
    }
  }

  function onStageContentUpdated(isNewItem) {
    if (!state.pinnedBottom && isNewItem) {
      state.unreadCount += 1;
    }
    renderStageOnly();
    renderFloatingScrollBtn();
    if (state.pinnedBottom) {
      scrollToBottom(false);
    }
  }

  function scrollToBottom(instant) {
    const stage = document.getElementById("stage");
    if (!stage) return;
    state.pinnedBottom = true;
    state.unreadCount = 0;
    renderFloatingScrollBtn();
    requestAnimationFrame(() => {
      stage.scrollTo({
        top: stage.scrollHeight,
        behavior: instant ? "auto" : "smooth",
      });
    });
  }

  function isSourceLocallyVisible(source) {
    if (source === "world") return true;
    if (source === "microphone") return state.hostConfig.include_microphone && prefs.showMic;
    if (source === "chatbox" || source === "vrchat_chatbox") return state.hostConfig.include_chatbox && prefs.showChatbox;
    return state.hostConfig.include_speaker && prefs.showSpeaker;
  }

  function collectActiveTargetLanguages() {
    const langs = new Set();
    const ts = state.translationState;
    if (ts) {
      (ts.speaker_targets || []).forEach((x) => x.target_language && langs.add(x.target_language));
      (ts.microphone_targets || []).forEach((x) => x.target_language && langs.add(x.target_language));
    }
    state.subtitles.forEach((s) => {
      (s.translations || []).forEach((tr) => tr.target_language && langs.add(tr.target_language));
    });
    return Array.from(langs);
  }

  function formatTime(iso) {
    if (!iso) return "";
    const d = new Date(iso);
    if (Number.isNaN(d.getTime())) return "";
    return `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
  }

  function speakerLabel(item) {
    const src = item.source || "speaker";
    if (src === "microphone" || src === "chatbox") {
      return (state.chatboxState && state.chatboxState.player_name) || t("me");
    }
    if (item.speaker && item.speaker.display_name) return item.speaker.display_name;
    if (item.speaker && typeof item.speaker.index === "number") return `${t("speakerFallback")} ${item.speaker.index + 1}`;
    return src === "vrchat_chatbox" ? "VRChat Chatbox" : t("srcSpeaker");
  }

  function sourceIcon(source) {
    if (source === "microphone") return ICONS.mic;
    if (source === "chatbox" || source === "vrchat_chatbox") return ICONS.chatbox;
    return ICONS.speaker;
  }

  function buildBubbleInnerHtml(originalText, translationsList, isTranslating, hasFailed) {
    const origRendered = renderTextWithOptionalRuby(originalText);
    const showLangTag = translationsList.length > 1;
    const transHtml = translationsList
      .map((tr) => {
        const r = renderTextWithOptionalRuby(tr.text);
        const tag = showLangTag ? `<span class="trans-lang-tag">${escapeHtml(langLabel(tr.target_language))}</span>` : "";
        return `<div class="trans-item ${r.hasRuby ? "has-ruby" : ""}">${tag}${r.html}</div>`;
      })
      .join("");

    const statusHtml = !transHtml && isTranslating
      ? `<div class="caption-pending">${escapeHtml(t("translating"))}</div>`
      : !transHtml && hasFailed
        ? `<div class="caption-error">${escapeHtml(t("transFailed"))}</div>`
        : "";

    if (prefs.displayMode === "translation_only") {
      if (transHtml) {
        return `<div class="caption-primary">${transHtml}</div>`;
      }
      return `<div class="caption-secondary ${origRendered.hasRuby ? "has-ruby" : ""}">${origRendered.html}</div>${statusHtml}`;
    }

    if (prefs.displayMode === "original_first") {
      return `<p class="caption-primary ${origRendered.hasRuby ? "has-ruby" : ""}">${origRendered.html}</p>`
        + (transHtml || statusHtml ? `<div class="bubble-divider"></div><div class="caption-secondary">${transHtml || statusHtml}</div>` : "");
    }

    // Default: translation_first
    if (transHtml) {
      return `<div class="caption-primary">${transHtml}</div>`
        + `<div class="bubble-divider"></div>`
        + `<p class="caption-secondary ${origRendered.hasRuby ? "has-ruby" : ""}">${origRendered.html}</p>`;
    }
    return `<p class="caption-primary ${origRendered.hasRuby ? "has-ruby" : ""}">${origRendered.html}</p>`
      + (statusHtml ? `<div class="bubble-divider"></div>${statusHtml}` : "");
  }

  function buildStageHtml() {
    const visibleSubs = state.subtitles.filter((s) => isSourceLocallyVisible(s.source || "speaker"));
    const visiblePartials = prefs.showPartials && state.hostConfig.show_partials
      ? Array.from(state.partials.values()).filter((p) => isSourceLocallyVisible(p.source || "speaker"))
      : [];

    if (!visibleSubs.length && !visiblePartials.length) {
      return `<div class="empty-stage">${ICONS.languages}<strong>${escapeHtml(t("emptyTitle"))}</strong><p>${escapeHtml(t("emptyHint"))}</p></div>`;
    }

    const canControlTrans = Boolean(state.hostConfig.effective_permissions && state.hostConfig.effective_permissions.allow_translation_control);
    const isManualMode = state.translationState && state.translationState.translation_mode === "manual";
    const filterLang = prefs.targetFilter;

    const subHtml = visibleSubs.map((sub) => {
      const src = sub.source || "speaker";
      if (src === "world") {
        return `<div class="world-marker"><span class="world-marker-line"></span><span class="world-marker-label">${ICONS.globe}<span>${escapeHtml(sub.text)}</span></span><span class="world-marker-line"></span></div>`;
      }
      const isSelf = src === "microphone" || src === "chatbox";
      const finalTrans = Array.isArray(sub.translations) ? sub.translations : [];
      const streamMap = prefs.showPartials && sub.id != null ? state.translationPartials.get(sub.id) : null;
      const merged = finalTrans.map((tr) => ({ target_language: tr.target_language, text: tr.text }));
      if (streamMap) {
        for (const [lang, partialText] of streamMap.entries()) {
          if (!merged.some((m) => m.target_language === lang)) {
            merged.push({ target_language: lang, text: partialText });
          }
        }
      }
      const filteredTrans = filterLang === "all"
        ? merged
        : merged.filter((tr) => tr.target_language === filterLang);

      const isTranslating = sub.id != null && state.translatingIds.has(sub.id);
      const hasFailed = sub.id != null && state.failedTranslations.has(sub.id) && state.failedTranslations.get(sub.id).size > 0;
      const showManualAction = canControlTrans && sub.id != null && !isTranslating && (hasFailed || (isManualMode && !merged.length));
      const actionLabel = hasFailed ? t("retryBtn") : t("translateBtn");

      return `<article class="message-group ${isSelf ? "is-self" : ""}" data-sub-id="${sub.id || ""}">
        <div class="message-meta">
          ${sourceIcon(src)}
          <span class="speaker-name">${escapeHtml(speakerLabel(sub))}</span>
          <time>${escapeHtml(formatTime(sub.created_at))}</time>
          ${showManualAction ? `<button type="button" class="meta-action-btn" data-action="translate-sub" data-id="${sub.id}">${escapeHtml(actionLabel)}</button>` : ""}
        </div>
        <div class="bubble">
          ${buildBubbleInnerHtml(sub.text, filteredTrans, isTranslating, hasFailed)}
        </div>
      </article>`;
    }).join("");

    const partialHtml = visiblePartials.map((p) => {
      const isSelf = p.source === "microphone";
      const pTrans = p.translation && (filterLang === "all" || !p.target_language || p.target_language === filterLang)
        ? [{ target_language: p.target_language || "", text: p.translation }]
        : [];
      return `<article class="message-group ${isSelf ? "is-self" : ""}">
        <div class="message-meta">
          ${sourceIcon(p.source)}
          <span class="speaker-name">${escapeHtml(speakerLabel(p))}</span>
        </div>
        <div class="bubble is-partial">
          ${buildBubbleInnerHtml(p.text, pTrans, false, false)}
        </div>
      </article>`;
    }).join("");

    return subHtml + partialHtml;
  }

  function currentPresetLabel() {
    const ts = state.translationState;
    if (!ts || !ts.language_session) return t("globalPreset");
    if (ts.language_session.kind === "preset" && ts.language_session.preset_name) {
      return ts.language_session.preset_name;
    }
    return t("globalPreset");
  }

  function buildTopbarHtml() {
    const perms = (state.hostConfig && state.hostConfig.effective_permissions) || {};
    const canTrans = Boolean(perms.allow_translation_control);
    const langs = collectActiveTargetLanguages();
    if (prefs.targetFilter !== "all" && langs.length && !langs.includes(prefs.targetFilter)) {
      prefs.targetFilter = "all";
    }
    const langStrip = langs.length > 1
      ? `<div class="filter-strip">
          <button type="button" class="chip-btn ${prefs.targetFilter === "all" ? "active" : ""}" data-action="filter-lang" data-lang="all">${escapeHtml(t("langAll"))}</button>
          ${langs.map((code) => `<button type="button" class="chip-btn ${prefs.targetFilter === code ? "active" : ""}" data-action="filter-lang" data-lang="${escapeHtml(code)}">${escapeHtml(langLabel(code))}</button>`).join("")}
        </div>`
      : "";

    return `<div class="topbar-main">
      <div class="brand-status">
        <img class="brand-logo" src="/assets/icon.svg" alt="VRCS" />
        <span class="conn-pill ${state.connection}">
          <span class="conn-dot"></span>
          <span>${escapeHtml(t(state.connection))}</span>
        </span>
        ${state.translationState ? `<button type="button" class="preset-badge ${canTrans ? "" : "readonly"}" ${canTrans ? 'data-action="open-drawer" data-drawer="translation"' : ""}>${escapeHtml(currentPresetLabel())}</button>` : ""}
      </div>
      <div class="topbar-actions">
        <button type="button" class="icon-btn ${state.keepAwake ? "active" : ""}" data-action="toggle-awake" aria-label="${escapeHtml(t("keepAwake"))}">${ICONS.sun}</button>
        ${canTrans ? `<button type="button" class="icon-btn ${state.activeDrawer === "translation" ? "active" : ""}" data-action="open-drawer" data-drawer="translation" aria-label="${escapeHtml(t("transDrawerTitle"))}">${ICONS.languages}</button>` : ""}
        <button type="button" class="icon-btn ${state.activeDrawer === "view" ? "active" : ""}" data-action="open-drawer" data-drawer="view" aria-label="${escapeHtml(t("viewDrawerTitle"))}">${ICONS.sliders}</button>
      </div>
    </div>${langStrip}`;
  }

  function buildBottomBarHtml() {
    const perms = (state.hostConfig && state.hostConfig.effective_permissions) || {};
    if (!perms.allow_chatbox_send) return "";
    const muted = Boolean(state.chatboxState && state.chatboxState.vrchat_mute_status && state.chatboxState.vrchat_mute_status.muted);
    return `<button type="button" class="chatbox-dock-trigger" data-action="open-drawer" data-drawer="chatbox">
      <span class="chatbox-dock-placeholder">
        ${ICONS.chatbox}
        <span>${escapeHtml(state.chatDraft.original || t("chatboxPlaceholder"))}</span>
      </span>
      ${muted ? `<span class="mute-pill">${escapeHtml(t("mutedBadge"))}</span>` : ""}
      <span class="dock-send-circle">${ICONS.send}</span>
    </button>`;
  }

  function buildViewDrawerHtml() {
    const rubyAvail = Boolean(state.ruby && state.ruby.dictionary_ready);
    const rubyOn = effectiveRubyEnabled();
    const rubyScript = effectiveRubyScript();

    return `<div class="sheet-scrim" data-action="scrim-close">
      <section class="sheet-panel" role="dialog" aria-modal="true">
        <header class="sheet-header">
          <h2>${escapeHtml(t("viewDrawerTitle"))}</h2>
          <button type="button" class="icon-btn" data-action="close-drawer">${ICONS.close}</button>
        </header>
        <div class="sheet-body">
          <div class="setting-card">
            <span class="setting-card-title">${escapeHtml(t("displayMode"))}</span>
            <div class="segmented">
              <button type="button" class="${prefs.displayMode === "translation_first" ? "active" : ""}" data-action="set-pref" data-key="displayMode" data-val="translation_first">${escapeHtml(t("modeTransFirst"))}</button>
              <button type="button" class="${prefs.displayMode === "translation_only" ? "active" : ""}" data-action="set-pref" data-key="displayMode" data-val="translation_only">${escapeHtml(t("modeTransOnly"))}</button>
              <button type="button" class="${prefs.displayMode === "original_first" ? "active" : ""}" data-action="set-pref" data-key="displayMode" data-val="original_first">${escapeHtml(t("modeOrigFirst"))}</button>
            </div>
          </div>

          <div class="setting-card">
            <span class="setting-card-title">${escapeHtml(t("fontSize"))}</span>
            <div class="segmented">
              <button type="button" class="${prefs.scale === "sm" ? "active" : ""}" data-action="set-pref" data-key="scale" data-val="sm">${escapeHtml(t("scaleSm"))}</button>
              <button type="button" class="${prefs.scale === "md" ? "active" : ""}" data-action="set-pref" data-key="scale" data-val="md">${escapeHtml(t("scaleMd"))}</button>
              <button type="button" class="${prefs.scale === "lg" ? "active" : ""}" data-action="set-pref" data-key="scale" data-val="lg">${escapeHtml(t("scaleLg"))}</button>
              <button type="button" class="${prefs.scale === "xl" ? "active" : ""}" data-action="set-pref" data-key="scale" data-val="xl">${escapeHtml(t("scaleXl"))}</button>
            </div>
          </div>

          <div class="setting-card">
            <span class="setting-card-title">${escapeHtml(t("theme"))}</span>
            <div class="segmented">
              <button type="button" class="${prefs.theme === "dark" ? "active" : ""}" data-action="set-pref" data-key="theme" data-val="dark">${escapeHtml(t("themeDark"))}</button>
              <button type="button" class="${prefs.theme === "oled" ? "active" : ""}" data-action="set-pref" data-key="theme" data-val="oled">${escapeHtml(t("themeOled"))}</button>
              <button type="button" class="${prefs.theme === "light" ? "active" : ""}" data-action="set-pref" data-key="theme" data-val="light">${escapeHtml(t("themeLight"))}</button>
            </div>
          </div>

          <div class="setting-card">
            <div class="row-between">
              <div class="row-label">
                <strong>${escapeHtml(t("keepAwake"))}</strong>
                <small>${escapeHtml(t("keepAwakeHint"))}</small>
              </div>
              <button type="button" class="switch-btn" role="switch" aria-checked="${state.keepAwake}" data-action="toggle-awake"><span></span></button>
            </div>
            <div class="row-between">
              <div class="row-label"><strong>${escapeHtml(t("showPartials"))}</strong></div>
              <button type="button" class="switch-btn" role="switch" aria-checked="${prefs.showPartials}" data-action="toggle-pref" data-key="showPartials"><span></span></button>
            </div>
          </div>

          ${rubyAvail ? `<div class="setting-card">
            <div class="row-between">
              <div class="row-label"><strong>${escapeHtml(t("rubyTitle"))}</strong></div>
              <button type="button" class="switch-btn" role="switch" aria-checked="${rubyOn}" data-action="toggle-ruby"><span></span></button>
            </div>
            ${rubyOn ? `<div class="segmented">
              <button type="button" class="${rubyScript === "hiragana" ? "active" : ""}" data-action="set-ruby-script" data-val="hiragana">${escapeHtml(t("scriptHiragana"))}</button>
              <button type="button" class="${rubyScript === "katakana" ? "active" : ""}" data-action="set-ruby-script" data-val="katakana">${escapeHtml(t("scriptKatakana"))}</button>
              <button type="button" class="${rubyScript === "romaji_hepburn" ? "active" : ""}" data-action="set-ruby-script" data-val="romaji_hepburn">${escapeHtml(t("scriptRomaji"))}</button>
            </div>` : ""}
          </div>` : ""}

          <div class="setting-card">
            <span class="setting-card-title">${escapeHtml(t("sourceFilter"))}</span>
            ${state.hostConfig.include_speaker ? `<div class="row-between"><div class="row-label"><strong>${escapeHtml(t("srcSpeaker"))}</strong></div><button type="button" class="switch-btn" role="switch" aria-checked="${prefs.showSpeaker}" data-action="toggle-pref" data-key="showSpeaker"><span></span></button></div>` : ""}
            ${state.hostConfig.include_microphone ? `<div class="row-between"><div class="row-label"><strong>${escapeHtml(t("srcMic"))}</strong></div><button type="button" class="switch-btn" role="switch" aria-checked="${prefs.showMic}" data-action="toggle-pref" data-key="showMic"><span></span></button></div>` : ""}
            ${state.hostConfig.include_chatbox ? `<div class="row-between"><div class="row-label"><strong>${escapeHtml(t("srcChatbox"))}</strong></div><button type="button" class="switch-btn" role="switch" aria-checked="${prefs.showChatbox}" data-action="toggle-pref" data-key="showChatbox"><span></span></button></div>` : ""}
          </div>

          <div class="setting-card">
            <span class="setting-card-title">${escapeHtml(t("uiLang"))}</span>
            <div class="segmented">
              <button type="button" class="${prefs.locale === "zh-CN" ? "active" : ""}" data-action="set-pref" data-key="locale" data-val="zh-CN">简体</button>
              <button type="button" class="${prefs.locale === "zh-Hant" ? "active" : ""}" data-action="set-pref" data-key="locale" data-val="zh-Hant">繁體</button>
              <button type="button" class="${prefs.locale === "ja-JP" ? "active" : ""}" data-action="set-pref" data-key="locale" data-val="ja-JP">日本語</button>
              <button type="button" class="${prefs.locale === "en-US" ? "active" : ""}" data-action="set-pref" data-key="locale" data-val="en-US">EN</button>
            </div>
          </div>
        </div>
      </section>
    </div>`;
  }

  function initTransDraft() {
    const ts = state.translationState;
    if (!ts) return;
    state.transDraft = {
      translation_mode: ts.translation_mode || "automatic",
      speaker_targets: JSON.parse(JSON.stringify(ts.speaker_targets || [])),
      microphone_targets: JSON.parse(JSON.stringify(ts.microphone_targets || [])),
      osc_enabled: Boolean(ts.osc && ts.osc.enabled),
      osc_preserve_original: Boolean(ts.osc && ts.osc.preserve_original_text),
      unitext_enabled: Boolean(ts.unitext && ts.unitext.enabled),
      new_preset_name: "",
    };
    state.transError = "";
  }

  function buildTargetRowsHtml(groupKey, targets) {
    const ts = state.translationState;
    const allLangs = (ts && ts.supported_translation_languages) || ["zh-Hans", "en", "ja", "ko"];
    const plamoLangs = (ts && ts.plamo_supported_languages) || allLangs;
    const profiles = (ts && ts.translation_profiles) || [];
    const plamoReady = Boolean(ts && ts.plamo_ready);

    return targets.map((target, idx) => {
      const isPlamo = !target.use_default_model && target.backend === "plamo_local";
      const allowedLangs = isPlamo ? plamoLangs : allLangs;
      const routeValue = target.use_default_model
        ? "__default__"
        : target.backend === "plamo_local"
          ? "__plamo__"
          : `profile:${target.profile_id || ""}`;

      return `<div class="target-row">
        <div class="target-row-controls">
          <select class="select-input" data-action="change-target-lang" data-group="${groupKey}" data-idx="${idx}">
            ${allowedLangs.map((code) => `<option value="${escapeHtml(code)}" ${target.target_language === code ? "selected" : ""}>${escapeHtml(langLabel(code))} (${escapeHtml(code)})</option>`).join("")}
          </select>
          <select class="select-input" data-action="change-target-route" data-group="${groupKey}" data-idx="${idx}">
            <option value="__default__" ${routeValue === "__default__" ? "selected" : ""}>${escapeHtml(t("defaultRoute"))}</option>
            ${plamoReady || isPlamo ? `<option value="__plamo__" ${routeValue === "__plamo__" ? "selected" : ""}>${escapeHtml(t("plamoLocal"))}</option>` : ""}
            ${profiles.map((p) => `<option value="profile:${escapeHtml(p.id)}" ${routeValue === `profile:${p.id}` ? "selected" : ""}>${escapeHtml(p.name)}${target.profile_id === p.id && target.model ? ` · ${escapeHtml(target.model)}` : ""}</option>`).join("")}
          </select>
        </div>
        ${targets.length > 1 ? `<button type="button" class="secondary-btn" data-action="remove-target" data-group="${groupKey}" data-idx="${idx}">${escapeHtml(t("removeTarget"))}</button>` : ""}
      </div>`;
    }).join("");
  }

  function buildTranslationDrawerHtml() {
    const ts = state.translationState;
    if (!ts) return "";
    if (!state.transDraft) initTransDraft();
    const d = state.transDraft;
    const activeKind = ts.language_session && ts.language_session.kind;
    const activePresetId = activeKind === "preset" ? ts.language_session.preset_id : null;
    const presets = Array.isArray(ts.language_presets) ? ts.language_presets : [];

    return `<div class="sheet-scrim" data-action="scrim-close">
      <section class="sheet-panel" role="dialog" aria-modal="true">
        <header class="sheet-header">
          <h2>${escapeHtml(t("transDrawerTitle"))}</h2>
          <button type="button" class="icon-btn" data-action="close-drawer">${ICONS.close}</button>
        </header>
        <div class="sheet-body">
          ${state.transError ? `<div class="alert-banner error">${escapeHtml(state.transError)}</div>` : ""}

          <div class="setting-card">
            <span class="setting-card-title">${escapeHtml(t("presetsTitle"))}</span>
            <div class="preset-list">
              <button type="button" class="preset-item ${activeKind === "global" ? "active" : ""}" data-action="switch-session" data-mode="global">
                <div><strong>${escapeHtml(t("globalPreset"))}</strong></div>
              </button>
              ${presets.map((p) => {
                const spkSummary = (p.speaker_targets || []).map((x) => langLabel(x.target_language)).join(", ");
                const micSummary = (p.microphone_targets || []).map((x) => langLabel(x.target_language)).join(", ");
                return `<button type="button" class="preset-item ${activePresetId === p.id ? "active" : ""}" data-action="switch-session" data-mode="preset" data-id="${escapeHtml(p.id)}">
                  <div>
                    <strong>${escapeHtml(p.name)}</strong>
                    <small>${escapeHtml(t("srcSpeaker"))}: → ${escapeHtml(spkSummary || "-")} · ${escapeHtml(t("srcMic"))}: → ${escapeHtml(micSummary || "-")}</small>
                  </div>
                </button>`;
              }).join("")}
            </div>
          </div>

          <div class="setting-card">
            <span class="setting-card-title">${escapeHtml(t("translationMode"))}</span>
            <div class="segmented">
              <button type="button" class="${d.translation_mode === "automatic" ? "active" : ""}" data-action="set-trans-mode" data-val="automatic">${escapeHtml(t("tModeAuto"))}</button>
              <button type="button" class="${d.translation_mode === "manual" ? "active" : ""}" data-action="set-trans-mode" data-val="manual">${escapeHtml(t("tModeManual"))}</button>
              <button type="button" class="${d.translation_mode === "disabled" ? "active" : ""}" data-action="set-trans-mode" data-val="disabled">${escapeHtml(t("tModeOff"))}</button>
            </div>
          </div>

          <div class="setting-card">
            <span class="setting-card-title">${escapeHtml(t("speakerTargets"))}</span>
            ${buildTargetRowsHtml("speaker_targets", d.speaker_targets)}
            ${d.speaker_targets.length < 3 ? `<button type="button" class="secondary-btn" data-action="add-target" data-group="speaker_targets">${escapeHtml(t("addTarget"))}</button>` : ""}
          </div>

          <div class="setting-card">
            <span class="setting-card-title">${escapeHtml(t("micTargets"))}</span>
            ${buildTargetRowsHtml("microphone_targets", d.microphone_targets)}
            ${d.microphone_targets.length < 3 ? `<button type="button" class="secondary-btn" data-action="add-target" data-group="microphone_targets">${escapeHtml(t("addTarget"))}</button>` : ""}
          </div>

          <div class="setting-card">
            <span class="setting-card-title">${escapeHtml(t("oscQuickTitle"))}</span>
            <div class="row-between">
              <div class="row-label"><strong>${escapeHtml(t("oscEnable"))}</strong></div>
              <button type="button" class="switch-btn" role="switch" aria-checked="${d.osc_enabled}" data-action="toggle-trans-bool" data-key="osc_enabled"><span></span></button>
            </div>
            <div class="row-between">
              <div class="row-label"><strong>${escapeHtml(t("oscPreserveOrig"))}</strong></div>
              <button type="button" class="switch-btn" role="switch" aria-checked="${d.osc_preserve_original}" data-action="toggle-trans-bool" data-key="osc_preserve_original"><span></span></button>
            </div>
            ${ts.unitext && ts.unitext.feature_enabled ? `<div class="row-between">
              <div class="row-label"><strong>${escapeHtml(t("unitextEnable"))}</strong></div>
              <button type="button" class="switch-btn" role="switch" aria-checked="${d.unitext_enabled}" data-action="toggle-trans-bool" data-key="unitext_enabled"><span></span></button>
            </div>` : ""}
          </div>

          <div class="setting-card">
            <div class="btn-row">
              <input type="text" class="text-input" id="new-preset-input" maxlength="64" placeholder="${escapeHtml(t("savePresetPlaceholder"))}" value="${escapeHtml(d.new_preset_name)}" />
            </div>
            <button type="button" class="primary-btn" ${state.transBusy ? "disabled" : ""} data-action="commit-trans-settings">
              ${escapeHtml(state.transBusy ? t("applying") : (d.new_preset_name.trim() ? `${t("applySettings")} + ${t("savePresetBtn")}` : t("applySettings")))}
            </button>
          </div>
        </div>
      </section>
    </div>`;
  }

  function buildChatboxDrawerHtml() {
    const cs = state.chatboxState || {};
    const d = state.chatDraft;
    const ts = state.translationState;
    const allLangs = (ts && ts.supported_translation_languages) || ["ja", "en", "zh-Hans", "ko"];
    const muted = Boolean(cs.vrchat_mute_status && cs.vrchat_mute_status.muted);
    const preview = d.preview;
    const counterText = preview
      ? `${preview.char_count}${preview.limit ? ` / ${preview.limit}` : ""}${preview.chunks && preview.chunks.length > 1 ? ` (${preview.chunks.length} chunks)` : ""}`
      : `${d.original.length} / 144`;
    const counterClass = preview
      ? (!preview.sendable ? "blocked" : preview.over_limit ? "over" : "")
      : (d.original.length > 144 ? "over" : "");

    return `<div class="sheet-scrim" data-action="scrim-close">
      <section class="sheet-panel" role="dialog" aria-modal="true">
        <header class="sheet-header">
          <h2>${escapeHtml(t("chatDrawerTitle"))}</h2>
          <button type="button" class="icon-btn" data-action="close-drawer">${ICONS.close}</button>
        </header>
        <div class="sheet-body">
          ${muted ? `<div class="alert-banner warning">${escapeHtml(t("muteBlockedNotice"))}</div>` : ""}
          ${d.error ? `<div class="alert-banner error">${escapeHtml(d.error)}</div>` : ""}

          <div class="segmented">
            <button type="button" class="${d.sendMode === "bilingual" ? "active" : ""}" data-action="set-chat-mode" data-val="bilingual">${escapeHtml(t("sendModeBilingual"))}</button>
            <button type="button" class="${d.sendMode === "translation" ? "active" : ""}" data-action="set-chat-mode" data-val="translation">${escapeHtml(t("sendModeTrans"))}</button>
            <button type="button" class="${d.sendMode === "original" ? "active" : ""}" data-action="set-chat-mode" data-val="original">${escapeHtml(t("sendModeOrig"))}</button>
          </div>

          ${d.sendMode !== "original" ? `<div class="row-between">
            <select class="select-input" id="chat-target-lang" data-action="set-chat-lang">
              ${allLangs.map((code) => `<option value="${escapeHtml(code)}" ${d.targetLanguage === code ? "selected" : ""}>→ ${escapeHtml(langLabel(code))} (${escapeHtml(code)})</option>`).join("")}
            </select>
            <button type="button" class="secondary-btn" ${d.busy || !d.original.trim() ? "disabled" : ""} data-action="chat-translate">${escapeHtml(t("previewTransBtn"))}</button>
          </div>` : ""}

          <textarea class="textarea-input" id="chat-orig-input" maxlength="5000" placeholder="${escapeHtml(t("chatInputPlaceholder"))}">${escapeHtml(d.original)}</textarea>

          ${d.sendMode !== "original" ? `<textarea class="textarea-input" id="chat-trans-input" maxlength="5000" placeholder="${escapeHtml(t("chatTransPlaceholder"))}">${escapeHtml(d.translation)}</textarea>` : ""}

          <div class="row-between">
            <span class="char-counter ${counterClass}" id="chat-char-counter">${escapeHtml(counterText)}</span>
            ${cs.unitext_feature_enabled && cs.unitext_enabled ? `<button type="button" class="secondary-btn" data-action="clear-unitext">${escapeHtml(t("clearUnitextBtn"))}</button>` : ""}
          </div>

          ${preview && preview.chunks && preview.chunks.length > 1 ? `<div class="preview-box">${escapeHtml(preview.chunks.join("\n---\n"))}</div>` : ""}

          <div class="btn-row">
            ${d.sendMode !== "original" && !d.translation.trim() ? `<button type="button" class="primary-btn" ${d.busy || !d.original.trim() ? "disabled" : ""} data-action="chat-auto-send">${ICONS.send}<span>${escapeHtml(t("autoSendBtn"))}</span></button>` : `<button type="button" class="primary-btn" ${d.busy || !d.original.trim() ? "disabled" : ""} data-action="chat-send-now">${ICONS.send}<span>${escapeHtml(t("sendNowBtn"))}</span></button>`}
          </div>

          ${d.recent.length ? `<div class="setting-card">
            <span class="setting-card-title">${escapeHtml(t("recentSent"))}</span>
            <div class="preset-list">
              ${d.recent.map((item, idx) => `<button type="button" class="preset-item" data-action="load-recent-chat" data-idx="${idx}">
                <div>
                  <strong>${escapeHtml(item.original)}</strong>
                  ${item.translation ? `<small>${escapeHtml(item.translation)}</small>` : ""}
                </div>
              </button>`).join("")}
            </div>
          </div>` : ""}
        </div>
      </section>
    </div>`;
  }

  function buildAuthHtml() {
    const slots = [];
    for (let i = 0; i < 6; i += 1) {
      const ch = state.pinInput[i] || "";
      slots.push(`<div class="pin-slot ${ch ? "filled" : ""}">${escapeHtml(ch)}</div>`);
    }
    const keys = ["1", "2", "3", "4", "5", "6", "7", "8", "9", "C", "0", "⌫"];
    return `<div class="auth-screen">
      <img src="/assets/icon.svg" alt="VRCS" />
      <h1>${escapeHtml(t("authTitle"))}</h1>
      <p>${escapeHtml(t("authHint"))}</p>
      ${state.pinError ? `<div class="alert-banner error">${escapeHtml(state.pinError)}</div>` : ""}
      <div class="pin-slots">${slots.join("")}</div>
      <div class="pin-keypad">
        ${keys.map((k) => `<button type="button" class="pin-key" ${state.pinBusy ? "disabled" : ""} data-action="pin-key" data-key="${k}">${k}</button>`).join("")}
      </div>
    </div>`;
  }

  function renderApp() {
    applyThemeAndScale();
    const root = document.getElementById("app");
    if (!root) return;
    if (!state.authChecked) {
      root.innerHTML = `<div class="empty-stage"><strong>${escapeHtml(t("connecting"))}</strong></div>`;
      return;
    }
    if (!state.authenticated && state.requireAuth) {
      root.innerHTML = buildAuthHtml();
      return;
    }
    const drawerHtml = state.activeDrawer === "view"
      ? buildViewDrawerHtml()
      : state.activeDrawer === "translation"
        ? buildTranslationDrawerHtml()
        : state.activeDrawer === "chatbox"
          ? buildChatboxDrawerHtml()
          : "";

    root.innerHTML = `
      <header class="topbar" id="topbar">${buildTopbarHtml()}</header>
      <main class="stage" id="stage">${buildStageHtml()}</main>
      <div id="scroll-btn-host">${!state.pinnedBottom ? buildScrollBtnHtml() : ""}</div>
      <div class="bottom-bar" id="bottom-bar">${buildBottomBarHtml()}</div>
      <div id="drawer-host">${drawerHtml}</div>
      <div id="toast-host">${state.toast ? `<div class="toast">${escapeHtml(state.toast)}</div>` : ""}</div>
    `;
    bindStageScroll();
    bindDrawerInputs();
  }

  function buildScrollBtnHtml() {
    const label = state.unreadCount > 0 ? `${t("jumpLatest")} (${state.unreadCount})` : t("jumpLatest");
    return `<button type="button" class="scroll-latest-btn" data-action="scroll-latest">${ICONS.down}<span>${escapeHtml(label)}</span></button>`;
  }

  function renderTopbarOnly() {
    const el = document.getElementById("topbar");
    if (el) el.innerHTML = buildTopbarHtml();
  }
  function renderStageOnly() {
    const el = document.getElementById("stage");
    if (el) el.innerHTML = buildStageHtml();
  }
  function renderBottomBarOnly() {
    const el = document.getElementById("bottom-bar");
    if (el) el.innerHTML = buildBottomBarHtml();
  }
  function renderFloatingScrollBtn() {
    const el = document.getElementById("scroll-btn-host");
    if (el) el.innerHTML = !state.pinnedBottom ? buildScrollBtnHtml() : "";
  }
  function renderToastOnly() {
    const el = document.getElementById("toast-host");
    if (el) el.innerHTML = state.toast ? `<div class="toast">${escapeHtml(state.toast)}</div>` : "";
  }
  function renderDrawerOnly() {
    const el = document.getElementById("drawer-host");
    if (!el) return;
    el.innerHTML = state.activeDrawer === "view"
      ? buildViewDrawerHtml()
      : state.activeDrawer === "translation"
        ? buildTranslationDrawerHtml()
        : state.activeDrawer === "chatbox"
          ? buildChatboxDrawerHtml()
          : "";
    bindDrawerInputs();
  }

  function bindStageScroll() {
    const stage = document.getElementById("stage");
    if (!stage) return;
    stage.addEventListener("scroll", () => {
      const distance = stage.scrollHeight - stage.scrollTop - stage.clientHeight;
      const atBottom = distance <= 64;
      if (atBottom !== state.pinnedBottom) {
        state.pinnedBottom = atBottom;
        if (atBottom) state.unreadCount = 0;
        renderFloatingScrollBtn();
      }
    }, { passive: true });
  }

  let previewTimer = null;
  function scheduleChatPreview() {
    if (previewTimer !== null) window.clearTimeout(previewTimer);
    previewTimer = window.setTimeout(async () => {
      previewTimer = null;
      const d = state.chatDraft;
      if (!d.original.trim()) {
        d.preview = null;
        return;
      }
      if (d.sendMode !== "original" && !d.translation.trim()) {
        d.preview = null;
        return;
      }
      const cs = state.chatboxState || {};
      try {
        const res = await apiFetch("/api/v1/chatbox/preview", {
          method: "POST",
          body: JSON.stringify({
            original: d.original,
            translation: d.sendMode === "original" ? null : d.translation,
            translation_origin: d.translationOrigin,
            source_language: null,
            target_language: d.targetLanguage || null,
            send_mode: d.sendMode,
            output_target: d.outputTarget,
            message_format: cs.message_format || "original_newline_translation",
            custom_format: cs.custom_format || null,
            overflow_policy: cs.osc_overflow_policy || "split",
          }),
        });
        if (res.ok) {
          d.preview = await res.json();
          const counter = document.getElementById("chat-char-counter");
          if (counter && d.preview) {
            counter.textContent = `${d.preview.char_count}${d.preview.limit ? ` / ${d.preview.limit}` : ""}${d.preview.chunks && d.preview.chunks.length > 1 ? ` (${d.preview.chunks.length} chunks)` : ""}`;
          }
        }
      } catch { /* ignore */ }
    }, 180);
  }

  function bindDrawerInputs() {
    const origInput = document.getElementById("chat-orig-input");
    if (origInput) {
      origInput.addEventListener("input", (e) => {
        state.chatDraft.original = e.target.value;
        state.chatDraft.error = "";
        renderDrawerButtonsState();
        scheduleChatPreview();
      });
    }
    const transInput = document.getElementById("chat-trans-input");
    if (transInput) {
      transInput.addEventListener("input", (e) => {
        state.chatDraft.translation = e.target.value;
        state.chatDraft.error = "";
        scheduleChatPreview();
      });
    }
    const presetInput = document.getElementById("new-preset-input");
    if (presetInput && state.transDraft) {
      presetInput.addEventListener("input", (e) => {
        state.transDraft.new_preset_name = e.target.value;
      });
    }
  }

  function renderDrawerButtonsState() {
    const d = state.chatDraft;
    const hasOrig = Boolean(d.original.trim());
    document.querySelectorAll('[data-action="chat-translate"], [data-action="chat-auto-send"], [data-action="chat-send-now"]').forEach((btn) => {
      btn.disabled = d.busy || !hasOrig;
    });
    const counter = document.getElementById("chat-char-counter");
    if (counter && !d.preview) {
      counter.textContent = `${d.original.length} / 144`;
    }
  }

  // Event Delegation
  document.addEventListener("click", async (event) => {
    const target = event.target.closest("[data-action]");
    if (!target) return;
    const action = target.getAttribute("data-action");

    if (action === "scrim-close") {
      if (event.target === target) {
        state.activeDrawer = null;
        renderDrawerOnly();
        renderTopbarOnly();
      }
      return;
    }
    if (action === "close-drawer") {
      state.activeDrawer = null;
      renderDrawerOnly();
      renderTopbarOnly();
      return;
    }
    if (action === "open-drawer") {
      const drawer = target.getAttribute("data-drawer");
      if (drawer === "translation") initTransDraft();
      state.activeDrawer = state.activeDrawer === drawer ? null : drawer;
      renderDrawerOnly();
      renderTopbarOnly();
      if (state.activeDrawer === "chatbox") {
        requestAnimationFrame(() => document.getElementById("chat-orig-input")?.focus());
      }
      return;
    }
    if (action === "scroll-latest") {
      scrollToBottom(false);
      return;
    }
    if (action === "toggle-awake") {
      await setKeepAwake(!state.keepAwake);
      return;
    }
    if (action === "filter-lang") {
      prefs.targetFilter = target.getAttribute("data-lang") || "all";
      savePrefs();
      renderTopbarOnly();
      renderStageOnly();
      return;
    }
    if (action === "set-pref") {
      const key = target.getAttribute("data-key");
      const val = target.getAttribute("data-val");
      if (key && val) {
        prefs[key] = val;
        savePrefs();
        renderApp();
      }
      return;
    }
    if (action === "toggle-pref") {
      const key = target.getAttribute("data-key");
      if (key) {
        prefs[key] = !prefs[key];
        savePrefs();
        renderApp();
      }
      return;
    }
    if (action === "toggle-ruby") {
      prefs.rubyEnabled = !effectiveRubyEnabled();
      savePrefs();
      renderApp();
      return;
    }
    if (action === "set-ruby-script") {
      prefs.rubyScript = target.getAttribute("data-val") || "hiragana";
      savePrefs();
      renderApp();
      return;
    }
    if (action === "pin-key") {
      const key = target.getAttribute("data-key");
      state.pinError = "";
      if (key === "C") state.pinInput = "";
      else if (key === "⌫") state.pinInput = state.pinInput.slice(0, -1);
      else if (state.pinInput.length < 6 && /^\d$/.test(key || "")) {
        state.pinInput += key;
        if (state.pinInput.length === 6) {
          void submitPin();
          return;
        }
      }
      renderApp();
      return;
    }
    if (action === "translate-sub") {
      const id = Number(target.getAttribute("data-id"));
      if (!Number.isInteger(id)) return;
      state.translatingIds.add(id);
      renderStageOnly();
      try {
        const res = await apiFetch(`/api/v1/subtitles/${id}/translate`, { method: "POST", body: "{}" });
        if (!res.ok) {
          state.translatingIds.delete(id);
          renderStageOnly();
        }
      } catch {
        state.translatingIds.delete(id);
        renderStageOnly();
      }
      return;
    }
    if (action === "switch-session") {
      const mode = target.getAttribute("data-mode");
      const presetId = target.getAttribute("data-id");
      const body = mode === "preset" ? { mode: "preset", preset_id: presetId } : { mode: "global" };
      state.transBusy = true;
      state.transError = "";
      renderDrawerOnly();
      try {
        const res = await apiFetch("/api/v1/language-session", {
          method: "POST",
          body: JSON.stringify(body),
        });
        const data = await res.json();
        if (res.ok) {
          applyControlSnapshot(data);
          initTransDraft();
          showToast(t("savedToast"));
        } else {
          state.transError = data.detail || "Failed";
        }
      } catch {
        state.transError = t("disconnected");
      }
      state.transBusy = false;
      renderApp();
      return;
    }
    if (action === "set-trans-mode" && state.transDraft) {
      state.transDraft.translation_mode = target.getAttribute("data-val") || "automatic";
      renderDrawerOnly();
      return;
    }
    if (action === "toggle-trans-bool" && state.transDraft) {
      const key = target.getAttribute("data-key");
      if (key) state.transDraft[key] = !state.transDraft[key];
      renderDrawerOnly();
      return;
    }
    if (action === "add-target" && state.transDraft && state.translationState) {
      const group = target.getAttribute("data-group");
      const list = state.transDraft[group];
      if (Array.isArray(list) && list.length < 3) {
        const allLangs = state.translationState.supported_translation_languages || ["en", "zh-Hans", "ja"];
        const nextLang = allLangs.find((c) => !list.some((item) => item.target_language === c)) || "en";
        list.push({
          target_language: nextLang,
          use_default_model: true,
          backend: "api",
          profile_id: null,
          model: "",
          thinking_enabled: false,
        });
        renderDrawerOnly();
      }
      return;
    }
    if (action === "remove-target" && state.transDraft) {
      const group = target.getAttribute("data-group");
      const idx = Number(target.getAttribute("data-idx"));
      const list = state.transDraft[group];
      if (Array.isArray(list) && list.length > 1 && list[idx]) {
        list.splice(idx, 1);
        renderDrawerOnly();
      }
      return;
    }
    if (action === "commit-trans-settings" && state.transDraft && state.translationState) {
      state.transBusy = true;
      state.transError = "";
      renderDrawerOnly();
      const d = state.transDraft;
      const payload = {
        expected_revision: state.translationState.revision,
        translation_mode: d.translation_mode,
        speaker_targets: d.speaker_targets,
        microphone_targets: d.microphone_targets,
        osc_quick: {
          enabled: d.osc_enabled,
          preserve_original_text: d.osc_preserve_original,
          unitext_enabled: d.unitext_enabled,
        },
      };
      if (d.new_preset_name.trim()) {
        payload.save_as_preset_name = d.new_preset_name.trim();
      }
      try {
        const res = await apiFetch("/api/v1/translation-settings", {
          method: "PATCH",
          body: JSON.stringify(payload),
        });
        const data = await res.json();
        if (res.ok) {
          applyControlSnapshot(data);
          initTransDraft();
          showToast(t("savedToast"));
        } else if (res.status === 409 && data.code === "settings.stale") {
          await loadBootstrap();
          initTransDraft();
          state.transError = data.detail || "Settings updated on desktop; reloaded";
        } else {
          state.transError = data.detail || "Failed to save settings";
        }
      } catch {
        state.transError = t("disconnected");
      }
      state.transBusy = false;
      renderApp();
      return;
    }
    if (action === "set-chat-mode") {
      state.chatDraft.sendMode = target.getAttribute("data-val") || "bilingual";
      state.chatDraft.preview = null;
      renderDrawerOnly();
      scheduleChatPreview();
      return;
    }
    if (action === "chat-translate") {
      const d = state.chatDraft;
      if (!d.original.trim() || d.busy) return;
      d.busy = true;
      d.error = "";
      renderDrawerOnly();
      try {
        const res = await apiFetch("/api/v1/chatbox/translate", {
          method: "POST",
          body: JSON.stringify({
            text: d.original,
            target_language: d.targetLanguage || undefined,
          }),
        });
        const data = await res.json();
        if (res.ok) {
          d.translation = data.text || "";
          d.translationOrigin = { provider: data.provider || "api", model: data.model || null };
          if (data.target_language) d.targetLanguage = data.target_language;
        } else {
          d.error = data.detail || "Translation failed";
        }
      } catch {
        d.error = t("disconnected");
      }
      d.busy = false;
      renderDrawerOnly();
      scheduleChatPreview();
      return;
    }
    if (action === "chat-auto-send" || action === "chat-send-now") {
      const d = state.chatDraft;
      if (!d.original.trim() || d.busy) return;
      d.busy = true;
      d.error = "";
      renderDrawerOnly();
      const autoTranslate = action === "chat-auto-send";
      try {
        const res = await apiFetch("/api/v1/chatbox/send", {
          method: "POST",
          body: JSON.stringify({
            original: d.original,
            translation: d.sendMode === "original" ? null : (d.translation || null),
            translation_origin: d.translationOrigin,
            target_language: d.targetLanguage || null,
            send_mode: d.sendMode,
            output_target: d.outputTarget,
            auto_translate: autoTranslate,
          }),
        });
        const data = await res.json();
        if (res.ok) {
          d.recent.unshift({
            original: data.original || d.original,
            translation: data.translation || d.translation || "",
          });
          if (d.recent.length > 5) d.recent.length = 5;
          d.original = "";
          d.translation = "";
          d.translationOrigin = null;
          d.preview = null;
          state.activeDrawer = null;
          showToast(t("sentToast"));
          d.busy = false;
          renderApp();
          return;
        }
        d.error = data.detail || "Send failed";
      } catch {
        d.error = t("disconnected");
      }
      d.busy = false;
      renderDrawerOnly();
      return;
    }
    if (action === "load-recent-chat") {
      const idx = Number(target.getAttribute("data-idx"));
      const item = state.chatDraft.recent[idx];
      if (item) {
        state.chatDraft.original = item.original;
        state.chatDraft.translation = item.translation || "";
        renderDrawerOnly();
        scheduleChatPreview();
      }
      return;
    }
    if (action === "clear-unitext") {
      try {
        await apiFetch("/api/v1/chatbox/clear-unitext", { method: "POST", body: "{}" });
        showToast("UniText cleared");
      } catch { /* ignore */ }
    }
  });

  document.addEventListener("change", (event) => {
    const target = event.target;
    if (!(target instanceof HTMLSelectElement)) return;
    const action = target.getAttribute("data-action");
    if (action === "set-chat-lang") {
      state.chatDraft.targetLanguage = target.value;
      state.chatDraft.translation = "";
      renderDrawerOnly();
      return;
    }
    if (action === "change-target-lang" && state.transDraft) {
      const group = target.getAttribute("data-group");
      const idx = Number(target.getAttribute("data-idx"));
      if (state.transDraft[group] && state.transDraft[group][idx]) {
        state.transDraft[group][idx].target_language = target.value;
      }
      return;
    }
    if (action === "change-target-route" && state.transDraft && state.translationState) {
      const group = target.getAttribute("data-group");
      const idx = Number(target.getAttribute("data-idx"));
      const entry = state.transDraft[group] && state.transDraft[group][idx];
      if (!entry) return;
      const val = target.value;
      if (val === "__default__") {
        entry.use_default_model = true;
      } else if (val === "__plamo__") {
        entry.use_default_model = false;
        entry.backend = "plamo_local";
        entry.profile_id = null;
        entry.model = state.translationState.plamo_model_id || "plamo-3-translate-0.8b-q4_k_m";
        const plamoLangs = state.translationState.plamo_supported_languages || [];
        if (plamoLangs.length && !plamoLangs.includes(entry.target_language)) {
          entry.target_language = plamoLangs[0];
        }
      } else if (val.startsWith("profile:")) {
        const profId = val.slice("profile:".length);
        entry.use_default_model = false;
        entry.backend = "api";
        entry.profile_id = profId;
        const existingModel = (entry.model_by_profile && entry.model_by_profile[profId])
          || (state.translationState.default_model_selection && state.translationState.default_model_selection.profile_id === profId
            ? state.translationState.default_model_selection.model
            : "");
        if (existingModel) entry.model = existingModel;
      }
      renderDrawerOnly();
    }
  });

  // Mobile Soft Keyboard Viewport Adaptation & Screen Unlock Instant Reconnect
  if (window.visualViewport) {
    const syncViewport = () => {
      const vv = window.visualViewport;
      const offset = Math.max(0, window.innerHeight - (vv.height + vv.offsetTop));
      document.documentElement.style.setProperty("--vv-offset-bottom", `${Math.round(offset)}px`);
    };
    window.visualViewport.addEventListener("resize", syncViewport);
    window.visualViewport.addEventListener("scroll", syncViewport);
  }

  document.addEventListener("visibilitychange", () => {
    if (!document.hidden) {
      if (state.keepAwake && !wakeLockSentinel && navigator.wakeLock) {
        void navigator.wakeLock.request("screen").then((s) => { wakeLockSentinel = s; }).catch(() => undefined);
      }
      if (state.authenticated && (!ws || ws.readyState !== WebSocket.OPEN)) {
        wsBackoffMs = 500;
        connectWebSocket(true);
      }
    }
  });

  window.addEventListener("online", () => {
    if (state.authenticated && (!ws || ws.readyState !== WebSocket.OPEN)) {
      wsBackoffMs = 500;
      connectWebSocket(true);
    }
  });

  void boot();
})();
