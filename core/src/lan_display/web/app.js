(() => {
  "use strict";

  const STORAGE_KEY = "vrcs.lanDisplay.prefs.v1";
  const FOLLOW_TRANSLATION_VALUE = "__follow_translation__";
  const COMPANION_HEADERS = {
    "Content-Type": "application/json",
    "X-VRCS-Companion": "1",
  };
  const KANJI_OR_ITERATION_RE = /[\u3400-\u4DBF\u4E00-\u9FFF\uF900-\uFAFF々ヶヵ〆]/u;
  const JAPANESE_SCRIPT_RE = /[\u3041-\u3096\u309D-\u309E\u30A1-\u30FA\u30FD-\u30FE\u3400-\u4DBF\u4E00-\u9FFF\uF900-\uFAFF々ヶヵ〆]/u;

  const I18N = {
    "zh-CN": {
      statusCapturing: "实时采集中",
      statusStandby: "已连接 · 待机",
      statusMicMuted: "静音暂停",
      connecting: "连接中…",
      disconnected: "已断开 · 重连中",
      authTitle: "VRCS 局域网副屏",
      authHint: "请输入桌面端「设置 → 连接 → 局域网副屏」显示的 6 位访问码，或直接扫描二维码连接。",
      authKeyboardHint: "支持键盘直接输入数字，或 Ctrl+V 粘贴 6 位访问码",
      authInvalid: "访问码无效或已过期，请核对后重试",
      authRateLimited: "尝试过于频繁，请稍候一分钟再试",
      emptyTitle: "等待字幕与翻译",
      emptyHintCapturing: "语音采集中，收到对话后识别结果与译文将实时显示在此副屏。",
      emptyHintStandby: "已连接主机；当前尚未开启语音采集，在桌面端开始采集或发送消息后将实时同步。",
      emptyFilteredTitle: "当前筛选条件下暂无字幕",
      clearFiltersBtn: "重置筛选条件",
      enteredWorld: "已进入世界：{name}",
      loadOlder: "加载更早消息",
      loadingOlder: "加载中…",
      sharedTranslation: "合译 {count} 条",
      jumpLatest: "回到最新",
      copyBtnLabel: "复制",
      copySuccess: "已复制到剪贴板",
      copyFailed: "复制失败",
      filterToggleLabel: "音源与语言筛选",
      enterLandscapeBtn: "横向全屏模式",
      exitLandscapeBtn: "退出横向全屏",
      compactModeFit: "自动适配屏高",
      compactModeScroll: "连续滚动字幕",
      compactFontSize: "紧凑字幕字号",
      composerPlaceholder: "输入消息直接发送至 VRChat Chatbox…",
      expandComposer: "展开发送选项",
      collapseComposer: "收起发送选项",
      composerOptionsTitle: "发送与翻译选项",
      mutedBadge: "已静音",
      muteBlockedNotice: "当前 VRChat 处于静音状态，静音同步门控将暂缓发送 OSC 消息。",
      outputDisabledNotice: "主机尚未启用 OSC 或 UniText 输出，启用后即可发送。",
      viewDrawerTitle: "副屏显示与排版",
      transDrawerTitle: "翻译与语言快捷控制",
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
      keepAwakeHint: "防止使用途中屏幕自动休眠锁屏",
      showPartials: "显示实时识别与流式译文",
      rubyTitle: "日语假名注音",
      scriptHiragana: "平假名",
      scriptKatakana: "片假名",
      scriptRomaji: "罗马音",
      sourceFilter: "本机显示音源",
      langFilterTitle: "显示译文语种",
      srcSpeaker: "他人语音",
      srcMic: "我的麦克风",
      srcChatbox: "Chatbox",
      langAll: "全部译文",
      globalPreset: "全局默认",
      presetsTitle: "一键切换语言预设（即时生效）",
      savePresetPlaceholder: "可选：输入名称另存为新预设…",
      savePresetBtn: "另存预设",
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
      searchPlaceholder: "搜索语言…",
      searchEmpty: "无匹配项",
      modelInputPlaceholder: "输入模型名称（必填）…",
      oscQuickTitle: "OSC / UniText 自动输出",
      oscEnable: "自动发送麦克风字幕至 OSC",
      oscPreserveOrig: "OSC 发送保留原文（双语）",
      unitextEnable: "启用 Avatar UniText 输出",
      applySettings: "保存并应用翻译设置",
      applying: "应用中…",
      savedToast: "设置已同步生效",
      translateBtn: "翻译",
      translating: "翻译中",
      transFailed: "翻译失败",
      retryBtn: "重试",
      sendModeOrig: "仅原文",
      sendModeTrans: "仅译文",
      sendModeBilingual: "双语",
      outOsc: "OSC",
      outUnitext: "UniText",
      outBoth: "同时",
      followTransSettings: "跟随翻译设置",
      previewTransBtn: "生成译文",
      transFieldLabel: "译文内容（可手动微调）",
      transStaleTag: "原文已改 · 发送时重译",
      chatTransPlaceholder: "发送时自动翻译；也可点击上方提前生成并微调…",
      previewHeading: "发送格式预览",
      previewPending: "发送时将自动翻译并按主机格式拼装",
      previewEmpty: "输入文本后可预览最终发送内容",
      splitBadge: "分 {count} 段发送",
      truncatedBadge: "超长截断",
      overLimitHint: "超出 {limit} 字符限制，请精简内容",
      sendBtnLabel: "发送消息",
      clearUnitextBtn: "清空 UniText",
      unitextClearedToast: "已清空 UniText",
      sentToast: "已发送至 VRChat",
      recentSent: "快捷重发",
      me: "我",
      speakerFallback: "说话人",
      trackFallback: "音轨",
      uiLang: "界面语言",
    },
    "zh-Hant": {
      statusCapturing: "即時擷取中",
      statusStandby: "已連線 · 待機",
      statusMicMuted: "靜音暫停",
      connecting: "連線中…",
      disconnected: "已中斷 · 重連中",
      authTitle: "VRCS 區域網路副螢幕",
      authHint: "請輸入桌面端「設定 → 連線 → 區域網路副螢幕」顯示的 6 位數存取碼，或直接掃描 QR Code。",
      authKeyboardHint: "支援鍵盤直接輸入數字，或貼上 6 位數存取碼",
      authInvalid: "存取碼無效或已過期，請確認後重試",
      authRateLimited: "嘗試過於頻繁，請稍候一分鐘再試",
      emptyTitle: "等待字幕與翻譯",
      emptyHintCapturing: "語音擷取中，收到對話後辨識結果與譯文將即時顯示於此副螢幕。",
      emptyHintStandby: "已連線主機；目前尚未開啟語音擷取，在桌面端開始擷取或傳送訊息後將即時同步。",
      emptyFilteredTitle: "目前篩選條件下暫無字幕",
      clearFiltersBtn: "重設篩選條件",
      enteredWorld: "已進入世界：{name}",
      loadOlder: "載入更早訊息",
      loadingOlder: "載入中…",
      sharedTranslation: "合譯 {count} 則",
      jumpLatest: "回到最新",
      copyBtnLabel: "複製",
      copySuccess: "已複製到剪貼簿",
      copyFailed: "複製失敗",
      filterToggleLabel: "音源與語言篩選",
      enterLandscapeBtn: "橫向全螢幕模式",
      exitLandscapeBtn: "退出橫向全螢幕",
      compactModeFit: "自動適配螢幕",
      compactModeScroll: "連續捲動字幕",
      compactFontSize: "緊湊字幕字級",
      composerPlaceholder: "輸入訊息直接傳送至 VRChat Chatbox…",
      expandComposer: "展開傳送選項",
      collapseComposer: "收合傳送選項",
      composerOptionsTitle: "傳送與翻譯選項",
      mutedBadge: "已靜音",
      muteBlockedNotice: "目前 VRChat 處於靜音狀態，靜音同步門控將暫緩傳送 OSC 訊息。",
      outputDisabledNotice: "主機尚未啟用 OSC 或 UniText 輸出，啟用後即可傳送。",
      viewDrawerTitle: "副螢幕顯示與排版",
      transDrawerTitle: "翻譯與語言快捷控制",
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
      keepAwakeHint: "防止使用途中螢幕自動休眠鎖定",
      showPartials: "顯示即時辨識與串流譯文",
      rubyTitle: "日語假名注音",
      scriptHiragana: "平假名",
      scriptKatakana: "片假名",
      scriptRomaji: "羅馬音",
      sourceFilter: "本機顯示音源",
      langFilterTitle: "顯示譯文語種",
      srcSpeaker: "他人語音",
      srcMic: "我的麥克風",
      srcChatbox: "Chatbox",
      langAll: "全部譯文",
      globalPreset: "全域預設",
      presetsTitle: "一鍵切換語言預設（即時生效）",
      savePresetPlaceholder: "可選：輸入名稱另存為新預設…",
      savePresetBtn: "另存預設",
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
      searchPlaceholder: "搜尋語言…",
      searchEmpty: "無符合項目",
      modelInputPlaceholder: "輸入模型名稱（必填）…",
      oscQuickTitle: "OSC / UniText 自動輸出",
      oscEnable: "自動傳送麥克風字幕至 OSC",
      oscPreserveOrig: "OSC 傳送保留原文（雙語）",
      unitextEnable: "啟用 Avatar UniText 輸出",
      applySettings: "儲存並套用翻譯設定",
      applying: "套用中…",
      savedToast: "設定已同步生效",
      translateBtn: "翻譯",
      translating: "翻譯中",
      transFailed: "翻譯失敗",
      retryBtn: "重試",
      sendModeOrig: "僅原文",
      sendModeTrans: "僅譯文",
      sendModeBilingual: "雙語",
      outOsc: "OSC",
      outUnitext: "UniText",
      outBoth: "同時",
      followTransSettings: "跟隨翻譯設定",
      previewTransBtn: "產生譯文",
      transFieldLabel: "譯文內容（可手動微調）",
      transStaleTag: "原文已改 · 傳送時重譯",
      chatTransPlaceholder: "傳送時自動翻譯；也可點擊上方提前產生並微調…",
      previewHeading: "傳送格式預覽",
      previewPending: "傳送時將自動翻譯並依主機格式組裝",
      previewEmpty: "輸入文字後可預覽最終傳送內容",
      splitBadge: "分 {count} 段傳送",
      truncatedBadge: "超長截斷",
      overLimitHint: "超出 {limit} 字元上限，請精簡內容",
      sendBtnLabel: "傳送訊息",
      clearUnitextBtn: "清空 UniText",
      unitextClearedToast: "已清空 UniText",
      sentToast: "已傳送至 VRChat",
      recentSent: "快捷重發",
      me: "我",
      speakerFallback: "說話者",
      trackFallback: "音軌",
      uiLang: "介面語言",
    },
    "ja-JP": {
      statusCapturing: "音声認識中",
      statusStandby: "接続済 · 待機中",
      statusMicMuted: "ミュート一時停止",
      connecting: "接続中…",
      disconnected: "切断 · 再接続中",
      authTitle: "VRCS LAN サブ画面",
      authHint: "デスクトップ版「設定 → 接続 → LAN サブ画面」の6桁アクセスコードを入力するか、QRコードを読み取ってください。",
      authKeyboardHint: "キーボードの数字入力または6桁コードの貼り付けに対応",
      authInvalid: "アクセスコードが無効または期限切れです",
      authRateLimited: "試行回数が多すぎます。しばらくしてから再試行してください",
      emptyTitle: "字幕と翻訳を待機中",
      emptyHintCapturing: "音声キャプチャ中です。会話が始まると認識結果と翻訳がリアルタイムに表示されます。",
      emptyHintStandby: "ホストに接続済みです。デスクトップ側でキャプチャを開始すると字幕が同期されます。",
      emptyFilteredTitle: "現在のフィルターに一致する字幕がありません",
      clearFiltersBtn: "フィルターをリセット",
      enteredWorld: "ワールドに入室：{name}",
      loadOlder: "過去のメッセージを読み込む",
      loadingOlder: "読み込み中…",
      sharedTranslation: "まとめ翻訳 ({count}件)",
      jumpLatest: "最新へ移動",
      copyBtnLabel: "コピー",
      copySuccess: "コピーしました",
      copyFailed: "コピーに失敗しました",
      filterToggleLabel: "ソース・言語フィルター",
      enterLandscapeBtn: "横画面フルスクリーン",
      exitLandscapeBtn: "フルスクリーン終了",
      compactModeFit: "画面フィット表示",
      compactModeScroll: "スクロール表示",
      compactFontSize: "字幕フォントサイズ",
      composerPlaceholder: "VRChat Chatbox に直接入力して送信…",
      expandComposer: "送信オプションを開く",
      collapseComposer: "送信オプションを閉じる",
      composerOptionsTitle: "送信・翻訳オプション",
      mutedBadge: "ミュート中",
      muteBlockedNotice: "現在 VRChat がミュート中のため、ミュート同期により OSC 送信が保留されます。",
      outputDisabledNotice: "ホスト側で OSC または UniText 出力が無効になっています。",
      viewDrawerTitle: "サブ画面の表示設定",
      transDrawerTitle: "翻訳・言語クイック設定",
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
      keepAwakeHint: "使用中の画面スリープを防止します",
      showPartials: "途中認識とストリーミング翻訳を表示",
      rubyTitle: "日本語ルビ（ふりがな）",
      scriptHiragana: "ひらがな",
      scriptKatakana: "カタカナ",
      scriptRomaji: "ローマ字",
      sourceFilter: "表示する音声ソース",
      langFilterTitle: "表示する翻訳言語",
      srcSpeaker: "相手の音声",
      srcMic: "自分のマイク",
      srcChatbox: "Chatbox",
      langAll: "すべて",
      globalPreset: "全体設定",
      presetsTitle: "言語プリセット切替（即時反映）",
      savePresetPlaceholder: "任意：新規プリセット名を入力…",
      savePresetBtn: "プリセット保存",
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
      searchPlaceholder: "言語を検索…",
      searchEmpty: "一致する項目がありません",
      modelInputPlaceholder: "モデル名を入力（必須）…",
      oscQuickTitle: "OSC / UniText 自動出力",
      oscEnable: "マイク字幕を OSC に自動送信",
      oscPreserveOrig: "原文も一緒に送信（二ヶ国語）",
      unitextEnable: "Avatar UniText 出力を有効化",
      applySettings: "翻訳設定を保存して適用",
      applying: "適用中…",
      savedToast: "設定を反映しました",
      translateBtn: "翻訳",
      translating: "翻訳中",
      transFailed: "翻訳失敗",
      retryBtn: "再試行",
      sendModeOrig: "原文のみ",
      sendModeTrans: "翻訳のみ",
      sendModeBilingual: "二ヶ国語",
      outOsc: "OSC",
      outUnitext: "UniText",
      outBoth: "両方",
      followTransSettings: "翻訳設定に追従",
      previewTransBtn: "翻訳を生成",
      transFieldLabel: "翻訳テキスト（編集可能）",
      transStaleTag: "原文変更済 · 送信時に再翻訳",
      chatTransPlaceholder: "送信時に自動翻訳されます（事前生成・編集も可能）…",
      previewHeading: "送信プレビュー",
      previewPending: "送信時に自動翻訳されます",
      previewEmpty: "テキストを入力すると送信形式をプレビューします",
      splitBadge: "{count}回に分割送信",
      truncatedBadge: "切り詰め",
      overLimitHint: "{limit}文字の上限を超えています",
      sendBtnLabel: "送信",
      clearUnitextBtn: "UniText 消去",
      unitextClearedToast: "UniText を消去しました",
      sentToast: "VRChat に送信しました",
      recentSent: "最近の送信",
      me: "自分",
      speakerFallback: "話者",
      trackFallback: "トラック",
      uiLang: "表示言語",
    },
    "en-US": {
      statusCapturing: "Capturing",
      statusStandby: "Connected · Idle",
      statusMicMuted: "Mic Paused",
      connecting: "Connecting…",
      disconnected: "Reconnecting…",
      authTitle: "VRCS LAN Companion",
      authHint: "Enter the 6-digit access code shown in VRCS Desktop (Settings → Connections → LAN Secondary Screen) or scan the QR code.",
      authKeyboardHint: "Type digits on your keyboard or paste the 6-digit access code",
      authInvalid: "Invalid or expired access code",
      authRateLimited: "Too many attempts; please wait a minute",
      emptyTitle: "Waiting for Subtitles",
      emptyHintCapturing: "Audio capture is active. Speech transcripts and translations will appear here live.",
      emptyHintStandby: "Connected to host. Start audio capture in VRCS Desktop to stream live subtitles here.",
      emptyFilteredTitle: "No subtitles match active filters",
      clearFiltersBtn: "Reset Filters",
      enteredWorld: "Entered world: {name}",
      loadOlder: "Load older messages",
      loadingOlder: "Loading…",
      sharedTranslation: "Combined ({count})",
      jumpLatest: "Latest",
      copyBtnLabel: "Copy",
      copySuccess: "Copied to clipboard",
      copyFailed: "Copy failed",
      filterToggleLabel: "Filter sources & languages",
      enterLandscapeBtn: "Landscape Fullscreen",
      exitLandscapeBtn: "Exit Fullscreen",
      compactModeFit: "Auto-fit Screen",
      compactModeScroll: "Scrollable Stream",
      compactFontSize: "Caption Font Size",
      composerPlaceholder: "Type a message for VRChat Chatbox…",
      expandComposer: "Expand send options",
      collapseComposer: "Collapse send options",
      composerOptionsTitle: "Send & Translation Options",
      mutedBadge: "Muted",
      muteBlockedNotice: "VRChat is currently muted; mute-sync gating will block OSC Chatbox delivery.",
      outputDisabledNotice: "Enable OSC or UniText on the host before sending messages.",
      viewDrawerTitle: "Display & Appearance",
      transDrawerTitle: "Translation & Language",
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
      keepAwakeHint: "Prevent the screen from sleeping while active",
      showPartials: "Show live speech & streaming partials",
      rubyTitle: "Japanese Furigana (Ruby)",
      scriptHiragana: "Hiragana",
      scriptKatakana: "Katakana",
      scriptRomaji: "Romaji",
      sourceFilter: "Visible Sources",
      langFilterTitle: "Target Languages",
      srcSpeaker: "Others",
      srcMic: "My Mic",
      srcChatbox: "Chatbox",
      langAll: "All Languages",
      globalPreset: "Global Default",
      presetsTitle: "Quick Language Presets",
      savePresetPlaceholder: "Optional: save as new preset name…",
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
      searchPlaceholder: "Search languages…",
      searchEmpty: "No matches",
      modelInputPlaceholder: "Model ID (required)…",
      oscQuickTitle: "OSC / UniText Output",
      oscEnable: "Auto-send mic captions to OSC",
      oscPreserveOrig: "Include original text (Bilingual)",
      unitextEnable: "Enable Avatar UniText output",
      applySettings: "Save & Apply Settings",
      applying: "Applying…",
      savedToast: "Settings applied",
      translateBtn: "Translate",
      translating: "Translating",
      transFailed: "Translation failed",
      retryBtn: "Retry",
      sendModeOrig: "Original",
      sendModeTrans: "Translation",
      sendModeBilingual: "Bilingual",
      outOsc: "OSC",
      outUnitext: "UniText",
      outBoth: "Both",
      followTransSettings: "Follow translation",
      previewTransBtn: "Translate",
      transFieldLabel: "Translation (editable)",
      transStaleTag: "Outdated · Re-translates on send",
      chatTransPlaceholder: "Auto-translated on send, or generate above to edit…",
      previewHeading: "Send Preview",
      previewPending: "Translation will be generated automatically on send",
      previewEmpty: "Enter a message to preview formatted output",
      splitBadge: "Split ({count})",
      truncatedBadge: "Truncated",
      overLimitHint: "Exceeds {limit} characters; shorten message",
      sendBtnLabel: "Send message",
      clearUnitextBtn: "Clear UniText",
      unitextClearedToast: "UniText cleared",
      sentToast: "Sent to VRChat",
      recentSent: "Recent",
      me: "Me",
      speakerFallback: "Speaker",
      trackFallback: "Track",
      uiLang: "UI Language",
    },
  };

  const LANG_NAMES = {
    "zh-Hans": "简体中文",
    "zh-Hant": "繁體中文",
    "zh": "中文",
    "en": "English",
    "ja": "日本語",
    "ko": "한국어",
    "ru": "Русский",
    "fr": "Français",
    "de": "Deutsch",
    "es": "Español",
    "pt-BR": "Português (BR)",
    "pt": "Português",
    "it": "Italiano",
    "th": "ไทย",
    "vi": "Tiếng Việt",
    "id": "Bahasa Indonesia",
    "ar": "العربية",
    "tr": "Türkçe",
  };

  const ICONS = {
    speaker: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><polygon points="11 5 6 9 2 9 2 15 6 15 11 19 11 5"/><path d="M15.54 8.46a5 5 0 0 1 0 7.07"/><path d="M19.07 4.93a10 10 0 0 1 0 14.14"/></svg>',
    mic: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M12 2a3 3 0 0 0-3 3v7a3 3 0 0 0 6 0V5a3 3 0 0 0-3-3Z"/><path d="M19 10v2a7 7 0 0 1-14 0v-2"/><line x1="12" x2="12" y1="19" y2="22"/></svg>',
    chatbox: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2z"/></svg>',
    globe: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><circle cx="12" cy="12" r="10"/><path d="M12 2a14.5 14.5 0 0 0 0 20 14.5 14.5 0 0 0 0-20"/><path d="M2 12h20"/></svg>',
    languages: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="m5 8 6 6"/><path d="m4 14 6-6 2-3"/><path d="M2 5h12"/><path d="M7 2h1"/><path d="m22 22-5-10-5 10"/><path d="M14 18h6"/></svg>',
    sliders: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><line x1="4" x2="21" y1="21" y2="21"/><line x1="4" x2="21" y1="14" y2="14"/><line x1="4" x2="21" y1="7" y2="7"/><circle cx="9" cy="7" r="2"/><circle cx="16" cy="14" r="2"/><circle cx="11" cy="21" r="2"/></svg>',
    filter: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><polygon points="22 3 2 3 10 12.46 10 19 14 21 14 12.46 22 3"/></svg>',
    awake: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><rect width="16" height="12" x="4" y="4" rx="2"/><path d="M8 20h8"/><path d="M12 16v4"/></svg>',
    send: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="m22 2-7 20-4-9-9-4Z"/><path d="M22 2 11 13"/></svg>',
    spinner: '<svg class="spinning" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" aria-hidden="true"><path d="M21 12a9 9 0 1 1-6.219-8.56"/></svg>',
    chevronUp: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="m18 15-6-6-6 6"/></svg>',
    chevronDown: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="m6 9 6 6 6-6"/></svg>',
    down: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M12 5v14"/><path d="m19 12-7 7-7-7"/></svg>',
    copy: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><rect width="14" height="14" x="8" y="8" rx="2" ry="2"/><path d="M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2"/></svg>',
    check: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.3" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M20 6 9 17l-5-5"/></svg>',
    search: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><circle cx="11" cy="11" r="8"/><path d="m21 21-4.3-4.3"/></svg>',
    maximize: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><polyline points="15 3 21 3 21 9"/><polyline points="9 21 3 21 3 15"/><line x1="21" x2="14" y1="3" y2="10"/><line x1="3" x2="10" y1="21" y2="14"/></svg>',
    minimize: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><polyline points="4 14 10 14 10 20"/><polyline points="20 10 14 10 14 4"/><line x1="14" x2="21" y1="10" y2="3"/><line x1="3" x2="10" y1="21" y2="14"/></svg>',
    fitRows: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><rect width="18" height="14" x="3" y="5" rx="2"/><path d="M7 10h10"/><path d="M9 14h6"/></svg>',
    scrollText: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M15 12h-5"/><path d="M15 8h-5"/><path d="M19 17V5a2 2 0 0 0-2-2H4"/><path d="M8 21h12a2 2 0 0 0 2-2v-1a1 1 0 0 0-1-1H11a1 1 0 0 0-1 1v1a2 2 0 1 1-4 0V5a2 2 0 1 0-4 0v2a1 1 0 0 0 1 1h3"/></svg>',
    close: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M18 6 6 18"/><path d="m6 6 12 12"/></svg>',
  };

  function detectDefaultLocale() {
    const nav = (navigator.language || "zh-CN").toLowerCase();
    if (nav.startsWith("ja")) return "ja-JP";
    if (nav.includes("hant") || nav.includes("tw") || nav.includes("hk") || nav.includes("mo")) return "zh-Hant";
    if (nav.startsWith("zh")) return "zh-CN";
    return "en-US";
  }

  const COMPACT_FONT_MIN = 14;
  const COMPACT_FONT_MAX = 64;
  const COMPACT_FONT_DEFAULT = 26;

  function normalizeCompactFontSize(size) {
    const n = Number(size);
    if (!Number.isFinite(n)) return COMPACT_FONT_DEFAULT;
    return Math.max(COMPACT_FONT_MIN, Math.min(COMPACT_FONT_MAX, Math.round(n)));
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
        compactFontSize: normalizeCompactFontSize(parsed.compactFontSize),
        compactScrollMode: parsed.compactScrollMode === "scroll" ? "scroll" : "fit",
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
        compactFontSize: COMPACT_FONT_DEFAULT,
        compactScrollMode: "fit",
      };
    }
  }

  const prefs = loadPrefs();
  function savePrefs() {
    try { localStorage.setItem(STORAGE_KEY, JSON.stringify(prefs)); } catch { /* ignore */ }
  }
  function t(key, vars) {
    let str = (I18N[prefs.locale] && I18N[prefs.locale][key]) || I18N["en-US"][key] || key;
    if (vars) {
      for (const [k, v] of Object.entries(vars)) {
        str = str.replace(`{${k}}`, String(v));
      }
    }
    return str;
  }
  function langLabel(code) {
    return LANG_NAMES[code] || code;
  }
  function contentLanguageTag(code) {
    if (!code) return "";
    const trimmed = String(code).trim();
    if (!trimmed || ["auto", "und", "unknown"].includes(trimmed.toLowerCase())) return "";
    return trimmed.replaceAll("_", "-");
  }
  function isImeComposing(ev) {
    return Boolean(ev.isComposing || ev.keyCode === 229);
  }
  function escapeHtml(str) {
    return String(str ?? "")
      .replace(/&/g, "&amp;")
      .replace(/</g, "&lt;")
      .replace(/>/g, "&gt;")
      .replace(/"/g, "&quot;");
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
    captureState: {
      capture_requested: false,
      capture_running: false,
      microphone_capture_state: "stopped",
    },
    conversationId: null,
    subtitles: [],
    hasMoreHistory: false,
    nextBeforeId: null,
    loadingOlder: false,
    partials: new Map(), // `${source}:${uid}` -> partial entry
    translationPartials: new Map(), // subtitle_id -> Map<target_language, text>
    translatingIds: new Set(),
    failedTranslations: new Map(), // subtitle_id -> Set<target_language>
    copiedSubId: null,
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
    activePanel: null, // "view" | "translation" | null
    filterMenuOpen: false,
    composerDetailsOpen: false,
    openDropdown: null, // { id: string, query: string } | null
    landscapeMode: false,
    compactChatboxOpen: false,
    compactFontOpen: false,
    compactHeaderIdle: false,
    compactPinnedBottom: true,
    compactSelectionFrozen: false,
    pinnedBottom: true,
    unreadCount: 0,
    keepAwake: false,
    toast: null, // { text, tone }
    chatDraft: {
      initialized: false,
      original: "",
      translation: "",
      translationOrigin: null,
      sourceLanguage: null,
      followTranslationSettings: true,
      customTargetLanguage: "en",
      sendMode: "bilingual",
      outputTarget: "both",
      overflowPolicy: "split",
      translationBasis: null, // { original, targetLanguage } | null
      preview: null,
      busyStage: null, // "translate" | "send" | null
      error: "",
      recent: [],
    },
    transDraft: null,
    transBusy: false,
    transError: "",
  };

  // Incremental DOM Shell & Stage Tracking
  let shellMode = null; // "loading" | "auth" | "main"
  const renderedBubbles = new Map(); // key -> { el: HTMLElement, sig: string }
  const animateNewKeys = new Set();

  // Japanese Ruby Engine (Language-Gated, Prefix-Stitched, Zero-Reflow)
  const rubyCache = new Map(); // cacheKey -> RubyAnnotation
  const rubyPending = new Map(); // cacheKey -> RubyRequestItem
  const rubyStreamPrev = new Map(); // streamId -> { text, script, revision, annotation }
  let rubyServerRevision = null;
  let rubyTimer = null;

  function classifyExplicitRubyLanguage(tag) {
    if (!tag) return null;
    const trimmed = String(tag).trim().toLowerCase();
    if (!trimmed || ["auto", "und", "unknown", "mul", "zxx"].includes(trimmed)) return null;
    const base = trimmed.replaceAll("_", "-").split("-")[0] || "";
    if (!base) return null;
    return base === "ja" ? "ja" : "other";
  }

  function isSingleJaLanguageList(list) {
    if (!Array.isArray(list) || list.length !== 1) return false;
    const tag = String(list[0] || "").trim().toLowerCase().replaceAll("_", "-");
    return tag === "ja" || tag.startsWith("ja-");
  }

  function computeSubtitleRubyHint(source, translations) {
    if (Array.isArray(translations) && translations.length > 0) {
      const explicit = translations
        .map((tr) => classifyExplicitRubyLanguage(tr.source_language))
        .filter((x) => x !== null);
      if (explicit.length > 0) {
        return explicit.every((x) => x === "ja") ? "ja" : null;
      }
    }
    const ts = state.translationState;
    if (!ts) return null;
    if (source === "microphone") {
      return isSingleJaLanguageList(ts.microphone_recognition_languages) ? "ja" : null;
    }
    if (!source || source === "speaker") {
      return isSingleJaLanguageList(ts.speaker_recognition_languages) ? "ja" : null;
    }
    return null;
  }

  function effectiveRubyEnabled() {
    if (!state.ruby.dictionary_ready) return false;
    if (prefs.rubyEnabled !== null) return prefs.rubyEnabled;
    return Boolean(state.ruby.enabled && state.ruby.surface_enabled);
  }

  function effectiveRubyScript() {
    return prefs.rubyScript || state.ruby.script || "hiragana";
  }

  function mayContainJapaneseRuby(text, script, language) {
    if (!text || !text.trim() || text.length > 1900) return false;
    if (classifyExplicitRubyLanguage(language) === "other") return false;
    return script === "romaji_hepburn"
      ? JAPANESE_SCRIPT_RE.test(text)
      : KANJI_OR_ITERATION_RE.test(text);
  }

  function shouldReserveRubyLine(text, script, language, languageHint) {
    if (!text || !text.trim() || text.length > 1900) return false;
    const explicit = classifyExplicitRubyLanguage(language);
    if (explicit === "other") return false;
    if (explicit === "ja") return true;
    if (mayContainJapaneseRuby(text, script, language)) return true;
    if (languageHint === "ja" && JAPANESE_SCRIPT_RE.test(text)) return true;
    return false;
  }

  function stitchPrefixRubyAnnotation(prevAnnotation, nextText) {
    if (!prevAnnotation || !prevAnnotation.has_ruby || !Array.isArray(prevAnnotation.runs) || !nextText) {
      return null;
    }
    const stitched = [];
    let pos = 0;
    let keptRuby = false;

    for (const run of prevAnnotation.runs) {
      if (pos >= nextText.length) break;
      if (run.k === "ruby") {
        if (nextText.startsWith(run.b, pos)) {
          stitched.push(run);
          pos += run.b.length;
          keptRuby = true;
        } else {
          break;
        }
      } else if (nextText.startsWith(run.t, pos)) {
        stitched.push(run);
        pos += run.t.length;
      } else {
        let common = 0;
        const maxCommon = Math.min(run.t.length, nextText.length - pos);
        while (common < maxCommon && run.t.charCodeAt(common) === nextText.charCodeAt(pos + common)) {
          common += 1;
        }
        if (common > 0) {
          const prevCode = run.t.charCodeAt(common - 1);
          if (prevCode >= 0xd800 && prevCode <= 0xdbff) common -= 1;
        }
        if (common > 0) {
          stitched.push({ k: "plain", t: run.t.slice(0, common) });
          pos += common;
        }
        break;
      }
    }
    if (!keptRuby) return null;
    if (pos < nextText.length) {
      const tail = nextText.slice(pos);
      const last = stitched[stitched.length - 1];
      if (last && last.k === "plain") {
        stitched[stitched.length - 1] = { k: "plain", t: last.t + tail };
      } else {
        stitched.push({ k: "plain", t: tail });
      }
    }
    return { has_ruby: true, runs: stitched };
  }

  function buildRubyCacheKey(text, script, language, languageHint) {
    return `${script}\u0000${language || ""}\u0000${languageHint || ""}\u0000${text}`;
  }

  function resolveRubyAnnotation(text, language, languageHint, streamKey) {
    if (!effectiveRubyEnabled()) return { runs: null, reserved: false, sigToken: "off" };
    const script = effectiveRubyScript();
    const reserved = shouldReserveRubyLine(text, script, language, languageHint);
    if (!mayContainJapaneseRuby(text, script, language)) {
      return { runs: null, reserved, sigToken: reserved ? "res" : "none" };
    }
    const cacheKey = buildRubyCacheKey(text, script, language, languageHint);
    if (rubyCache.has(cacheKey)) {
      const hit = rubyCache.get(cacheKey);
      rubyCache.delete(cacheKey);
      rubyCache.set(cacheKey, hit);
      if (streamKey && hit && hit.has_ruby) {
        rubyStreamPrev.set(streamKey, {
          text,
          script,
          revision: rubyServerRevision,
          annotation: hit,
        });
      }
      const runs = hit && hit.has_ruby ? hit.runs : null;
      return {
        runs,
        reserved: Boolean(!runs && reserved),
        sigToken: runs ? `hit:${rubyServerRevision || 0}:${text.length}` : (reserved ? "res" : "plain"),
      };
    }
    if (!rubyPending.has(cacheKey)) {
      rubyPending.set(cacheKey, {
        text,
        language: language || undefined,
        language_hint: languageHint || undefined,
        script_override: script,
      });
      scheduleRubyFlush();
    }
    if (streamKey && rubyStreamPrev.has(streamKey)) {
      const prev = rubyStreamPrev.get(streamKey);
      if (prev.script === script && prev.revision === rubyServerRevision) {
        const stitched = stitchPrefixRubyAnnotation(prev.annotation, text);
        if (stitched && stitched.has_ruby) {
          return {
            runs: stitched.runs,
            reserved: false,
            sigToken: `stitch:${prev.text.length}:${text.length}`,
          };
        }
      }
    }
    return { runs: null, reserved, sigToken: reserved ? "wait-res" : "wait" };
  }

  function scheduleRubyFlush() {
    if (rubyTimer !== null) return;
    rubyTimer = window.setTimeout(async () => {
      rubyTimer = null;
      if (!rubyPending.size || !effectiveRubyEnabled()) {
        rubyPending.clear();
        return;
      }
      const batchEntries = Array.from(rubyPending.entries()).slice(0, 28);
      batchEntries.forEach(([k]) => rubyPending.delete(k));
      try {
        const res = await apiFetch("/api/v1/ruby", {
          method: "POST",
          body: JSON.stringify({ items: batchEntries.map(([, item]) => item) }),
        });
        if (res.ok) {
          const data = await res.json();
          if (data.revision != null && rubyServerRevision !== null && rubyServerRevision !== data.revision) {
            rubyCache.clear();
            rubyStreamPrev.clear();
          }
          if (data.revision != null) rubyServerRevision = data.revision;
          if (data.dictionary_ready && Array.isArray(data.results)) {
            batchEntries.forEach(([cacheKey], idx) => {
              const ann = data.results[idx] || { has_ruby: false, runs: [] };
              if (rubyCache.size >= 800) {
                const oldest = rubyCache.keys().next().value;
                if (oldest !== undefined) rubyCache.delete(oldest);
              }
              rubyCache.set(cacheKey, ann);
            });
            syncStage();
          }
        }
      } catch { /* ignore transient network error */ }
      if (rubyPending.size > 0) scheduleRubyFlush();
    }, 65);
  }

  function renderTextWithOptionalRuby(text, language, languageHint, streamKey) {
    const resolved = resolveRubyAnnotation(text, language, languageHint, streamKey);
    if (!Array.isArray(resolved.runs) || !resolved.runs.length) {
      return {
        html: escapeHtml(text),
        cls: resolved.reserved ? "vrcs-ruby-reserved" : "",
        sigToken: resolved.sigToken,
      };
    }
    const html = resolved.runs
      .map((run) => (run.k === "ruby"
        ? `<ruby class="vrcs-ruby">${escapeHtml(run.b)}<rt aria-hidden="true">${escapeHtml(run.r)}</rt></ruby>`
        : escapeHtml(run.t)))
      .join("");
    return { html, cls: "has-ruby", sigToken: resolved.sigToken };
  }

  // Universal Clipboard Copy (HTTPS Clipboard API + HTTP LAN Textarea Fallback)
  async function copyTextUniversal(text) {
    if (!text) return false;
    if (navigator.clipboard && typeof navigator.clipboard.writeText === "function") {
      try {
        await navigator.clipboard.writeText(text);
        return true;
      } catch { /* fall back for non-HTTPS LAN origin */ }
    }
    try {
      const active = document.activeElement;
      const ta = document.createElement("textarea");
      ta.value = text;
      ta.setAttribute("readonly", "");
      ta.style.position = "fixed";
      ta.style.top = "-9999px";
      ta.style.left = "-9999px";
      ta.style.opacity = "0";
      document.body.appendChild(ta);
      ta.focus();
      ta.select();
      ta.setSelectionRange(0, text.length);
      const ok = document.execCommand("copy");
      document.body.removeChild(ta);
      if (active && typeof active.focus === "function") active.focus();
      return ok;
    } catch {
      return false;
    }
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
      syncTopbar();
      syncPanel();
      return;
    }
    if (navigator.wakeLock && typeof navigator.wakeLock.request === "function") {
      try {
        wakeLockSentinel = await navigator.wakeLock.request("screen");
        wakeLockSentinel.addEventListener("release", () => {
          wakeLockSentinel = null;
        });
        state.keepAwake = true;
        syncTopbar();
        syncPanel();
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
    syncTopbar();
    syncPanel();
  }

  function applyThemeAndScale() {
    const root = document.documentElement;
    root.setAttribute("data-theme", prefs.theme);
    root.setAttribute("data-scale", prefs.scale);
    root.setAttribute("lang", prefs.locale);
    root.style.setProperty("--vrcs-ruby-scale", String(state.ruby.font_scale || 0.55));
    const cSize = normalizeCompactFontSize(prefs.compactFontSize);
    root.style.setProperty("--compact-primary-size", `${cSize}px`);
    root.style.setProperty("--compact-secondary-size", `${Math.round(cSize * 0.86)}px`);
    const appRoot = document.getElementById("app");
    if (appRoot) {
      appRoot.classList.toggle("is-landscape-mode", Boolean(state.landscapeMode));
    }
    const metaTheme = document.getElementById("meta-theme-color");
    if (metaTheme) {
      metaTheme.setAttribute(
        "content",
        prefs.theme === "light" ? "#f5f8fb" : prefs.theme === "oled" ? "#000000" : "#282c33",
      );
    }
  }

  let toastTimer = null;
  function showToast(text, tone = "normal") {
    if (toastTimer !== null) window.clearTimeout(toastTimer);
    state.toast = { text, tone };
    syncToast();
    toastTimer = window.setTimeout(() => {
      toastTimer = null;
      state.toast = null;
      syncToast();
    }, 2300);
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

  // Chatbox Helpers (Desktop Parity: Follow Translation Settings + Stale Basis Guard)
  function preferredMicTarget() {
    const ts = state.translationState;
    const micFirst = ts && Array.isArray(ts.microphone_targets) && ts.microphone_targets[0]
      ? ts.microphone_targets[0].target_language
      : null;
    return micFirst || state.chatDraft.customTargetLanguage || "en";
  }

  function effectiveChatTarget() {
    return state.chatDraft.followTranslationSettings
      ? preferredMicTarget()
      : (state.chatDraft.customTargetLanguage || preferredMicTarget());
  }

  function isChatTranslationFresh() {
    const d = state.chatDraft;
    if (!d.translation.trim() || !d.translationBasis) return false;
    return d.translationBasis.original === d.original
      && d.translationBasis.targetLanguage === effectiveChatTarget();
  }

  function isChatTranslationStale() {
    const d = state.chatDraft;
    return d.sendMode !== "original"
      && Boolean(d.translation.trim())
      && !isChatTranslationFresh();
  }

  let prefsSyncTimer = null;
  function scheduleChatPreferencesSync() {
    if (prefsSyncTimer !== null) window.clearTimeout(prefsSyncTimer);
    prefsSyncTimer = window.setTimeout(() => {
      prefsSyncTimer = null;
      const perms = (state.hostConfig && state.hostConfig.effective_permissions) || {};
      if (!perms.allow_chatbox_send) return;
      const d = state.chatDraft;
      void apiFetch("/api/v1/chatbox/preferences", {
        method: "PUT",
        body: JSON.stringify({
          follow_translation_settings: d.followTranslationSettings,
          target_language: d.customTargetLanguage || preferredMicTarget(),
          send_mode: d.sendMode,
          output_target: d.outputTarget,
          overflow_policy: d.overflowPolicy || "split",
        }),
      }).catch(() => undefined);
    }, 260);
  }

  let previewTimer = null;
  let previewSeq = 0;
  function scheduleChatPreview() {
    if (previewTimer !== null) window.clearTimeout(previewTimer);
    const seq = ++previewSeq;
    const d = state.chatDraft;
    if (!d.original.trim()) {
      d.preview = null;
      syncComposerQuickBar();
      syncComposerDetails(false);
      return;
    }
    if (d.sendMode !== "original" && !isChatTranslationFresh()) {
      d.preview = null;
      syncComposerQuickBar();
      syncComposerDetails(false);
      return;
    }
    previewTimer = window.setTimeout(async () => {
      previewTimer = null;
      const cs = state.chatboxState || {};
      try {
        const res = await apiFetch("/api/v1/chatbox/preview", {
          method: "POST",
          body: JSON.stringify({
            original: d.original,
            translation: d.sendMode === "original" ? null : d.translation,
            translation_origin: d.translationOrigin,
            source_language: d.sourceLanguage,
            target_language: effectiveChatTarget(),
            send_mode: d.sendMode,
            output_target: d.outputTarget,
            message_format: cs.message_format || "original_newline_translation",
            custom_format: cs.custom_format || null,
            overflow_policy: cs.osc_overflow_policy || d.overflowPolicy || "split",
          }),
        });
        if (seq !== previewSeq) return;
        if (res.ok) {
          d.preview = await res.json();
          syncComposerQuickBar();
          syncComposerDetails(false);
        }
      } catch { /* ignore */ }
    }, 160);
  }

  function applyControlSnapshot(data) {
    if (data.host_config) state.hostConfig = data.host_config;
    if (data.capture_state) state.captureState = data.capture_state;
    if (data.ruby) {
      state.ruby = data.ruby;
      document.documentElement.style.setProperty("--vrcs-ruby-scale", String(state.ruby.font_scale || 0.55));
    }
    if (data.translation_state) {
      state.translationState = data.translation_state;
    }
    if (data.chatbox_state) {
      state.chatboxState = data.chatbox_state;
      const p = data.chatbox_state.preferences;
      if (p && !state.chatDraft.initialized) {
        state.chatDraft.initialized = true;
        state.chatDraft.followTranslationSettings = p.follow_translation_settings !== false;
        state.chatDraft.customTargetLanguage = p.target_language || preferredMicTarget();
        state.chatDraft.sendMode = p.send_mode || "bilingual";
        state.chatDraft.outputTarget = p.output_target || "both";
        state.chatDraft.overflowPolicy = p.overflow_policy || data.chatbox_state.osc_overflow_policy || "split";
      }
    }
    const perms = (state.hostConfig && state.hostConfig.effective_permissions) || {};
    if (!perms.allow_chatbox_send) state.composerDetailsOpen = false;
    if (state.activePanel === "translation" && !perms.allow_translation_control) {
      state.activePanel = null;
    }
  }

  // WebSocket & Bootstrap Lifecycle
  let ws = null;
  let wsReconnectTimer = null;
  let wsBackoffMs = 800;

  async function boot() {
    applyThemeAndScale();
    syncView();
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
        syncView();
      }
    } catch {
      state.authChecked = true;
      state.connection = "disconnected";
      syncView();
      scheduleWsReconnect();
    }
  }

  async function submitPin() {
    if (state.pinBusy || state.pinInput.length !== 6) return;
    state.pinBusy = true;
    state.pinError = "";
    syncView();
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
    syncView();
  }

  async function loadBootstrap() {
    const res = await apiFetch("/api/v1/bootstrap");
    if (res.status === 401) {
      state.authenticated = false;
      disconnectWebSocket();
      syncView();
      return;
    }
    if (!res.ok) throw new Error("bootstrap_failed");
    const data = await res.json();
    const prevConv = state.conversationId;
    state.conversationId = data.conversation_id || null;
    if (prevConv !== state.conversationId) {
      renderedBubbles.clear();
      animateNewKeys.clear();
      cancelStageReturnAnimation();
      state.pinnedBottom = true;
      state.compactPinnedBottom = true;
      state.unreadCount = 0;
    }
    state.subtitles = Array.isArray(data.subtitles) ? data.subtitles : [];
    state.hasMoreHistory = Boolean(data.has_more);
    state.nextBeforeId = data.next_before_id ?? null;
    state.loadingOlder = false;
    state.partials.clear();
    state.translationPartials.clear();
    state.translatingIds.clear();
    state.failedTranslations.clear();
    rubyStreamPrev.clear();
    applyControlSnapshot(data);
    syncView();
    if (state.landscapeMode) {
      if (state.compactPinnedBottom) autoScrollCompactToBottom();
    } else if (state.pinnedBottom) {
      scrollToBottom(true);
    }
  }

  async function loadOlderHistory() {
    if (state.loadingOlder || !state.hasMoreHistory || state.nextBeforeId == null) return;
    state.loadingOlder = true;
    syncStageOlder();
    const stage = document.getElementById("stage");
    const prevScrollHeight = stage ? stage.scrollHeight : 0;
    const prevScrollTop = stage ? stage.scrollTop : 0;
    try {
      const res = await apiFetch(`/api/v1/subtitles?before_id=${encodeURIComponent(state.nextBeforeId)}`);
      if (res.ok) {
        const data = await res.json();
        const older = Array.isArray(data.subtitles) ? data.subtitles : [];
        const existingIds = new Set(state.subtitles.map((s) => s.id).filter((id) => id != null));
        const uniqueOlder = older.filter((s) => s.id == null || !existingIds.has(s.id));
        state.subtitles = uniqueOlder.concat(state.subtitles);
        state.hasMoreHistory = Boolean(data.has_more);
        state.nextBeforeId = data.next_before_id ?? null;
        state.loadingOlder = false;
        if (uniqueOlder.length > 0) {
          cancelStageReturnAnimation();
          syncStage();
          if (stage) {
            const delta = stage.scrollHeight - prevScrollHeight;
            stage.scrollTop = prevScrollTop + Math.max(0, delta);
            stagePrevScrollTop = stage.scrollTop;
            if (stage.scrollHeight - stage.scrollTop - stage.clientHeight > STAGE_BOTTOM_THRESHOLD) {
              setStagePinned(false);
            }
          }
        } else {
          syncStage();
        }
        return;
      }
    } catch { /* ignore */ }
    state.loadingOlder = false;
    syncStageOlder();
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
    syncTopbar();
    const proto = window.location.protocol === "https:" ? "wss:" : "ws:";
    const socket = new WebSocket(`${proto}//${window.location.host}/api/v1/ws`);
    ws = socket;

    socket.onopen = () => {
      wsBackoffMs = 800;
      state.connection = "connected";
      syncTopbar();
      if (isReconnect) {
        void loadBootstrap().catch(() => undefined);
      }
    };

    socket.onmessage = (ev) => {
      try {
        handleWsMessage(JSON.parse(ev.data));
      } catch { /* ignore malformed frame */ }
    };

    socket.onclose = () => {
      if (ws !== socket) return;
      ws = null;
      state.connection = "disconnected";
      syncTopbar();
      scheduleWsReconnect();
    };
  }

  function clearSubtitleTransientState(subId) {
    if (subId == null) return;
    state.translatingIds.delete(subId);
    state.translationPartials.delete(subId);
    state.failedTranslations.delete(subId);
    const prefix = `tr:sub:${subId}:`;
    for (const key of Array.from(rubyStreamPrev.keys())) {
      if (key.startsWith(prefix)) rubyStreamPrev.delete(key);
    }
  }

  function handleWsMessage(msg) {
    switch (msg.type) {
      case "connected":
        if (msg.host_config) state.hostConfig = msg.host_config;
        if (msg.capture_state) state.captureState = msg.capture_state;
        syncMainFragments();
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
      case "capture_state_updated":
        if (msg.capture_state) {
          state.captureState = msg.capture_state;
          syncTopbar();
          syncStageEmpty();
        }
        break;
      case "vrchat_mute_status":
        if (msg.capture_state) state.captureState = msg.capture_state;
        if (state.chatboxState) {
          state.chatboxState.vrchat_mute_status = msg.status;
        }
        syncTopbar();
        syncComposerQuickBar();
        syncComposerDetails(false);
        break;
      case "translation_state_updated":
        applyControlSnapshot(msg);
        syncMainFragments();
        scheduleChatPreview();
        break;
      case "speaker_updated":
        if (msg.speaker && msg.speaker.id) {
          state.subtitles.forEach((s) => {
            if (s.speaker && s.speaker.id === msg.speaker.id) s.speaker = msg.speaker;
          });
          state.partials.forEach((p) => {
            if (p.speaker && p.speaker.id === msg.speaker.id) p.speaker = msg.speaker;
          });
          syncStage();
        }
        break;
      case "partial":
        state.partials.set(`${msg.source || "speaker"}:${msg.utterance_id}`, {
          utterance_id: msg.utterance_id,
          source_utterance_id: msg.utterance_id,
          source: msg.source || "speaker",
          text: msg.text || "",
          language: msg.language || msg.detected_language || null,
          speaker: msg.speaker || null,
        });
        onStageContentUpdated(false, true);
        break;
      case "live_translation_updated": {
        const src = msg.source || "speaker";
        const uid = msg.source_utterance_id || msg.utterance_id;
        if (msg.source_utterance_id && msg.utterance_id && msg.source_utterance_id !== msg.utterance_id) {
          state.partials.delete(`${src}:${msg.utterance_id}`);
        }
        const previewOrig = (msg.conversation_preview && msg.conversation_preview.text)
          || msg.completed_original
          || msg.text
          || "";
        const previewTrans = (msg.conversation_preview && msg.conversation_preview.translation)
          || msg.translation
          || "";
        state.partials.set(`${src}:${uid}`, {
          utterance_id: uid,
          source_utterance_id: msg.source_utterance_id || uid,
          source: src,
          text: previewOrig,
          language: msg.language || msg.detected_language || null,
          translation: previewTrans,
          target_language: msg.target_language || "",
          speaker: msg.speaker || null,
        });
        onStageContentUpdated(false, true);
        break;
      }
      case "recognition_cancelled":
      case "failed":
        if (msg.utterance_id) {
          state.partials.delete(`${msg.source || "speaker"}:${msg.utterance_id}`);
          rubyStreamPrev.delete(`partial:${msg.source || "speaker"}:${msg.utterance_id}`);
          if (state.landscapeMode) {
            syncCompactStage();
          } else {
            syncStagePartials();
            syncStageEmpty();
            autoScrollStageToBottom();
          }
        }
        break;
      case "recognition_reset":
        for (const key of Array.from(state.partials.keys())) {
          if (!msg.source || key.startsWith(`${msg.source}:`)) {
            state.partials.delete(key);
            rubyStreamPrev.delete(`partial:${key}`);
          }
        }
        if (state.landscapeMode) {
          syncCompactStage();
        } else {
          syncStagePartials();
          syncStageEmpty();
          autoScrollStageToBottom();
        }
        break;
      case "subtitle": {
        const sub = msg.subtitle;
        if (!sub) break;
        const src = sub.source || "speaker";
        const uid = msg.utterance_id || sub.utterance_id;
        if (uid) {
          state.partials.delete(`${src}:${uid}`);
          rubyStreamPrev.delete(`partial:${src}:${uid}`);
        } else {
          for (const [k, p] of Array.from(state.partials.entries())) {
            if (p.source === src) state.partials.delete(k);
          }
        }
        const existingIdx = sub.id != null ? state.subtitles.findIndex((x) => x.id === sub.id) : -1;
        let isBrandNew = false;
        if (existingIdx >= 0) {
          state.subtitles[existingIdx] = sub;
        } else {
          isBrandNew = true;
          state.subtitles.push(sub);
          const key = subtitleKey(sub, state.subtitles.length - 1);
          animateNewKeys.add(key);
          if (state.subtitles.length > 600) {
            const evicted = state.subtitles.splice(0, state.subtitles.length - 600);
            for (const old of evicted) {
              if (old && old.id != null) clearSubtitleTransientState(old.id);
            }
            state.hasMoreHistory = true;
          }
        }
        onStageContentUpdated(isBrandNew, false);
        break;
      }
      case "translation_started":
        if (msg.subtitle_id != null) {
          state.translatingIds.add(msg.subtitle_id);
          const failedSet = state.failedTranslations.get(msg.subtitle_id);
          if (failedSet) failedSet.delete(msg.target_language);
          syncStage();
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
          onStageContentUpdated(false, false);
        }
        break;
      case "translation_completed":
        if (msg.subtitle_id != null && msg.translation) {
          state.translatingIds.delete(msg.subtitle_id);
          const pMap = state.translationPartials.get(msg.subtitle_id);
          if (pMap) {
            pMap.delete(msg.translation.target_language);
            if (pMap.size === 0) state.translationPartials.delete(msg.subtitle_id);
          }
          rubyStreamPrev.delete(`tr:sub:${msg.subtitle_id}:${msg.translation.target_language}`);
          const sub = state.subtitles.find((s) => s.id === msg.subtitle_id);
          if (sub) {
            sub.translations = Array.isArray(sub.translations) ? sub.translations : [];
            const idx = sub.translations.findIndex((x) => x.target_language === msg.translation.target_language);
            if (idx >= 0) sub.translations[idx] = msg.translation;
            else sub.translations.push(msg.translation);
          }
          onStageContentUpdated(false, false);
        }
        break;
      case "translations_replaced":
        if (msg.subtitle_id != null && Array.isArray(msg.translations)) {
          clearSubtitleTransientState(msg.subtitle_id);
          const sub = state.subtitles.find((s) => s.id === msg.subtitle_id);
          if (sub) sub.translations = msg.translations;
          onStageContentUpdated(false, false);
        }
        break;
      case "translation_failed":
        if (msg.subtitle_id != null) {
          state.translatingIds.delete(msg.subtitle_id);
          const pMap = state.translationPartials.get(msg.subtitle_id);
          if (pMap) {
            pMap.delete(msg.target_language);
            if (pMap.size === 0) state.translationPartials.delete(msg.subtitle_id);
          }
          rubyStreamPrev.delete(`tr:sub:${msg.subtitle_id}:${msg.target_language}`);
          let set = state.failedTranslations.get(msg.subtitle_id);
          if (!set) {
            set = new Set();
            state.failedTranslations.set(msg.subtitle_id, set);
          }
          set.add(msg.target_language || "default");
          syncStage();
        }
        break;
    }
  }

  const STAGE_BOTTOM_THRESHOLD = 48;
  const COMPACT_BOTTOM_THRESHOLD = 24;
  const TOUCH_UNPIN_SLOP_PX = 8;

  let stageResizeObserver = null;
  let stageScrollCleanup = null;
  let stagePrevScrollTop = 0;
  let stageReturnRaf = null;
  let compactPrevScrollTop = 0;
  let compactScrollCleanup = null;

  function prefersReducedMotion() {
    return Boolean(window.matchMedia && window.matchMedia("(prefers-reduced-motion: reduce)").matches);
  }

  function isEditableTarget(target) {
    return Boolean(
      target
      && typeof target.closest === "function"
      && target.closest('input, textarea, select, [contenteditable]:not([contenteditable="false"]), [role="textbox"]'),
    );
  }

  function isScrollbarPointerDown(el, event) {
    if (event.button !== 0 || event.target !== el) return false;
    const bounds = el.getBoundingClientRect();
    if (!el.offsetWidth || !bounds.width) return false;
    if (isPortraitRotatedRoot(document.getElementById("app"))) {
      const scale = bounds.height / el.offsetWidth;
      const contentTop = bounds.top + el.clientLeft * scale;
      const contentBottom = contentTop + el.clientWidth * scale;
      return event.clientY < contentTop || event.clientY >= contentBottom;
    }
    const scale = bounds.width / el.offsetWidth;
    const contentLeft = bounds.left + el.clientLeft * scale;
    const contentRight = contentLeft + el.clientWidth * scale;
    return event.clientX < contentLeft || event.clientX >= contentRight;
  }

  function cancelStageReturnAnimation() {
    if (stageReturnRaf !== null) {
      cancelAnimationFrame(stageReturnRaf);
      stageReturnRaf = null;
    }
  }

  function setStagePinned(pinned) {
    if (!pinned) cancelStageReturnAnimation();
    const changed = state.pinnedBottom !== pinned;
    state.pinnedBottom = pinned;
    if (pinned) state.unreadCount = 0;
    if (changed || pinned) syncScrollLatestBtn();
  }

  function setCompactPinned(pinned) {
    const changed = state.compactPinnedBottom !== pinned;
    state.compactPinnedBottom = pinned;
    if (pinned) state.unreadCount = 0;
    if (changed || pinned) syncScrollLatestBtn();
  }

  function autoScrollStageToBottom() {
    if (state.landscapeMode || !state.pinnedBottom || stageReturnRaf !== null) return;
    const stage = document.getElementById("stage");
    if (!stage) return;
    stage.scrollTop = stage.scrollHeight;
    stagePrevScrollTop = stage.scrollTop;
  }

  function autoScrollCompactToBottom() {
    if (!state.landscapeMode || prefs.compactScrollMode !== "scroll" || !state.compactPinnedBottom) return;
    const stackEl = document.getElementById("compact-stack");
    if (!stackEl) return;
    stackEl.scrollTop = stackEl.scrollHeight;
    compactPrevScrollTop = stackEl.scrollTop;
  }

  function attachScrollFollowGuards(el, opts) {
    let touchLast = null;
    let touchDownAccum = 0;
    let pointerActive = false;

    const pauseIfScrollable = () => {
      if (opts.isActive() && el.scrollTop > 0) opts.setPinned(false);
    };

    const resumeIfAtBottom = () => {
      if (!opts.isActive() || opts.isPinned()) return;
      const maxTop = Math.max(0, el.scrollHeight - el.clientHeight);
      if (maxTop - el.scrollTop <= opts.threshold) opts.setPinned(true);
    };

    const onWheel = (ev) => {
      if (!opts.isActive() || ev.defaultPrevented || ev.ctrlKey) return;
      if (ev.deltaY < 0) pauseIfScrollable();
      else if (ev.deltaY > 0) resumeIfAtBottom();
    };

    const onPointerDown = (ev) => {
      if (!opts.isActive()) return;
      pointerActive = true;
      if (ev.button === 1 || isScrollbarPointerDown(el, ev)) pauseIfScrollable();
    };

    const onPointerEnd = () => {
      pointerActive = false;
    };

    const onTouchStart = (ev) => {
      const pt = ev.touches.length === 1 ? ev.touches[0] : null;
      touchLast = pt ? { x: pt.clientX, y: pt.clientY } : null;
      touchDownAccum = 0;
    };

    const onTouchMove = (ev) => {
      const pt = ev.touches.length === 1 ? ev.touches[0] : null;
      if (opts.isActive() && touchLast && pt && !ev.defaultPrevented) {
        const rotated = isPortraitRotatedRoot(document.getElementById("app"));
        const dy = rotated ? -(pt.clientX - touchLast.x) : (pt.clientY - touchLast.y);
        const dx = rotated ? (pt.clientY - touchLast.y) : (pt.clientX - touchLast.x);
        if (dy > 0 && dy >= Math.abs(dx)) {
          touchDownAccum += dy;
          if (touchDownAccum >= TOUCH_UNPIN_SLOP_PX) pauseIfScrollable();
        } else if (dy < -2) {
          touchDownAccum = 0;
          resumeIfAtBottom();
        }
      }
      touchLast = pt ? { x: pt.clientX, y: pt.clientY } : null;
    };

    const onTouchEnd = () => {
      touchLast = null;
      touchDownAccum = 0;
    };

    const onScroll = () => {
      if (!opts.isActive()) return;
      const maxTop = Math.max(0, el.scrollHeight - el.clientHeight);
      const curTop = el.scrollTop;
      const animating = Boolean(opts.isAnimating && opts.isAnimating());
      if (opts.isPinned()) {
        if (pointerActive && !animating && curTop < Math.min(opts.getPrevTop(), maxTop) - 1) {
          opts.setPinned(false);
        }
      } else if (!animating) {
        if (maxTop <= 1 || (curTop > opts.getPrevTop() && maxTop - curTop <= opts.threshold)) {
          opts.setPinned(true);
        }
      }
      opts.setPrevTop(curTop);
    };

    el.addEventListener("wheel", onWheel, { passive: true });
    el.addEventListener("pointerdown", onPointerDown);
    window.addEventListener("pointerup", onPointerEnd);
    window.addEventListener("pointercancel", onPointerEnd);
    el.addEventListener("touchstart", onTouchStart, { passive: true });
    el.addEventListener("touchmove", onTouchMove, { passive: true });
    el.addEventListener("touchend", onTouchEnd);
    el.addEventListener("touchcancel", onTouchEnd);
    el.addEventListener("scroll", onScroll, { passive: true });

    return () => {
      el.removeEventListener("wheel", onWheel);
      el.removeEventListener("pointerdown", onPointerDown);
      window.removeEventListener("pointerup", onPointerEnd);
      window.removeEventListener("pointercancel", onPointerEnd);
      el.removeEventListener("touchstart", onTouchStart);
      el.removeEventListener("touchmove", onTouchMove);
      el.removeEventListener("touchend", onTouchEnd);
      el.removeEventListener("touchcancel", onTouchEnd);
      el.removeEventListener("scroll", onScroll);
    };
  }

  function onStageContentUpdated(isNewItem, partialOnly) {
    const inCompactScroll = state.landscapeMode && prefs.compactScrollMode === "scroll";
    const following = inCompactScroll ? state.compactPinnedBottom : state.pinnedBottom;
    if (!following && isNewItem && (!state.landscapeMode || inCompactScroll)) {
      state.unreadCount += 1;
    }
    if (partialOnly) {
      if (state.landscapeMode) {
        syncCompactStage();
      } else {
        syncStagePartials();
        syncStageEmpty();
      }
    } else {
      syncStage();
    }
    syncScrollLatestBtn();
    if (!state.landscapeMode && state.pinnedBottom) {
      autoScrollStageToBottom();
    }
  }

  function scrollToBottom(instant) {
    const stage = document.getElementById("stage");
    if (!stage) return;
    cancelStageReturnAnimation();
    setStagePinned(true);
    const maxTop = Math.max(0, stage.scrollHeight - stage.clientHeight);
    if (instant || prefersReducedMotion() || maxTop - stage.scrollTop <= 1) {
      stage.scrollTop = stage.scrollHeight;
      stagePrevScrollTop = stage.scrollTop;
      return;
    }

    const maxAnimatedDist = Math.max(stage.clientHeight * 1.5, 900);
    if (maxTop - stage.scrollTop > maxAnimatedDist) {
      stage.scrollTop = Math.max(stage.scrollTop, maxTop - maxAnimatedDist);
      stagePrevScrollTop = stage.scrollTop;
    }
    const startTop = stage.scrollTop;
    const ratio = Math.min(1, Math.max(0, maxTop - startTop) / maxAnimatedDist);
    const durationMs = Math.round(240 + 140 * Math.sqrt(ratio));
    let startTime = null;

    const step = (ts) => {
      const el = document.getElementById("stage");
      if (!el || !state.pinnedBottom || state.landscapeMode) {
        stageReturnRaf = null;
        return;
      }
      if (startTime === null) startTime = ts;
      const progress = durationMs > 0 ? Math.min(1, (ts - startTime) / durationMs) : 1;
      if (progress >= 1) {
        stageReturnRaf = null;
        el.scrollTop = el.scrollHeight;
        stagePrevScrollTop = el.scrollTop;
        return;
      }
      const ease = 1 - Math.pow(1 - progress, 3);
      const liveMax = Math.max(0, el.scrollHeight - el.clientHeight);
      const nextTop = startTop + (liveMax - startTop) * ease;
      el.scrollTop = liveMax <= el.scrollTop ? liveMax : Math.max(el.scrollTop, nextTop);
      stagePrevScrollTop = el.scrollTop;
      stageReturnRaf = requestAnimationFrame(step);
    };
    stageReturnRaf = requestAnimationFrame(step);
  }

  function teardownMainShellObservers() {
    cancelStageReturnAnimation();
    if (stageScrollCleanup) {
      stageScrollCleanup();
      stageScrollCleanup = null;
    }
    if (stageResizeObserver) {
      stageResizeObserver.disconnect();
      stageResizeObserver = null;
    }
    if (compactScrollCleanup) {
      compactScrollCleanup();
      compactScrollCleanup = null;
    }
    if (compactResizeObserver) {
      compactResizeObserver.disconnect();
      compactResizeObserver = null;
    }
    if (composerResizeObserver) {
      composerResizeObserver.disconnect();
      composerResizeObserver = null;
    }
  }

  // Shell & Incremental DOM Synchronizers
  function syncView() {
    applyThemeAndScale();
    const root = document.getElementById("app");
    if (!root) return;
    if (!state.authChecked) {
      if (shellMode !== "loading") {
        teardownMainShellObservers();
        shellMode = "loading";
        renderedBubbles.clear();
        root.innerHTML = `<div class="stage-empty"><div class="empty-stage"><strong>${escapeHtml(t("connecting"))}</strong></div></div>`;
      }
      return;
    }
    if (!state.authenticated && state.requireAuth) {
      teardownMainShellObservers();
      shellMode = "auth";
      renderedBubbles.clear();
      root.innerHTML = buildAuthHtml();
      return;
    }
    ensureMainShell(root);
    syncMainFragments();
  }

  function ensureMainShell(root) {
    if (shellMode === "main" && document.getElementById("stage-list")) return;
    shellMode = "main";
    renderedBubbles.clear();
    root.innerHTML = `
      <header class="topbar" id="topbar"></header>
      <div class="stage-wrap">
        <main class="stage" id="stage">
          <div class="stage-inner">
            <div class="stage-older" id="stage-older"></div>
            <div class="stage-empty" id="stage-empty"></div>
            <div class="stage-list" id="stage-list"></div>
            <div class="stage-partials" id="stage-partials"></div>
          </div>
        </main>
        <section class="compact-stage" id="compact-stage" hidden>
          <div class="compact-content" id="compact-content">
            <div class="compact-subtitle-stack" id="compact-stack"></div>
            <div class="compact-measurements" id="compact-measurements" aria-hidden="true"></div>
          </div>
        </section>
        <div class="scroll-btn-host" id="scroll-btn-host"></div>
        <footer class="composer-dock" id="composer-dock" hidden>
          <div class="composer-shell" id="composer-shell">
            <div class="composer-details-popover" id="composer-details" hidden></div>
            <div class="composer-inline-status" id="composer-inline-status"></div>
            <div class="composer-pill-bar" id="composer-pill-bar">
              <button type="button" class="chatbox-expand-btn" id="composer-expand-btn" data-action="toggle-composer-details" aria-expanded="false">
                <span class="chatbox-expand-chevron">${ICONS.chevronUp}</span>
              </button>
              <div class="chatbox-quick-input" id="composer-input-box">
                <label class="sr-only" for="composer-input" id="composer-input-label"></label>
                <textarea id="composer-input" rows="1" maxlength="5000"></textarea>
                <div class="chatbox-quick-meta" id="composer-quick-meta" hidden>
                  <span class="mute-pill" id="composer-mute-pill" hidden></span>
                  <output class="chatbox-counter" id="composer-counter"></output>
                </div>
              </div>
              <button type="button" class="chatbox-send-btn" id="composer-send-btn" data-action="composer-submit"></button>
            </div>
          </div>
        </footer>
      </div>
      <div id="panel-host"></div>
      <div id="dropdown-host"></div>
      <div id="toast-host"></div>
    `;
    bindStageScroll();
    bindCompactStageObservers();
    bindPersistentComposerInput();
    bindComposerClearanceObserver();
  }

  function syncMainFragments() {
    applyThemeAndScale();
    if (shellMode !== "main") return;
    const stageEl = document.getElementById("stage");
    const compactEl = document.getElementById("compact-stage");
    if (stageEl) stageEl.hidden = Boolean(state.landscapeMode);
    if (compactEl) compactEl.hidden = !state.landscapeMode;
    syncTopbar();
    syncStage();
    syncScrollLatestBtn();
    syncComposerQuickBar();
    syncComposerDetails(false);
    syncPanel();
    syncDropdownMenu(true);
    syncToast();
  }

  function bindStageScroll() {
    if (stageScrollCleanup) {
      stageScrollCleanup();
      stageScrollCleanup = null;
    }
    if (stageResizeObserver) {
      stageResizeObserver.disconnect();
      stageResizeObserver = null;
    }
    const stage = document.getElementById("stage");
    if (!stage) return;
    stagePrevScrollTop = stage.scrollTop;

    const detachGuards = attachScrollFollowGuards(stage, {
      threshold: STAGE_BOTTOM_THRESHOLD,
      isActive: () => !state.landscapeMode,
      isPinned: () => state.pinnedBottom,
      setPinned: setStagePinned,
      isAnimating: () => stageReturnRaf !== null,
      getPrevTop: () => stagePrevScrollTop,
      setPrevTop: (v) => { stagePrevScrollTop = v; },
    });

    const onKeyDown = (ev) => {
      if (ev.defaultPrevented || ev.altKey || ev.metaKey) return;
      if (state.activePanel || state.openDropdown || state.filterMenuOpen || state.composerDetailsOpen) return;
      const inCompactScroll = state.landscapeMode && prefs.compactScrollMode === "scroll";
      const activeEl = inCompactScroll
        ? document.getElementById("compact-stack")
        : (!state.landscapeMode ? document.getElementById("stage") : null);
      if (!activeEl) return;
      const target = ev.target instanceof Element ? ev.target : null;
      if (target && target !== document.body && target !== document.documentElement && !activeEl.contains(target)) return;
      if (isEditableTarget(target)) return;
      if (ev.ctrlKey && ev.key !== "Home" && ev.key !== "End") return;
      const reverseSpace = ev.key === " " && ev.shiftKey && !target?.closest('button, a[href], [role="button"]');
      if (ev.key === "ArrowUp" || ev.key === "PageUp" || ev.key === "Home" || reverseSpace) {
        if (activeEl.scrollTop > 0) {
          if (inCompactScroll) setCompactPinned(false);
          else setStagePinned(false);
        }
      } else if (ev.key === "End" || ev.key === "ArrowDown" || ev.key === "PageDown") {
        const maxTop = Math.max(0, activeEl.scrollHeight - activeEl.clientHeight);
        const threshold = inCompactScroll ? COMPACT_BOTTOM_THRESHOLD : STAGE_BOTTOM_THRESHOLD;
        if (ev.key === "End" || maxTop - activeEl.scrollTop <= threshold) {
          if (inCompactScroll) setCompactPinned(true);
          else setStagePinned(true);
        }
      }
    };
    document.addEventListener("keydown", onKeyDown);

    if (typeof ResizeObserver === "function") {
      stageResizeObserver = new ResizeObserver(() => {
        if (state.landscapeMode) return;
        if (state.pinnedBottom) {
          autoScrollStageToBottom();
        } else if (stage.scrollHeight - stage.clientHeight <= 1) {
          setStagePinned(true);
        }
      });
      stageResizeObserver.observe(stage);
      if (stage.firstElementChild) {
        stageResizeObserver.observe(stage.firstElementChild, { box: "border-box" });
      }
    }

    stageScrollCleanup = () => {
      detachGuards();
      document.removeEventListener("keydown", onKeyDown);
    };
  }

  function autoResizeTextarea(ta) {
    if (!ta) return;
    ta.style.height = "40px";
    const next = Math.min(94, Math.max(40, ta.scrollHeight));
    ta.style.height = `${next}px`;
    syncComposerClearance();
  }

  let composerResizeObserver = null;
  function syncComposerClearance() {
    const root = document.documentElement;
    const dock = document.getElementById("composer-dock");
    const shell = document.getElementById("composer-shell");
    if (!dock || dock.hidden || !shell) {
      root.style.setProperty("--composer-clearance", state.landscapeMode ? "12px" : "22px");
      if (state.landscapeMode) scheduleCompactReflow();
      return;
    }
    const h = Math.max(54, Math.round(shell.offsetHeight || 54));
    root.style.setProperty("--composer-clearance", `${h + (state.landscapeMode ? 18 : 26)}px`);
    if (state.landscapeMode) {
      if (prefs.compactScrollMode === "scroll") autoScrollCompactToBottom();
      else scheduleCompactReflow();
    } else if (state.pinnedBottom) {
      autoScrollStageToBottom();
    }
  }

  function bindComposerClearanceObserver() {
    if (composerResizeObserver) {
      composerResizeObserver.disconnect();
      composerResizeObserver = null;
    }
    const shell = document.getElementById("composer-shell");
    if (shell && typeof ResizeObserver === "function") {
      composerResizeObserver = new ResizeObserver(() => syncComposerClearance());
      composerResizeObserver.observe(shell);
    }
    syncComposerClearance();
  }

  function bindPersistentComposerInput() {
    const input = document.getElementById("composer-input");
    if (!input) return;
    input.value = state.chatDraft.original;
    autoResizeTextarea(input);

    input.addEventListener("input", () => {
      state.chatDraft.original = input.value;
      state.chatDraft.error = "";
      autoResizeTextarea(input);
      syncComposerQuickBar();
      scheduleChatPreview();
    });

    input.addEventListener("keydown", (ev) => {
      if (isImeComposing(ev)) return;
      if (ev.key === "Escape" && state.composerDetailsOpen) {
        ev.preventDefault();
        state.composerDetailsOpen = false;
        syncComposerQuickBar();
        syncComposerDetails(false);
        return;
      }
      if (ev.key === "Enter" && !ev.shiftKey) {
        ev.preventDefault();
        void submitChatbox();
      }
    });
  }

  function isSourceLocallyVisible(source) {
    if (source === "world") return true;
    if (source === "microphone") return state.hostConfig.include_microphone && prefs.showMic;
    if (source === "chatbox" || source === "vrchat_chatbox") return state.hostConfig.include_chatbox && prefs.showChatbox;
    return state.hostConfig.include_speaker && prefs.showSpeaker;
  }

  function hasActiveFilterCustomization(langs) {
    const hiddenSpk = state.hostConfig.include_speaker && !prefs.showSpeaker;
    const hiddenMic = state.hostConfig.include_microphone && !prefs.showMic;
    const hiddenChat = state.hostConfig.include_chatbox && !prefs.showChatbox;
    const langFiltered = langs.length > 1 && prefs.targetFilter !== "all";
    return hiddenSpk || hiddenMic || hiddenChat || langFiltered;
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

  function currentPresetLabel() {
    const ts = state.translationState;
    if (!ts) return t("globalPreset");
    const ls = ts.language_session;
    const base = ls && ls.kind === "preset" && ls.preset_name ? ls.preset_name : t("globalPreset");
    if (ts.translation_mode === "manual") return `${base} · ${t("tModeManual")}`;
    if (ts.translation_mode === "disabled") return `${base} · ${t("tModeOff")}`;
    return base;
  }

  function resolveTopStatusPill() {
    if (state.connection === "disconnected") {
      return { cls: "disconnected", text: t("disconnected") };
    }
    if (state.connection === "connecting") {
      return { cls: "connecting", text: t("connecting") };
    }
    const cs = state.captureState || {};
    if (cs.microphone_capture_state === "paused_vrchat_muted") {
      return { cls: "muted", text: t("statusMicMuted") };
    }
    if (cs.capture_running) {
      return { cls: "capturing", text: t("statusCapturing") };
    }
    return { cls: "standby", text: t("statusStandby") };
  }

  // Landscape Fullscreen Mode & Idle Chrome Management
  let enteredNativeFullscreen = false;
  let compactIdleTimer = null;

  function wakeCompactHeader() {
    if (!state.landscapeMode) return;
    if (state.compactHeaderIdle) {
      state.compactHeaderIdle = false;
      const topbar = document.getElementById("topbar");
      if (topbar) topbar.classList.remove("is-idle");
    }
    if (compactIdleTimer !== null) window.clearTimeout(compactIdleTimer);
    if (state.compactFontOpen || state.compactChatboxOpen || state.composerDetailsOpen || state.activePanel) {
      return;
    }
    compactIdleTimer = window.setTimeout(() => {
      compactIdleTimer = null;
      if (!state.landscapeMode || state.compactFontOpen || state.compactChatboxOpen || state.composerDetailsOpen) return;
      state.compactHeaderIdle = true;
      const topbar = document.getElementById("topbar");
      if (topbar) topbar.classList.add("is-idle");
    }, 3500);
  }

  async function setLandscapeMode(enable) {
    if (enable) {
      cancelStageReturnAnimation();
      state.landscapeMode = true;
      state.compactChatboxOpen = false;
      state.compactFontOpen = false;
      state.compactHeaderIdle = false;
      state.compactPinnedBottom = true;
      state.unreadCount = 0;
      state.activePanel = null;
      state.filterMenuOpen = false;
      state.composerDetailsOpen = false;
      closeDropdown(false);
      syncMainFragments();
      wakeCompactHeader();

      const docEl = document.documentElement;
      const reqFs = docEl.requestFullscreen || docEl.webkitRequestFullscreen;
      if (typeof reqFs === "function" && !document.fullscreenElement && !document.webkitFullscreenElement) {
        try {
          await reqFs.call(docEl, { navigationUI: "hide" });
          enteredNativeFullscreen = true;
        } catch {
          enteredNativeFullscreen = false;
        }
      }
      if (screen.orientation && typeof screen.orientation.lock === "function") {
        try { await screen.orientation.lock("landscape"); } catch { /* CSS portrait fallback handles rotation */ }
      }
      scheduleCompactReflow();
      return;
    }

    state.landscapeMode = false;
    state.compactChatboxOpen = false;
    state.compactFontOpen = false;
    state.compactHeaderIdle = false;
    if (compactIdleTimer !== null) {
      window.clearTimeout(compactIdleTimer);
      compactIdleTimer = null;
    }
    closeDropdown(false);

    if (screen.orientation && typeof screen.orientation.unlock === "function") {
      try { screen.orientation.unlock(); } catch { /* ignore */ }
    }
    if (document.fullscreenElement || document.webkitFullscreenElement) {
      enteredNativeFullscreen = false;
      const exitFs = document.exitFullscreen || document.webkitExitFullscreen;
      if (typeof exitFs === "function") {
        try { await exitFs.call(document); } catch { /* ignore */ }
      }
    }
    syncMainFragments();
    if (state.pinnedBottom) scrollToBottom(true);
  }

  function syncTopbar() {
    const el = document.getElementById("topbar");
    if (!el) return;
    const perms = (state.hostConfig && state.hostConfig.effective_permissions) || {};
    const canChat = Boolean(perms.allow_chatbox_send);
    const canTrans = Boolean(perms.allow_translation_control);
    const status = resolveTopStatusPill();

    if (state.landscapeMode) {
      el.className = `topbar is-compact-topbar${state.compactHeaderIdle ? " is-idle" : ""}`;
      const isFit = prefs.compactScrollMode !== "scroll";
      const modeTitle = t(isFit ? "compactModeScroll" : "compactModeFit");
      const cSize = normalizeCompactFontSize(prefs.compactFontSize);
      const fontMenuHtml = state.compactFontOpen
        ? `<div class="compact-font-menu" role="dialog" aria-label="${escapeHtml(t("compactFontSize"))}">
            <div class="compact-font-stepper">
              <button type="button" class="compact-font-step-btn" data-action="step-compact-font" data-delta="-2" ${cSize <= COMPACT_FONT_MIN ? "disabled" : ""}>−</button>
              <span class="compact-font-value">${cSize}<small>px</small></span>
              <button type="button" class="compact-font-step-btn" data-action="step-compact-font" data-delta="2" ${cSize >= COMPACT_FONT_MAX ? "disabled" : ""}>+</button>
            </div>
          </div>`
        : "";

      el.innerHTML = `<div class="compact-header">
        <div class="compact-header-leading">
          <div class="compact-status ${status.cls}">
            <i aria-hidden="true"></i>
            <span>${escapeHtml(status.text)}</span>
          </div>
        </div>
        <div class="compact-window-actions">
          ${canChat ? `<button type="button" class="compact-action-btn ${state.compactChatboxOpen ? "active" : ""}" aria-expanded="${state.compactChatboxOpen}" data-action="toggle-compact-chatbox" title="${escapeHtml(t("composerPlaceholder"))}" aria-label="${escapeHtml(t("composerPlaceholder"))}">${ICONS.chatbox}</button>` : ""}
          <button type="button" class="compact-action-btn ${!isFit ? "active" : ""}" data-action="toggle-compact-scroll" title="${escapeHtml(modeTitle)}" aria-label="${escapeHtml(modeTitle)}">${isFit ? ICONS.fitRows : ICONS.scrollText}</button>
          <div class="compact-font-control" id="compact-font-control">
            <button type="button" class="compact-action-btn" aria-expanded="${state.compactFontOpen}" data-action="toggle-compact-font" title="${escapeHtml(t("compactFontSize"))}" aria-label="${escapeHtml(t("compactFontSize"))}">Aa</button>
            ${fontMenuHtml}
          </div>
          <button type="button" class="compact-action-btn ${state.keepAwake ? "active" : ""}" data-action="toggle-awake" title="${escapeHtml(t("keepAwake"))}" aria-label="${escapeHtml(t("keepAwake"))}">${ICONS.awake}</button>
          <button type="button" class="compact-action-btn compact-exit-btn" data-action="exit-landscape" title="${escapeHtml(t("exitLandscapeBtn"))}" aria-label="${escapeHtml(t("exitLandscapeBtn"))}">${ICONS.minimize}</button>
        </div>
      </div>`;
      return;
    }

    el.className = "topbar";
    const langs = collectActiveTargetLanguages();
    if (prefs.targetFilter !== "all" && langs.length && !langs.includes(prefs.targetFilter)) {
      prefs.targetFilter = "all";
    }
    const filterCustomized = hasActiveFilterCustomization(langs);

    const sourceChips = [];
    if (state.hostConfig.include_speaker) {
      sourceChips.push(`<button type="button" class="chip-btn ${prefs.showSpeaker ? "active" : ""}" data-action="toggle-pref" data-key="showSpeaker">${ICONS.speaker}<span>${escapeHtml(t("srcSpeaker"))}</span></button>`);
    }
    if (state.hostConfig.include_microphone) {
      sourceChips.push(`<button type="button" class="chip-btn ${prefs.showMic ? "active" : ""}" data-action="toggle-pref" data-key="showMic">${ICONS.mic}<span>${escapeHtml(t("srcMic"))}</span></button>`);
    }
    if (state.hostConfig.include_chatbox) {
      sourceChips.push(`<button type="button" class="chip-btn ${prefs.showChatbox ? "active" : ""}" data-action="toggle-pref" data-key="showChatbox">${ICONS.chatbox}<span>${escapeHtml(t("srcChatbox"))}</span></button>`);
    }

    const filterPopoverHtml = state.filterMenuOpen
      ? `<div class="filter-popover" role="dialog" aria-label="${escapeHtml(t("filterToggleLabel"))}">
          ${sourceChips.length ? `<div class="filter-group">
            <div class="filter-group-head">
              <span>${escapeHtml(t("sourceFilter"))}</span>
              ${filterCustomized ? `<button type="button" class="filter-reset-link" data-action="reset-filters">${escapeHtml(t("clearFiltersBtn"))}</button>` : ""}
            </div>
            <div class="filter-chips">${sourceChips.join("")}</div>
          </div>` : ""}
          ${langs.length > 1 ? `<div class="filter-group">
            <div class="filter-group-head">
              <span>${escapeHtml(t("langFilterTitle"))}</span>
              ${!sourceChips.length && filterCustomized ? `<button type="button" class="filter-reset-link" data-action="reset-filters">${escapeHtml(t("clearFiltersBtn"))}</button>` : ""}
            </div>
            <div class="filter-chips">
              <button type="button" class="chip-btn ${prefs.targetFilter === "all" ? "active" : ""}" data-action="filter-lang" data-lang="all">${escapeHtml(t("langAll"))}</button>
              ${langs.map((code) => `<button type="button" class="chip-btn ${prefs.targetFilter === code ? "active" : ""}" data-action="filter-lang" data-lang="${escapeHtml(code)}">${escapeHtml(langLabel(code))}</button>`).join("")}
            </div>
          </div>` : ""}
        </div>`
      : "";

    el.innerHTML = `<div class="topbar-inner">
      <div class="topbar-main">
        <div class="brand-status">
          <img class="brand-logo" src="/assets/icon.svg" alt="VRCS" />
          <span class="conn-pill ${status.cls}">
            <span class="conn-dot"></span>
            <span>${escapeHtml(status.text)}</span>
          </span>
          ${state.keepAwake ? `<span class="awake-indicator" title="${escapeHtml(t("keepAwake"))}">${ICONS.awake}</span>` : ""}
        </div>
        <div class="topbar-actions">
          ${state.translationState ? `<button type="button" class="preset-trigger ${canTrans ? "" : "readonly"} ${state.activePanel === "translation" ? "active" : ""}" ${canTrans ? 'data-action="open-panel" data-panel="translation"' : ""} aria-label="${escapeHtml(t("transDrawerTitle"))}">
            ${ICONS.languages}
            <span class="preset-trigger-text">${escapeHtml(currentPresetLabel())}</span>
            ${canTrans ? `<span class="preset-chevron">${ICONS.chevronDown}</span>` : ""}
          </button>` : ""}
          <div class="filter-anchor" id="filter-anchor">
            <button type="button" class="icon-btn ${state.filterMenuOpen ? "active" : ""}" aria-expanded="${state.filterMenuOpen}" data-action="toggle-filter-menu" aria-label="${escapeHtml(t("filterToggleLabel"))}">
              ${ICONS.filter}
              ${filterCustomized ? '<span class="icon-btn-dot" aria-hidden="true"></span>' : ""}
            </button>
            ${filterPopoverHtml}
          </div>
          <button type="button" class="icon-btn" data-action="enter-landscape" title="${escapeHtml(t("enterLandscapeBtn"))}" aria-label="${escapeHtml(t("enterLandscapeBtn"))}">${ICONS.maximize}</button>
          <button type="button" class="icon-btn ${state.activePanel === "view" ? "active" : ""}" data-action="open-panel" data-panel="view" aria-label="${escapeHtml(t("viewDrawerTitle"))}">${ICONS.sliders}</button>
        </div>
      </div>
    </div>`;
  }

  // Stage Rendering (Keyed Incremental Patching)
  function subtitleKey(sub, fallbackIdx) {
    return sub.id != null ? `sub-${sub.id}` : `local-${sub.created_at || fallbackIdx}`;
  }

  function formatTime(iso) {
    if (!iso) return "";
    const d = new Date(iso);
    if (Number.isNaN(d.getTime())) return "";
    return `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
  }

  function isAudioTrackSpeaker(spk) {
    return Boolean(spk && typeof spk.id === "string" && spk.id.startsWith("track:"));
  }

  function speakerDisplayInfo(item) {
    const src = item.source || "speaker";
    const spk = item.speaker;
    if (src === "microphone" || src === "chatbox") {
      const myName = (state.chatboxState && state.chatboxState.player_name) || t("me");
      return { name: myName, extra: "" };
    }
    if (src === "vrchat_chatbox") {
      const name = (spk && spk.display_name)
        || (spk && typeof spk.index === "number" ? `${t("speakerFallback")} ${spk.index + 1}` : "VRChat Chatbox");
      return { name, extra: "" };
    }
    if (spk && spk.display_name) {
      return { name: spk.display_name, extra: "" };
    }
    if (spk && typeof spk.index === "number") {
      const prefix = isAudioTrackSpeaker(spk) ? t("trackFallback") : t("speakerFallback");
      return { name: t("srcSpeaker"), extra: `${prefix} ${spk.index + 1}` };
    }
    return { name: t("srcSpeaker"), extra: "" };
  }

  function sourceIcon(source) {
    if (source === "microphone") return ICONS.mic;
    if (source === "chatbox" || source === "vrchat_chatbox") return ICONS.chatbox;
    return ICONS.speaker;
  }

  function buildCopyPayloadForSubtitle(sub) {
    const visibleTrans = collectSubtitleTranslations(sub, false);
    const transText = visibleTrans.map((tr) => tr.text).filter(Boolean).join("\n");
    if (prefs.displayMode === "translation_only") {
      return transText || sub.text || "";
    }
    if (prefs.displayMode === "original_first") {
      return transText ? `${sub.text}\n${transText}` : (sub.text || "");
    }
    return transText ? `${transText}\n${sub.text}` : (sub.text || "");
  }

  function collectSubtitleTranslations(sub, includeStreaming) {
    const rawList = Array.isArray(sub.translations) ? sub.translations : [];
    // Desktop parity: grouped translations (`source_group`) only render on the final subtitle of the group
    const completed = rawList.filter((tr) => {
      if (!tr.source_group || !Array.isArray(tr.source_group.subtitle_ids) || !tr.source_group.subtitle_ids.length) {
        return true;
      }
      return tr.source_group.subtitle_ids[tr.source_group.subtitle_ids.length - 1] === sub.id;
    });

    const streamMap = includeStreaming && prefs.showPartials && state.hostConfig.show_translation_partials && sub.id != null
      ? state.translationPartials.get(sub.id)
      : null;

    const merged = [];
    const streamingLangs = new Set();
    if (streamMap) {
      for (const [lang, partialText] of streamMap.entries()) {
        streamingLangs.add(lang);
        merged.push({
          target_language: lang,
          text: partialText,
          streaming: true,
          groupCount: 0,
        });
      }
    }
    for (const tr of completed) {
      if (!streamingLangs.has(tr.target_language)) {
        merged.push({
          target_language: tr.target_language,
          text: tr.text,
          streaming: false,
          groupCount: tr.source_group && Array.isArray(tr.source_group.subtitle_ids)
            ? tr.source_group.subtitle_ids.length
            : 0,
        });
      }
    }

    return prefs.targetFilter === "all"
      ? merged
      : merged.filter((tr) => tr.target_language === prefs.targetFilter);
  }

  function renderBubbleContent(originalText, origLang, origHint, origStreamKey, translationsList, isTranslating, hasFailed, origStreaming) {
    const origRendered = renderTextWithOptionalRuby(originalText, origLang, origHint, origStreaming ? origStreamKey : null);
    const origLangAttr = contentLanguageTag(origLang || origHint);
    const origAttrStr = origLangAttr ? ` lang="${escapeHtml(origLangAttr)}"` : "";
    const origEllipsis = origStreaming ? '<span class="streaming-ellipsis" aria-hidden="true">…</span>' : "";

    const showLangTag = translationsList.length > 1;
    const transSigTokens = [];
    const transHtml = translationsList
      .map((tr) => {
        const streamKey = tr.streaming && origStreamKey ? `tr:${origStreamKey}:${tr.target_language}` : null;
        const r = renderTextWithOptionalRuby(tr.text, tr.target_language, null, streamKey);
        transSigTokens.push(`${tr.target_language}:${tr.streaming ? 1 : 0}:${tr.groupCount}:${r.sigToken}:${tr.text}`);
        const langAttr = contentLanguageTag(tr.target_language);
        const attrStr = langAttr ? ` lang="${escapeHtml(langAttr)}"` : "";
        const groupHtml = tr.groupCount > 1
          ? `<small class="source-group-badge">${escapeHtml(t("sharedTranslation", { count: tr.groupCount }))}</small>`
          : "";
        const tag = showLangTag ? `<span class="trans-lang-tag">${escapeHtml(langLabel(tr.target_language))}</span>` : "";
        const ellipsis = tr.streaming ? '<span class="streaming-ellipsis" aria-hidden="true">…</span>' : "";
        return `<div class="trans-item ${r.cls}"${attrStr}>${groupHtml}${tag}${r.html}${ellipsis}</div>`;
      })
      .join("");

    const statusHtml = !transHtml && isTranslating
      ? `<div class="caption-pending"><span>${escapeHtml(t("translating"))}</span><span class="streaming-ellipsis" aria-hidden="true">…</span></div>`
      : !transHtml && hasFailed
        ? `<div class="caption-error">${escapeHtml(t("transFailed"))}</div>`
        : "";

    let html;
    if (prefs.displayMode === "translation_only") {
      html = transHtml
        ? `<div class="caption-primary">${transHtml}</div>`
        : `<p class="caption-secondary ${origRendered.cls}"${origAttrStr}>${origRendered.html}${origEllipsis}</p>${statusHtml}`;
    } else if (prefs.displayMode === "original_first") {
      html = `<p class="caption-primary ${origRendered.cls}"${origAttrStr}>${origRendered.html}${origEllipsis}</p>`
        + (transHtml || statusHtml ? `<div class="bubble-divider" aria-hidden="true"></div><div class="caption-secondary">${transHtml || statusHtml}</div>` : "");
    } else {
      html = transHtml
        ? `<div class="caption-primary">${transHtml}</div><div class="bubble-divider" aria-hidden="true"></div><p class="caption-secondary ${origRendered.cls}"${origAttrStr}>${origRendered.html}${origEllipsis}</p>`
        : `<p class="caption-primary ${origRendered.cls}"${origAttrStr}>${origRendered.html}${origEllipsis}</p>`
          + (statusHtml ? `<div class="bubble-divider" aria-hidden="true"></div>${statusHtml}` : "");
    }

    const sig = `${prefs.displayMode}|${origRendered.sigToken}|${origLangAttr}|${isTranslating ? 1 : 0}|${hasFailed ? 1 : 0}|${transSigTokens.join(";")}`;
    return { html, sig };
  }

  function syncStageOlder() {
    const olderEl = document.getElementById("stage-older");
    if (!olderEl) return;
    if (!state.hasMoreHistory || !state.subtitles.length) {
      olderEl.innerHTML = "";
      return;
    }
    olderEl.innerHTML = `<button type="button" class="older-btn" ${state.loadingOlder ? "disabled" : ""} data-action="load-older">
      ${state.loadingOlder ? ICONS.spinner : ""}
      <span>${escapeHtml(t(state.loadingOlder ? "loadingOlder" : "loadOlder"))}</span>
    </button>`;
  }

  function finalizedUtteranceKeys() {
    const keys = new Set();
    for (const s of state.subtitles) {
      if (s.utterance_id) {
        keys.add(`${s.source || "speaker"}:${s.utterance_id}`);
      }
    }
    return keys;
  }

  function getVisiblePartials() {
    if (!prefs.showPartials || !state.hostConfig.show_partials) return [];
    const doneKeys = finalizedUtteranceKeys();
    return Array.from(state.partials.values()).filter((p) => {
      const src = p.source || "speaker";
      if (!isSourceLocallyVisible(src)) return false;
      const uid = p.source_utterance_id || p.utterance_id;
      if (uid && doneKeys.has(`${src}:${uid}`)) return false;
      return Boolean((p.text && p.text.trim()) || (p.translation && p.translation.trim()));
    });
  }

  function syncStageEmpty() {
    const emptyEl = document.getElementById("stage-empty");
    if (!emptyEl) return;
    const hasVisibleSubs = state.subtitles.some((s) => isSourceLocallyVisible(s.source || "speaker"));
    const hasVisiblePartials = getVisiblePartials().length > 0;
    if (hasVisibleSubs || hasVisiblePartials) {
      if (emptyEl.innerHTML !== "") emptyEl.innerHTML = "";
      return;
    }
    if (state.subtitles.length > 0) {
      emptyEl.innerHTML = `<div class="empty-stage">
        ${ICONS.filter}
        <strong>${escapeHtml(t("emptyFilteredTitle"))}</strong>
        <button type="button" class="secondary-btn compact" data-action="reset-filters">${escapeHtml(t("clearFiltersBtn"))}</button>
      </div>`;
      return;
    }
    const hintKey = state.captureState && state.captureState.capture_running
      ? "emptyHintCapturing"
      : "emptyHintStandby";
    emptyEl.innerHTML = `<div class="empty-stage">
      ${ICONS.languages}
      <strong>${escapeHtml(t("emptyTitle"))}</strong>
      <p>${escapeHtml(t(hintKey))}</p>
    </div>`;
  }

  function syncStagePartials() {
    const partialsEl = document.getElementById("stage-partials");
    if (!partialsEl) return;
    const visiblePartials = getVisiblePartials();
    if (!visiblePartials.length) {
      if (partialsEl.innerHTML !== "") partialsEl.innerHTML = "";
      return;
    }
    const filterLang = prefs.targetFilter;
    partialsEl.innerHTML = visiblePartials.map((p) => {
      const src = p.source || "speaker";
      const isSelf = src === "microphone" || src === "chatbox";
      const info = speakerDisplayInfo(p);
      const pTrans = p.translation && (filterLang === "all" || !p.target_language || p.target_language === filterLang)
        ? [{ target_language: p.target_language || "", text: p.translation, streaming: true, groupCount: 0 }]
        : [];
      const origHint = computeSubtitleRubyHint(src, null);
      const streamKey = `partial:${src}:${p.utterance_id}`;
      const bubble = renderBubbleContent(p.text || "", p.language, origHint, streamKey, pTrans, false, false, true);
      const metaHtml = isSelf
        ? `<span class="speaker-name">${escapeHtml(info.name)}</span>${sourceIcon(src)}`
        : `${sourceIcon(src)}<span class="speaker-name">${escapeHtml(info.name)}</span>${info.extra ? `<span>${escapeHtml(info.extra)}</span>` : ""}`;
      return `<article class="message-group streaming-message ${isSelf ? "is-self" : ""}">
        <div class="message-meta">${metaHtml}</div>
        <div class="bubble">${bubble.html}</div>
      </article>`;
    }).join("");
  }

  function syncStage() {
    const listEl = document.getElementById("stage-list");
    if (!listEl) return;
    syncStageOlder();

    const canControlTrans = Boolean(state.hostConfig.effective_permissions && state.hostConfig.effective_permissions.allow_translation_control);
    const isManualMode = state.translationState && state.translationState.translation_mode === "manual";
    const visibleSubs = state.subtitles.filter((s) => isSourceLocallyVisible(s.source || "speaker"));

    const desiredKeys = new Set();
    const desiredEls = [];

    visibleSubs.forEach((sub, idx) => {
      const key = subtitleKey(sub, idx);
      desiredKeys.add(key);
      const src = sub.source || "speaker";

      if (src === "world") {
        const labelText = t("enteredWorld", { name: sub.text });
        const sig = `world|${prefs.locale}|${labelText}`;
        let entry = renderedBubbles.get(key);
        if (!entry) {
          const el = document.createElement("div");
          el.className = "world-marker";
          el.dataset.subKey = key;
          el.innerHTML = `<span class="world-marker-line" aria-hidden="true"></span><span class="world-marker-label">${ICONS.globe}<span>${escapeHtml(labelText)}</span></span><span class="world-marker-line" aria-hidden="true"></span>`;
          entry = { el, sig };
          renderedBubbles.set(key, entry);
        } else if (entry.sig !== sig) {
          entry.el.innerHTML = `<span class="world-marker-line" aria-hidden="true"></span><span class="world-marker-label">${ICONS.globe}<span>${escapeHtml(labelText)}</span></span><span class="world-marker-line" aria-hidden="true"></span>`;
          entry.sig = sig;
        }
        desiredEls.push(entry.el);
        animateNewKeys.delete(key);
        return;
      }

      const isSelf = src === "microphone" || src === "chatbox";
      const filteredTrans = collectSubtitleTranslations(sub, true);
      const isTranslating = sub.id != null && state.translatingIds.has(sub.id);
      const hasFailed = sub.id != null && state.failedTranslations.has(sub.id) && state.failedTranslations.get(sub.id).size > 0;
      const hasAnyCompleted = Array.isArray(sub.translations) && sub.translations.length > 0;
      const showManualAction = canControlTrans && sub.id != null && !isTranslating && (hasFailed || (isManualMode && !hasAnyCompleted));
      const actionLabel = hasFailed ? t("retryBtn") : t("translateBtn");
      const isCopied = sub.id != null && state.copiedSubId === sub.id;

      const info = speakerDisplayInfo(sub);
      const timeStr = formatTime(sub.created_at);
      const origLang = sub.language || sub.detected_language || null;
      const origHint = computeSubtitleRubyHint(src, sub.translations);
      const streamKey = sub.id != null ? `sub:${sub.id}` : null;
      const bubble = renderBubbleContent(sub.text || "", origLang, origHint, streamKey, filteredTrans, isTranslating, hasFailed, false);

      const sig = `${prefs.locale}|${src}|${info.name}|${info.extra}|${timeStr}|${showManualAction ? actionLabel : ""}|${isCopied ? 1 : 0}|${sub.text}|${bubble.sig}`;

      const copyBtnHtml = sub.id != null
        ? `<button type="button" class="meta-copy-btn ${isCopied ? "copied" : ""}" data-action="copy-sub" data-id="${sub.id}" aria-label="${escapeHtml(t("copyBtnLabel"))}" title="${escapeHtml(t("copyBtnLabel"))}">${isCopied ? ICONS.check : ICONS.copy}</button>`
        : "";
      const transBtnHtml = showManualAction
        ? `<button type="button" class="meta-action-btn" data-action="translate-sub" data-id="${sub.id}">${escapeHtml(actionLabel)}</button>`
        : "";

      const metaInner = isSelf
        ? `${copyBtnHtml}${transBtnHtml}${timeStr ? `<time>${escapeHtml(timeStr)}</time>` : ""}<span class="speaker-name">${escapeHtml(info.name)}</span>${sourceIcon(src)}`
        : `${sourceIcon(src)}<span class="speaker-name">${escapeHtml(info.name)}</span>${info.extra ? `<span>${escapeHtml(info.extra)}</span>` : ""}${timeStr ? `<time>${escapeHtml(timeStr)}</time>` : ""}${transBtnHtml}${copyBtnHtml}`;

      let entry = renderedBubbles.get(key);
      if (!entry) {
        const el = document.createElement("article");
        const shouldAnimate = animateNewKeys.has(key);
        animateNewKeys.delete(key);
        el.className = `message-group${isSelf ? " is-self" : ""}${shouldAnimate ? " is-entering" : ""}`;
        if (shouldAnimate) {
          el.addEventListener("animationend", () => el.classList.remove("is-entering"), { once: true });
        }
        el.dataset.subKey = key;
        if (sub.id != null) el.dataset.subId = String(sub.id);
        el.innerHTML = `<div class="message-meta">${metaInner}</div><div class="bubble">${bubble.html}</div>`;
        entry = { el, sig };
        renderedBubbles.set(key, entry);
      } else if (entry.sig !== sig) {
        entry.el.className = `message-group${isSelf ? " is-self" : ""}`;
        entry.el.innerHTML = `<div class="message-meta">${metaInner}</div><div class="bubble">${bubble.html}</div>`;
        entry.sig = sig;
      }
      desiredEls.push(entry.el);
    });

    // Remove stale DOM nodes no longer present in visible list
    for (const [key, entry] of Array.from(renderedBubbles.entries())) {
      if (!desiredKeys.has(key)) {
        if (entry.el.parentNode === listEl) listEl.removeChild(entry.el);
        renderedBubbles.delete(key);
      }
    }

    // Reconcile child order without touching already-positioned DOM nodes
    let cursor = listEl.firstElementChild;
    for (const desired of desiredEls) {
      if (desired === cursor) {
        cursor = cursor.nextElementSibling;
      } else {
        listEl.insertBefore(desired, cursor);
      }
    }

    syncStagePartials();
    syncStageEmpty();
    if (state.landscapeMode) {
      syncCompactStage();
    }
  }

  // Landscape Fullscreen Compact Subtitles Stage (Desktop CompactView Parity)
  let compactResizeObserver = null;
  let compactReflowRaf = null;
  let lastCompactSignature = "";

  function scheduleCompactReflow() {
    if (!state.landscapeMode) return;
    if (compactReflowRaf !== null) cancelAnimationFrame(compactReflowRaf);
    compactReflowRaf = requestAnimationFrame(() => {
      compactReflowRaf = null;
      lastCompactSignature = "";
      syncCompactStage();
    });
  }

  function bindCompactStageObservers() {
    if (compactScrollCleanup) {
      compactScrollCleanup();
      compactScrollCleanup = null;
    }
    if (compactResizeObserver) {
      compactResizeObserver.disconnect();
      compactResizeObserver = null;
    }
    const contentEl = document.getElementById("compact-content");
    const stackEl = document.getElementById("compact-stack");
    if (typeof ResizeObserver === "function" && (contentEl || stackEl)) {
      compactResizeObserver = new ResizeObserver(() => {
        if (!state.landscapeMode) return;
        if (prefs.compactScrollMode === "scroll") {
          if (state.compactPinnedBottom) {
            autoScrollCompactToBottom();
          } else if (stackEl && stackEl.scrollHeight - stackEl.clientHeight <= 1) {
            setCompactPinned(true);
          }
          return;
        }
        scheduleCompactReflow();
      });
      if (contentEl) compactResizeObserver.observe(contentEl);
      if (stackEl) compactResizeObserver.observe(stackEl);
    }
    if (stackEl) {
      compactPrevScrollTop = stackEl.scrollTop;
      compactScrollCleanup = attachScrollFollowGuards(stackEl, {
        threshold: COMPACT_BOTTOM_THRESHOLD,
        isActive: () => state.landscapeMode && prefs.compactScrollMode === "scroll",
        isPinned: () => state.compactPinnedBottom,
        setPinned: setCompactPinned,
        getPrevTop: () => compactPrevScrollTop,
        setPrevTop: (v) => { compactPrevScrollTop = v; },
      });
    }
  }

  function buildCompactGroups() {
    const isScroll = prefs.compactScrollMode === "scroll";
    const limit = isScroll ? 35 : 10;
    const candidates = state.subtitles
      .filter((s) => s.source !== "world" && isSourceLocallyVisible(s.source || "speaker"))
      .slice(-limit);
    const groups = [];

    for (const sub of candidates) {
      const src = sub.source || "speaker";
      const info = speakerDisplayInfo(sub);
      const speakerLabel = info.extra ? `${info.name} · ${info.extra}` : info.name;
      const origLang = sub.language || sub.detected_language || null;
      const origHint = computeSubtitleRubyHint(src, sub.translations);
      const translations = collectSubtitleTranslations(sub, true);
      const isTranslating = sub.id != null && state.translatingIds.has(sub.id);
      const hasFailed = sub.id != null && state.failedTranslations.has(sub.id) && state.failedTranslations.get(sub.id).size > 0;
      const origText = String(sub.text || "").trimEnd();
      if (!origText && !translations.length) continue;
      groups.push({
        key: sub.id != null ? `sub:${sub.id}` : `local:${sub.created_at}`,
        source: src,
        speakerLabel,
        origText,
        origLang,
        origHint,
        origStreaming: false,
        translations,
        isTranslating,
        hasFailed,
      });
    }

    const visiblePartials = getVisiblePartials();
    const filterLang = prefs.targetFilter;
    for (const p of visiblePartials) {
      const src = p.source || "speaker";
      const info = speakerDisplayInfo(p);
      const speakerLabel = info.extra ? `${info.name} · ${info.extra}` : info.name;
      const origText = String(p.text || "").trimEnd();
      const transText = String(p.translation || "").trimEnd();
      const translations = transText && (filterLang === "all" || !p.target_language || p.target_language === filterLang)
        ? [{ target_language: p.target_language || "", text: transText, streaming: true, groupCount: 0 }]
        : [];
      if (!origText && !translations.length) continue;
      groups.push({
        key: `partial:${src}:${p.utterance_id}`,
        source: src,
        speakerLabel,
        origText,
        origLang: p.language,
        origHint: computeSubtitleRubyHint(src, null),
        origStreaming: true,
        translations,
        isTranslating: false,
        hasFailed: false,
      });
    }

    return groups;
  }

  function renderCompactGroupRowHtml(group, isCurrent) {
    const origRendered = group.origText
      ? renderTextWithOptionalRuby(group.origText, group.origLang, group.origHint, group.origStreaming ? group.key : null)
      : { html: "", cls: "", sigToken: "empty" };
    const origLangTag = contentLanguageTag(group.origLang || group.origHint);
    const origLangAttr = origLangTag ? ` lang="${escapeHtml(origLangTag)}"` : "";
    const origEllipsis = group.origStreaming ? '<span class="streaming-ellipsis" aria-hidden="true">…</span>' : "";

    const showLangTag = group.translations.length > 1;
    const transItems = group.translations.map((tr) => {
      const streamKey = tr.streaming ? `tr:${group.key}:${tr.target_language}` : null;
      const r = renderTextWithOptionalRuby(tr.text, tr.target_language, null, streamKey);
      const tLang = contentLanguageTag(tr.target_language);
      const tAttr = tLang ? ` lang="${escapeHtml(tLang)}"` : "";
      const tag = showLangTag ? `<span class="trans-lang-tag">${escapeHtml(langLabel(tr.target_language))}</span>` : "";
      const ellipsis = tr.streaming ? '<span class="streaming-ellipsis" aria-hidden="true">…</span>' : "";
      return {
        html: `${tag}${r.html}${ellipsis}`,
        cls: r.cls,
        attr: tAttr,
        sig: `${tr.target_language}:${tr.streaming ? 1 : 0}:${r.sigToken}:${tr.text}`,
      };
    });

    const pendingLine = !transItems.length && group.isTranslating
      ? `<p class="compact-secondary">${escapeHtml(t("translating"))}<span class="streaming-ellipsis" aria-hidden="true">…</span></p>`
      : !transItems.length && group.hasFailed
        ? `<p class="compact-secondary caption-error">${escapeHtml(t("transFailed"))}</p>`
        : "";

    let linesHtml = "";
    if (prefs.displayMode === "translation_only") {
      if (transItems.length) {
        linesHtml = transItems.map((item) => `<p class="compact-primary ${item.cls}"${item.attr}>${item.html}</p>`).join("");
      } else {
        linesHtml = (group.origText ? `<p class="compact-secondary ${origRendered.cls}"${origLangAttr}>${origRendered.html}${origEllipsis}</p>` : "") + pendingLine;
      }
    } else if (prefs.displayMode === "original_first") {
      linesHtml = (group.origText ? `<p class="compact-primary ${origRendered.cls}"${origLangAttr}>${origRendered.html}${origEllipsis}</p>` : "")
        + transItems.map((item) => `<p class="compact-secondary ${item.cls}"${item.attr}>${item.html}</p>`).join("")
        + pendingLine;
    } else {
      if (transItems.length) {
        linesHtml = transItems.map((item) => `<p class="compact-primary ${item.cls}"${item.attr}>${item.html}</p>`).join("")
          + (group.origText ? `<p class="compact-secondary ${origRendered.cls}"${origLangAttr}>${origRendered.html}${origEllipsis}</p>` : "");
      } else {
        linesHtml = (group.origText ? `<p class="compact-primary ${origRendered.cls}"${origLangAttr}>${origRendered.html}${origEllipsis}</p>` : "") + pendingLine;
      }
    }

    const rowCls = `compact-subtitle-row ${isCurrent ? "compact-subtitle-current" : "compact-subtitle-history"}`;
    const html = `<div class="${rowCls}">
      <div class="compact-speaker">${sourceIcon(group.source)}<span>${escapeHtml(group.speakerLabel)}</span></div>
      ${linesHtml}
    </div>`;
    const sig = `${group.key}|${isCurrent ? 1 : 0}|${group.speakerLabel}|${origRendered.sigToken}|${group.origText}|${group.isTranslating ? 1 : 0}|${group.hasFailed ? 1 : 0}|${transItems.map((i) => i.sig).join(";")}`;
    return { html, sig };
  }

  function fitRecentCompactGroups(heights, availableHeight, gap) {
    let count = 0;
    let used = 0;
    for (let i = heights.length - 1; i >= 0 && availableHeight > 0; i -= 1) {
      const next = used + (count > 0 ? gap : 0) + heights[i];
      if (next > availableHeight) break;
      used = next;
      count += 1;
    }
    return Math.max(1, count);
  }

  function syncCompactStage() {
    if (!state.landscapeMode || state.compactSelectionFrozen) return;
    const contentEl = document.getElementById("compact-content");
    const stackEl = document.getElementById("compact-stack");
    const measureEl = document.getElementById("compact-measurements");
    if (!contentEl || !stackEl || !measureEl) return;

    const isScroll = prefs.compactScrollMode === "scroll";
    stackEl.classList.toggle("compact-scrollable", isScroll);

    const groups = buildCompactGroups();
    if (!groups.length) {
      measureEl.innerHTML = "";
      const hintKey = state.captureState && state.captureState.capture_running
        ? "emptyTitle"
        : "statusStandby";
      const emptySig = `empty|${prefs.locale}|${hintKey}`;
      if (lastCompactSignature !== emptySig) {
        lastCompactSignature = emptySig;
        stackEl.innerHTML = `<div class="compact-subtitle-row compact-subtitle-current">
          <p class="compact-primary compact-placeholder">${escapeHtml(t(hintKey))}</p>
        </div>`;
      }
      return;
    }

    if (isScroll) {
      measureEl.innerHTML = "";
      const rendered = groups.map((g, idx) => renderCompactGroupRowHtml(g, idx === groups.length - 1));
      const sig = `scroll|${prefs.compactFontSize}|${prefs.displayMode}|${rendered.map((r) => r.sig).join("||")}`;
      if (lastCompactSignature !== sig) {
        const prevTop = stackEl.scrollTop;
        lastCompactSignature = sig;
        stackEl.innerHTML = rendered.map((r) => r.html).join("");
        if (!state.compactPinnedBottom) {
          stackEl.scrollTop = prevTop;
          compactPrevScrollTop = stackEl.scrollTop;
        }
      }
      if (state.compactPinnedBottom) {
        autoScrollCompactToBottom();
      } else if (stackEl.scrollHeight - stackEl.clientHeight <= 1) {
        setCompactPinned(true);
      }
      return;
    }

    // Auto-fit mode: measure natural unclipped group heights and fit trailing groups cleanly
    const availH = contentEl.clientHeight;
    const measureRows = groups.map((g, idx) => renderCompactGroupRowHtml(g, idx === groups.length - 1));
    const fullSig = `fit|${availH}|${contentEl.clientWidth}|${prefs.compactFontSize}|${prefs.displayMode}|${measureRows.map((r) => r.sig).join("||")}`;
    if (lastCompactSignature === fullSig) return;
    lastCompactSignature = fullSig;

    measureEl.innerHTML = measureRows.map((r) => r.html).join("");
    const heights = Array.from(measureEl.children).map((child) => child.offsetHeight);
    const fitCount = availH > 0 ? fitRecentCompactGroups(heights, availH, 14) : 1;
    const visibleSlice = groups.slice(-fitCount);
    const finalRows = visibleSlice.map((g, idx) => renderCompactGroupRowHtml(g, idx === visibleSlice.length - 1));
    stackEl.innerHTML = finalRows.map((r) => r.html).join("");
    measureEl.innerHTML = "";

    // If a single long paragraph exceeds viewport height, keep tail visible
    if (stackEl.scrollHeight > stackEl.clientHeight) {
      stackEl.scrollTop = stackEl.scrollHeight;
    }
  }

  function syncScrollLatestBtn() {
    const el = document.getElementById("scroll-btn-host");
    if (!el) return;
    const inCompactScroll = state.landscapeMode && prefs.compactScrollMode === "scroll";
    const pinned = state.landscapeMode
      ? (!inCompactScroll || state.compactPinnedBottom)
      : state.pinnedBottom;
    if (pinned) {
      if (el.innerHTML !== "") el.innerHTML = "";
      return;
    }
    const label = state.unreadCount > 0 ? `${t("jumpLatest")} (${state.unreadCount})` : t("jumpLatest");
    el.innerHTML = `<button type="button" class="scroll-latest-btn" data-action="scroll-latest">${ICONS.down}<span>${escapeHtml(label)}</span></button>`;
  }

  function syncToast() {
    const el = document.getElementById("toast-host");
    if (!el) return;
    if (!state.toast) {
      el.innerHTML = "";
      return;
    }
    el.innerHTML = `<div class="toast ${state.toast.tone === "error" ? "error" : ""}" role="status">${escapeHtml(state.toast.text)}</div>`;
  }

  // Custom Floating Dropdown Engine (Desktop DropdownField Parity)
  const dropdownRegistry = new Map();

  function renderCustomDropdown({ id, value, options, disabled = false, searchable = false, onSelect }) {
    dropdownRegistry.set(id, { value, options, searchable, onSelect });
    const selected = options.find((o) => o.value === value) || options[0];
    const isOpen = Boolean(state.openDropdown && state.openDropdown.id === id);
    return `<button type="button" class="dropdown-trigger${isOpen ? " open" : ""}" data-action="toggle-dropdown" data-dd-id="${escapeHtml(id)}" aria-haspopup="listbox" aria-expanded="${isOpen}" ${disabled ? "disabled" : ""}>
      <span class="dropdown-value">${escapeHtml(selected ? selected.label : value)}</span>
      <span class="dropdown-chevron">${ICONS.chevronDown}</span>
    </button>`;
  }

  function findDropdownTrigger(ddId) {
    for (const btn of document.querySelectorAll("[data-dd-id]")) {
      if (btn.getAttribute("data-dd-id") === ddId) return btn;
    }
    return null;
  }

  function closeDropdown(restoreFocus = false) {
    if (!state.openDropdown) return;
    const prevId = state.openDropdown.id;
    state.openDropdown = null;
    const trigger = findDropdownTrigger(prevId);
    if (trigger) {
      trigger.classList.remove("open");
      trigger.setAttribute("aria-expanded", "false");
      if (restoreFocus) trigger.focus({ preventScroll: true });
    }
    const host = document.getElementById("dropdown-host");
    if (host) host.innerHTML = "";
  }

  function buildDropdownOptionsHtml(spec, query) {
    const q = String(query || "").trim().toLowerCase();
    const filtered = !q
      ? spec.options
      : spec.options.filter((opt) => `${opt.label} ${opt.description || ""} ${opt.value}`.toLowerCase().includes(q));
    if (!filtered.length) {
      return `<p class="dropdown-empty">${escapeHtml(t("searchEmpty"))}</p>`;
    }
    return filtered.map((opt) => {
      const current = opt.value === spec.value;
      return `<button type="button" role="option" aria-selected="${current}" class="dropdown-option${current ? " selected" : ""}" data-action="select-dropdown-option" data-val="${escapeHtml(opt.value)}">
        <span class="dropdown-option-copy">
          <span>${escapeHtml(opt.label)}</span>
          ${opt.description ? `<small>${escapeHtml(opt.description)}</small>` : ""}
        </span>
        ${current ? `<span class="dropdown-option-check">${ICONS.check}</span>` : ""}
      </button>`;
    }).join("");
  }

  function isPortraitRotatedRoot(rootEl) {
    return Boolean(
      state.landscapeMode
      && rootEl
      && window.matchMedia("(orientation: portrait)").matches
      && getComputedStyle(rootEl).transform !== "none",
    );
  }

  function positionDropdownMenu(menuEl, trigger) {
    const rect = trigger.getBoundingClientRect();
    if (rect.width === 0 && rect.height === 0) {
      closeDropdown(false);
      return;
    }
    const rootEl = document.getElementById("app");
    const rotated = isPortraitRotatedRoot(rootEl);
    let localLeft;
    let localTop;
    let localBottom;
    let localWidth;
    let vw;
    let vh;

    if (rotated && rootEl) {
      const rootRect = rootEl.getBoundingClientRect();
      vw = rootEl.clientWidth;
      vh = rootEl.clientHeight;
      localWidth = trigger.offsetWidth;
      localLeft = rect.top - rootRect.top;
      localTop = rootRect.right - rect.right;
      localBottom = localTop + trigger.offsetHeight;
    } else {
      vw = window.innerWidth;
      vh = window.visualViewport ? window.visualViewport.height : window.innerHeight;
      localWidth = rect.width;
      localLeft = rect.left;
      localTop = rect.top;
      localBottom = rect.bottom;
    }

    const spaceBelow = vh - localBottom - 12;
    const spaceAbove = localTop - 12;
    const placeAbove = spaceBelow < 190 && spaceAbove > spaceBelow;
    const maxH = Math.min(280, Math.max(110, Math.floor(placeAbove ? spaceAbove : spaceBelow)));
    const width = Math.min(vw - 20, Math.max(Math.round(localWidth), 200));
    const left = Math.max(10, Math.min(Math.round(localLeft), vw - width - 10));

    menuEl.setAttribute("data-side", placeAbove ? "above" : "below");
    menuEl.style.left = `${left}px`;
    menuEl.style.width = `${width}px`;
    menuEl.style.maxHeight = `${maxH}px`;
    if (placeAbove) {
      menuEl.style.top = "auto";
      menuEl.style.bottom = `${Math.round((rotated ? vh : window.innerHeight) - localTop + 6)}px`;
    } else {
      menuEl.style.bottom = "auto";
      menuEl.style.top = `${Math.round(localBottom + 6)}px`;
    }
  }

  function syncDropdownMenu(repositionOnly = false) {
    const host = document.getElementById("dropdown-host");
    if (!host) return;
    if (!state.openDropdown) {
      if (host.innerHTML !== "") host.innerHTML = "";
      return;
    }
    const { id, query } = state.openDropdown;
    const spec = dropdownRegistry.get(id);
    const trigger = findDropdownTrigger(id);
    if (!spec || !trigger || trigger.disabled) {
      closeDropdown(false);
      return;
    }
    document.querySelectorAll(".dropdown-trigger.open").forEach((el) => {
      if (el !== trigger) {
        el.classList.remove("open");
        el.setAttribute("aria-expanded", "false");
      }
    });
    trigger.classList.add("open");
    trigger.setAttribute("aria-expanded", "true");

    const existingMenu = host.querySelector(".dropdown-menu");
    if (repositionOnly && existingMenu && existingMenu.getAttribute("data-for") === id) {
      positionDropdownMenu(existingMenu, trigger);
      return;
    }

    host.innerHTML = `<div class="dropdown-menu" data-for="${escapeHtml(id)}" role="listbox">
      ${spec.searchable ? `<div class="dropdown-search-wrap">
        <span class="dropdown-search-icon">${ICONS.search}</span>
        <input type="search" class="dropdown-search" id="dropdown-search-input" placeholder="${escapeHtml(t("searchPlaceholder"))}" value="${escapeHtml(query)}" autocomplete="off" />
      </div>` : ""}
      <div class="dropdown-options" id="dropdown-options-list">${buildDropdownOptionsHtml(spec, query)}</div>
    </div>`;

    const menuEl = host.querySelector(".dropdown-menu");
    if (menuEl) positionDropdownMenu(menuEl, trigger);

    const selectedEl = host.querySelector(".dropdown-option.selected");
    if (selectedEl) selectedEl.scrollIntoView({ block: "nearest" });

    const searchInp = document.getElementById("dropdown-search-input");
    if (searchInp) {
      searchInp.addEventListener("input", () => {
        if (!state.openDropdown) return;
        state.openDropdown.query = searchInp.value;
        const listEl = document.getElementById("dropdown-options-list");
        const latestSpec = dropdownRegistry.get(state.openDropdown.id);
        if (listEl && latestSpec) {
          listEl.innerHTML = buildDropdownOptionsHtml(latestSpec, searchInp.value);
        }
      });
      searchInp.addEventListener("keydown", (ev) => {
        if (isImeComposing(ev)) return;
        if (ev.key === "Enter") {
          const firstOpt = host.querySelector(".dropdown-option");
          if (firstOpt) {
            ev.preventDefault();
            firstOpt.click();
          }
        }
      });
    }
  }
  // Persistent Inline Chatbox Composer Synchronizers
  function computeComposerSendState() {
    const cs = state.chatboxState || {};
    const d = state.chatDraft;
    const oscEnabled = Boolean(cs.osc_enabled);
    const unitextEnabled = Boolean(cs.unitext_feature_enabled && cs.unitext_enabled);
    const outputEnabled = oscEnabled || unitextEnabled;
    const bothOutputs = oscEnabled && unitextEnabled;
    const muted = Boolean(cs.vrchat_mute_status && cs.vrchat_mute_status.muted);
    const usesTranslation = d.sendMode !== "original";
    const fresh = isChatTranslationFresh();
    const translationPending = usesTranslation && !fresh;
    const preview = d.preview;
    const previewLimit = preview ? preview.limit : 144;
    const previewBlocked = Boolean(!translationPending && preview && preview.over_limit && !preview.sendable);
    const canSend = outputEnabled
      && d.busyStage === null
      && Boolean(d.original.trim())
      && (translationPending || !preview || preview.sendable);
    return {
      oscEnabled,
      unitextEnabled,
      outputEnabled,
      bothOutputs,
      muted,
      usesTranslation,
      fresh,
      translationPending,
      preview,
      previewLimit,
      previewBlocked,
      canSend,
    };
  }

  function syncComposerQuickBar() {
    const dock = document.getElementById("composer-dock");
    if (!dock) return;
    const perms = (state.hostConfig && state.hostConfig.effective_permissions) || {};
    const visibleInCurrentMode = Boolean(perms.allow_chatbox_send)
      && (!state.landscapeMode || state.compactChatboxOpen);
    if (!visibleInCurrentMode) {
      dock.hidden = true;
      syncComposerClearance();
      return;
    }
    dock.hidden = false;

    const d = state.chatDraft;
    const s = computeComposerSendState();
    const expandBtn = document.getElementById("composer-expand-btn");
    const pillBar = document.getElementById("composer-pill-bar");
    const inputLabel = document.getElementById("composer-input-label");
    const input = document.getElementById("composer-input");
    const quickMeta = document.getElementById("composer-quick-meta");
    const mutePill = document.getElementById("composer-mute-pill");
    const counter = document.getElementById("composer-counter");
    const sendBtn = document.getElementById("composer-send-btn");
    const statusEl = document.getElementById("composer-inline-status");

    if (expandBtn) {
      const label = t(state.composerDetailsOpen ? "collapseComposer" : "expandComposer");
      expandBtn.setAttribute("aria-expanded", String(state.composerDetailsOpen));
      expandBtn.setAttribute("aria-label", label);
      expandBtn.setAttribute("title", label);
    }
    if (inputLabel) inputLabel.textContent = t("composerPlaceholder");
    if (input) {
      input.placeholder = t("composerPlaceholder");
      input.disabled = d.busyStage !== null;
      if (document.activeElement !== input && input.value !== d.original) {
        input.value = d.original;
        autoResizeTextarea(input);
      }
    }
    if (pillBar) {
      pillBar.classList.toggle("over-limit", s.previewBlocked);
    }
    if (mutePill) {
      mutePill.hidden = !s.muted;
      mutePill.textContent = t("mutedBadge");
      mutePill.title = t("muteBlockedNotice");
    }
    let hasCounter = false;
    if (counter) {
      const inputChars = [...d.original].length;
      if (s.preview && !s.translationPending) {
        counter.textContent = s.preview.limit
          ? `${s.preview.char_count}/${s.preview.limit}`
          : String(s.preview.char_count);
        counter.className = `chatbox-counter${!s.preview.sendable ? " blocked" : s.preview.over_limit ? " over" : ""}`;
        hasCounter = true;
      } else {
        counter.textContent = inputChars > 0 ? String(inputChars) : "";
        counter.className = `chatbox-counter${inputChars > 144 && d.sendMode === "original" ? " over" : ""}`;
        hasCounter = inputChars > 0;
      }
    }
    if (quickMeta) {
      quickMeta.hidden = !s.muted && !hasCounter;
    }
    if (sendBtn) {
      sendBtn.disabled = !s.canSend;
      sendBtn.setAttribute("aria-label", t("sendBtnLabel"));
      sendBtn.setAttribute("title", t("sendBtnLabel"));
      const wantSpinner = d.busyStage !== null;
      if (sendBtn.dataset.spinning !== String(wantSpinner)) {
        sendBtn.dataset.spinning = String(wantSpinner);
        sendBtn.innerHTML = wantSpinner ? ICONS.spinner : ICONS.send;
      }
    }
    if (statusEl) {
      if (d.error) {
        statusEl.className = "composer-inline-status error";
        statusEl.textContent = d.error;
      } else if (!s.outputEnabled) {
        statusEl.className = "composer-inline-status error";
        statusEl.textContent = t("outputDisabledNotice");
      } else if (s.previewBlocked && s.previewLimit) {
        statusEl.className = "composer-inline-status error";
        statusEl.textContent = t("overLimitHint", { limit: s.previewLimit });
      } else {
        statusEl.className = "composer-inline-status";
        statusEl.textContent = "";
      }
    }
    syncComposerClearance();
  }

  function syncComposerDetails(forceRebuild) {
    const details = document.getElementById("composer-details");
    if (!details) return;
    if (!state.composerDetailsOpen) {
      details.hidden = true;
      return;
    }
    details.hidden = false;

    const existingTransInput = document.getElementById("composer-trans-input");
    if (!forceRebuild && existingTransInput && document.activeElement === existingTransInput) {
      // Preserve user typing & IME inside translation textarea; update only preview box & badges
      const staleEl = document.getElementById("composer-stale-tag");
      const stale = isChatTranslationStale();
      if (staleEl) staleEl.hidden = !stale;
      existingTransInput.classList.toggle("stale", stale);
      const previewHost = document.getElementById("composer-preview-host");
      if (previewHost) previewHost.innerHTML = buildComposerPreviewHtml();
      return;
    }

    const d = state.chatDraft;
    const s = computeComposerSendState();
    const ts = state.translationState;
    const allLangs = (ts && ts.supported_translation_languages) || ["ja", "en", "zh-Hans", "ko"];
    const prefTarget = preferredMicTarget();
    const selectVal = d.followTranslationSettings ? FOLLOW_TRANSLATION_VALUE : (d.customTargetLanguage || prefTarget);
    const stale = isChatTranslationStale();
    const controlsDisabled = d.busyStage !== null;

    const chatLangOptions = [
      {
        value: FOLLOW_TRANSLATION_VALUE,
        label: `${t("followTransSettings")} · ${langLabel(prefTarget)}`,
        description: prefTarget,
      },
      ...allLangs.map((code) => ({
        value: code,
        label: langLabel(code),
        description: code,
      })),
    ];
    const chatLangDropdownHtml = s.usesTranslation
      ? renderCustomDropdown({
          id: "chat-target-lang",
          value: selectVal,
          options: chatLangOptions,
          disabled: controlsDisabled,
          searchable: chatLangOptions.length > 8,
          onSelect: (val) => {
            if (val === FOLLOW_TRANSLATION_VALUE) {
              state.chatDraft.followTranslationSettings = true;
            } else {
              state.chatDraft.followTranslationSettings = false;
              state.chatDraft.customTargetLanguage = val;
            }
            state.chatDraft.preview = null;
            syncComposerQuickBar();
            syncComposerDetails(true);
            scheduleChatPreferencesSync();
            scheduleChatPreview();
          },
        })
      : "";

    details.innerHTML = `
      <div class="composer-details-header">
        <strong>${escapeHtml(t("composerOptionsTitle"))}</strong>
        <div class="composer-details-controls">
          ${s.bothOutputs ? `<div class="segmented compact">
            <button type="button" class="${d.outputTarget === "osc" ? "active" : ""}" data-action="set-chat-output" data-val="osc">${escapeHtml(t("outOsc"))}</button>
            <button type="button" class="${d.outputTarget === "unitext" ? "active" : ""}" data-action="set-chat-output" data-val="unitext">${escapeHtml(t("outUnitext"))}</button>
            <button type="button" class="${d.outputTarget === "both" ? "active" : ""}" data-action="set-chat-output" data-val="both">${escapeHtml(t("outBoth"))}</button>
          </div>` : ""}
          <div class="segmented compact">
            <button type="button" class="${d.sendMode === "original" ? "active" : ""}" data-action="set-chat-mode" data-val="original">${escapeHtml(t("sendModeOrig"))}</button>
            <button type="button" class="${d.sendMode === "translation" ? "active" : ""}" data-action="set-chat-mode" data-val="translation">${escapeHtml(t("sendModeTrans"))}</button>
            <button type="button" class="${d.sendMode === "bilingual" ? "active" : ""}" data-action="set-chat-mode" data-val="bilingual">${escapeHtml(t("sendModeBilingual"))}</button>
          </div>
        </div>
      </div>

      ${s.muted ? `<div class="alert-banner warning">${escapeHtml(t("muteBlockedNotice"))}</div>` : ""}

      ${s.usesTranslation ? `
        <div class="composer-lang-row">
          ${chatLangDropdownHtml}
          <button type="button" class="secondary-btn" ${controlsDisabled || !d.original.trim() ? "disabled" : ""} data-action="chat-translate">
            ${d.busyStage === "translate" ? ICONS.spinner : ICONS.languages}
            <span>${escapeHtml(t("previewTransBtn"))}</span>
          </button>
        </div>

        <div>
          <div class="composer-field-label">
            <span>${escapeHtml(t("transFieldLabel"))}</span>
            <span class="stale-tag" id="composer-stale-tag" ${stale ? "" : "hidden"}>${escapeHtml(t("transStaleTag"))}</span>
          </div>
          <textarea class="textarea-input ${stale ? "stale" : ""}" id="composer-trans-input" maxlength="5000" placeholder="${escapeHtml(t("chatTransPlaceholder"))}" ${controlsDisabled ? "disabled" : ""}>${escapeHtml(d.translation)}</textarea>
        </div>
      ` : ""}

      <div id="composer-preview-host">${buildComposerPreviewHtml()}</div>

      ${s.unitextEnabled || d.recent.length ? `<div class="row-between">
        <div class="recent-chips">
          ${d.recent.map((item, idx) => `<button type="button" class="recent-chip" data-action="load-recent-chat" data-idx="${idx}" title="${escapeHtml(item.original)}">${escapeHtml(item.original)}</button>`).join("")}
        </div>
        ${s.unitextEnabled ? `<button type="button" class="secondary-btn compact" data-action="clear-unitext">${escapeHtml(t("clearUnitextBtn"))}</button>` : ""}
      </div>` : ""}
    `;

    const transTa = document.getElementById("composer-trans-input");
    if (transTa) {
      transTa.addEventListener("input", () => {
        d.translation = transTa.value;
        d.translationBasis = d.translation.trim()
          ? { original: d.original, targetLanguage: effectiveChatTarget() }
          : null;
        d.error = "";
        syncComposerQuickBar();
        syncComposerDetails(false);
        scheduleChatPreview();
      });
    }
  }

  function buildComposerPreviewHtml() {
    const d = state.chatDraft;
    const s = computeComposerSendState();
    const p = s.preview;
    const chunks = !s.translationPending && p && Array.isArray(p.chunks) && p.chunks.length > 1 ? p.chunks : null;
    const truncated = Boolean(!s.translationPending && p && p.truncated);
    const cls = `chatbox-preview${s.previewBlocked ? " over-limit" : ""}${truncated ? " truncated" : ""}`;

    let badge = "";
    if (!d.original.trim()) {
      badge = "—";
    } else if (s.translationPending) {
      badge = p && p.limit ? `— / ${p.limit}` : "—";
    } else if (p) {
      if (chunks) badge = t("splitBadge", { count: chunks.length });
      else if (truncated && p.limit) badge = `${t("truncatedBadge")} · ${p.char_count} / ${p.limit}`;
      else if (p.limit) badge = `${p.char_count} / ${p.limit}`;
      else badge = String(p.char_count);
    }

    let bodyHtml;
    if (!d.original.trim()) {
      bodyHtml = `<p class="chatbox-preview-text placeholder">${escapeHtml(t("previewEmpty"))}</p>`;
    } else if (s.translationPending) {
      bodyHtml = `<p class="chatbox-preview-text placeholder">${escapeHtml(t("previewPending"))}</p>`;
    } else if (chunks) {
      bodyHtml = `<ul class="chatbox-preview-chunks">${chunks.map((c) => `<li><span>${escapeHtml(c)}</span><small>${[...c].length}${p.limit ? `/${p.limit}` : ""}</small></li>`).join("")}</ul>`;
    } else {
      const txt = (p && p.text) || d.original;
      bodyHtml = `<p class="chatbox-preview-text">${escapeHtml(txt)}</p>`;
    }

    return `<div class="${cls}">
      <div class="chatbox-preview-head">
        <span>${escapeHtml(t("previewHeading"))}</span>
        <output>${escapeHtml(badge)}</output>
      </div>
      ${bodyHtml}
    </div>`;
  }

  async function translateChatDraft() {
    const d = state.chatDraft;
    if (!d.original.trim() || d.busyStage !== null) return;
    const reqOriginal = d.original;
    const reqTarget = effectiveChatTarget();
    d.busyStage = "translate";
    d.error = "";
    syncComposerQuickBar();
    syncComposerDetails(true);
    try {
      const res = await apiFetch("/api/v1/chatbox/translate", {
        method: "POST",
        body: JSON.stringify({
          text: reqOriginal,
          target_language: reqTarget,
        }),
      });
      const data = await res.json();
      if (res.ok) {
        d.translation = data.text || "";
        d.translationOrigin = { provider: data.provider || "api", model: data.model || null };
        d.sourceLanguage = data.source_language || null;
        d.translationBasis = { original: reqOriginal, targetLanguage: reqTarget };
      } else {
        d.error = data.detail || t("transFailed");
      }
    } catch {
      d.error = t("disconnected");
    }
    d.busyStage = null;
    syncComposerQuickBar();
    syncComposerDetails(true);
    scheduleChatPreview();
  }

  async function submitChatbox() {
    const d = state.chatDraft;
    const s = computeComposerSendState();
    if (!s.canSend) return;

    const usesTranslation = d.sendMode !== "original";
    const fresh = isChatTranslationFresh();
    const autoTranslate = usesTranslation && !fresh;
    const targetLang = effectiveChatTarget();

    d.busyStage = autoTranslate ? "translate" : "send";
    d.error = "";
    syncComposerQuickBar();
    syncComposerDetails(false);

    try {
      const res = await apiFetch("/api/v1/chatbox/send", {
        method: "POST",
        body: JSON.stringify({
          original: d.original,
          translation: !usesTranslation ? null : (fresh ? d.translation : null),
          translation_origin: fresh ? d.translationOrigin : null,
          source_language: fresh ? d.sourceLanguage : null,
          target_language: usesTranslation ? targetLang : null,
          send_mode: d.sendMode,
          output_target: d.outputTarget,
          auto_translate: autoTranslate,
        }),
      });
      const data = await res.json();
      if (res.ok) {
        d.recent.unshift({
          original: data.original || d.original,
          translation: data.translation || (fresh ? d.translation : ""),
        });
        if (d.recent.length > 5) d.recent.length = 5;
        d.original = "";
        d.translation = "";
        d.translationOrigin = null;
        d.sourceLanguage = null;
        d.translationBasis = null;
        d.preview = null;
        d.busyStage = null;

        const input = document.getElementById("composer-input");
        if (input) {
          input.value = "";
          autoResizeTextarea(input);
          input.focus();
        }
        syncComposerQuickBar();
        syncComposerDetails(true);
        if (state.landscapeMode) {
          setCompactPinned(true);
          autoScrollCompactToBottom();
        } else {
          scrollToBottom(true);
        }
        showToast(t("sentToast"));
        return;
      }
      d.error = data.detail || "Send failed";
    } catch {
      d.error = t("disconnected");
    }
    d.busyStage = null;
    syncComposerQuickBar();
    syncComposerDetails(false);
  }

  // Responsive Settings Panels (View & Translation Control)
  function buildViewPanelHtml() {
    const rubyAvail = Boolean(state.ruby && state.ruby.dictionary_ready);
    const rubyOn = effectiveRubyEnabled();
    const rubyScript = effectiveRubyScript();

    return `<div class="sheet-scrim" data-action="scrim-close">
      <section class="sheet-panel" role="dialog" aria-modal="true" aria-label="${escapeHtml(t("viewDrawerTitle"))}">
        <header class="sheet-header">
          <h2>${escapeHtml(t("viewDrawerTitle"))}</h2>
          <button type="button" class="icon-btn" data-action="close-panel">${ICONS.close}</button>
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
      const activeProf = !target.use_default_model && target.backend === "api" && target.profile_id
        ? profiles.find((p) => p.id === target.profile_id)
        : null;
      const profLangs = activeProf && Array.isArray(activeProf.supported_languages) && activeProf.supported_languages.length
        ? activeProf.supported_languages
        : allLangs;
      const allowedLangs = isPlamo ? plamoLangs : profLangs;
      const routeValue = target.use_default_model
        ? "__default__"
        : target.backend === "plamo_local"
          ? "__plamo__"
          : `profile:${target.profile_id || ""}`;
      const showModelInput = Boolean(activeProf && activeProf.requires_model);

      const langOptions = allowedLangs.map((code) => ({
        value: code,
        label: langLabel(code),
        description: code,
      }));
      const routeOptions = [
        { value: "__default__", label: t("defaultRoute") },
        ...(plamoReady || isPlamo ? [{ value: "__plamo__", label: t("plamoLocal") }] : []),
        ...profiles.map((p) => ({
          value: `profile:${p.id}`,
          label: p.name,
          description: p.default_model || "",
        })),
      ];

      const langDropdownHtml = renderCustomDropdown({
        id: `target-lang-${groupKey}-${idx}`,
        value: target.target_language,
        options: langOptions,
        searchable: langOptions.length > 8,
        onSelect: (val) => {
          if (state.transDraft && state.transDraft[groupKey] && state.transDraft[groupKey][idx]) {
            state.transDraft[groupKey][idx].target_language = val;
            syncPanel();
          }
        },
      });

      const routeDropdownHtml = renderCustomDropdown({
        id: `target-route-${groupKey}-${idx}`,
        value: routeValue,
        options: routeOptions,
        searchable: routeOptions.length > 8,
        onSelect: (val) => {
          if (!state.transDraft || !state.translationState) return;
          const entry = state.transDraft[groupKey] && state.transDraft[groupKey][idx];
          if (!entry) return;
          if (val === "__default__") {
            entry.use_default_model = true;
          } else if (val === "__plamo__") {
            entry.use_default_model = false;
            entry.backend = "plamo_local";
            entry.profile_id = null;
            entry.model = state.translationState.plamo_model_id || "plamo-3-translate-0.8b-q4_k_m";
            entry.thinking_enabled = false;
            entry.reasoning_control = null;
            const pLangs = state.translationState.plamo_supported_languages || [];
            if (pLangs.length && !pLangs.includes(entry.target_language)) {
              entry.target_language = pLangs[0];
            }
          } else if (val.startsWith("profile:")) {
            const profId = val.slice("profile:".length);
            const prof = (state.translationState.translation_profiles || []).find((p) => p.id === profId);
            entry.use_default_model = false;
            entry.backend = "api";
            entry.profile_id = profId;
            entry.model = (entry.model_by_profile && entry.model_by_profile[profId])
              || (prof && prof.default_model)
              || "";
            if (prof && Array.isArray(prof.supported_languages) && prof.supported_languages.length && !prof.supported_languages.includes(entry.target_language)) {
              entry.target_language = prof.supported_languages[0];
            }
          }
          syncPanel();
        },
      });

      return `<div class="target-row">
        <div class="target-row-controls">
          ${langDropdownHtml}
          ${routeDropdownHtml}
          ${showModelInput ? `<input type="text" class="text-input" data-action="change-target-model" data-group="${groupKey}" data-idx="${idx}" placeholder="${escapeHtml(t("modelInputPlaceholder"))}" value="${escapeHtml(target.model || "")}" />` : ""}
        </div>
        ${targets.length > 1 ? `<button type="button" class="secondary-btn compact" data-action="remove-target" data-group="${groupKey}" data-idx="${idx}">${escapeHtml(t("removeTarget"))}</button>` : ""}
      </div>`;
    }).join("");
  }

  function buildTranslationPanelHtml() {
    const ts = state.translationState;
    if (!ts) return "";
    if (!state.transDraft) initTransDraft();
    const d = state.transDraft;
    const activeKind = ts.language_session && ts.language_session.kind;
    const activePresetId = activeKind === "preset" ? ts.language_session.preset_id : null;
    const presets = Array.isArray(ts.language_presets) ? ts.language_presets : [];

    return `<div class="sheet-scrim" data-action="scrim-close">
      <section class="sheet-panel" role="dialog" aria-modal="true" aria-label="${escapeHtml(t("transDrawerTitle"))}">
        <header class="sheet-header">
          <h2>${escapeHtml(t("transDrawerTitle"))}</h2>
          <button type="button" class="icon-btn" data-action="close-panel">${ICONS.close}</button>
        </header>
        <div class="sheet-body" id="trans-panel-body">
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
            ${d.speaker_targets.length < 3 ? `<button type="button" class="secondary-btn compact" data-action="add-target" data-group="speaker_targets">${escapeHtml(t("addTarget"))}</button>` : ""}
          </div>

          <div class="setting-card">
            <span class="setting-card-title">${escapeHtml(t("micTargets"))}</span>
            ${buildTargetRowsHtml("microphone_targets", d.microphone_targets)}
            ${d.microphone_targets.length < 3 ? `<button type="button" class="secondary-btn compact" data-action="add-target" data-group="microphone_targets">${escapeHtml(t("addTarget"))}</button>` : ""}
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
            <input type="text" class="text-input" id="new-preset-input" maxlength="40" placeholder="${escapeHtml(t("savePresetPlaceholder"))}" value="${escapeHtml(d.new_preset_name)}" />
            <button type="button" class="primary-btn" id="commit-trans-btn" ${state.transBusy ? "disabled" : ""} data-action="commit-trans-settings">
              ${state.transBusy ? ICONS.spinner : ""}
              <span>${escapeHtml(state.transBusy ? t("applying") : (d.new_preset_name.trim() ? `${t("applySettings")} + ${t("savePresetBtn")}` : t("applySettings")))}</span>
            </button>
          </div>
        </div>
      </section>
    </div>`;
  }

  function syncPanel() {
    const el = document.getElementById("panel-host");
    if (!el) return;
    if (!state.activePanel) {
      el.innerHTML = "";
      return;
    }
    const prevBody = el.querySelector(".sheet-body");
    const prevScroll = prevBody ? prevBody.scrollTop : 0;

    el.innerHTML = state.activePanel === "view"
      ? buildViewPanelHtml()
      : state.activePanel === "translation"
        ? buildTranslationPanelHtml()
        : "";

    const nextBody = el.querySelector(".sheet-body");
    if (nextBody && prevScroll > 0) nextBody.scrollTop = prevScroll;

    const presetInput = document.getElementById("new-preset-input");
    if (presetInput && state.transDraft) {
      presetInput.addEventListener("input", () => {
        state.transDraft.new_preset_name = presetInput.value;
        const btnSpan = document.querySelector("#commit-trans-btn span");
        if (btnSpan && !state.transBusy) {
          btnSpan.textContent = presetInput.value.trim()
            ? `${t("applySettings")} + ${t("savePresetBtn")}`
            : t("applySettings");
        }
      });
    }
    el.querySelectorAll('[data-action="change-target-model"]').forEach((inp) => {
      inp.addEventListener("input", () => {
        if (!state.transDraft) return;
        const group = inp.getAttribute("data-group");
        const idx = Number(inp.getAttribute("data-idx"));
        const entry = state.transDraft[group] && state.transDraft[group][idx];
        if (entry) {
          entry.model = inp.value;
          if (entry.profile_id) {
            entry.model_by_profile = entry.model_by_profile || {};
            entry.model_by_profile[entry.profile_id] = inp.value;
          }
        }
      });
    });
  }

  function buildAuthHtml() {
    const slots = [];
    for (let i = 0; i < 6; i += 1) {
      const ch = state.pinInput[i] || "";
      const isCursor = !state.pinBusy && i === state.pinInput.length;
      slots.push(`<div class="pin-slot ${ch ? "filled" : ""} ${isCursor ? "active" : ""}">${escapeHtml(ch)}</div>`);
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
      <span class="auth-keyboard-hint">${escapeHtml(t("authKeyboardHint"))}</span>
    </div>`;
  }

  function handlePinCharInput(key) {
    if (state.pinBusy) return;
    state.pinError = "";
    if (key === "C") {
      state.pinInput = "";
    } else if (key === "⌫") {
      state.pinInput = state.pinInput.slice(0, -1);
    } else if (state.pinInput.length < 6 && /^\d$/.test(key || "")) {
      state.pinInput += key;
      if (state.pinInput.length === 6) {
        void submitPin();
        return;
      }
    }
    syncView();
  }

  // Global Event Delegation (Click, Keyboard & Paste)
  document.addEventListener("click", async (event) => {
    const dropdownHost = document.getElementById("dropdown-host");
    const clickedInsideDropdownMenu = Boolean(dropdownHost && dropdownHost.contains(event.target));
    const clickedDropdownTrigger = event.target.closest('[data-action="toggle-dropdown"]');

    if (state.openDropdown && !clickedInsideDropdownMenu && !clickedDropdownTrigger) {
      closeDropdown(false);
    }

    // Close compact font popover when clicking outside compact-font-control
    if (state.compactFontOpen) {
      const fontCtrl = document.getElementById("compact-font-control");
      if (fontCtrl && !fontCtrl.contains(event.target)) {
        state.compactFontOpen = false;
        syncTopbar();
        wakeCompactHeader();
      }
    }

    // Close filter popover when clicking outside filter-anchor
    if (state.filterMenuOpen) {
      const filterAnchor = document.getElementById("filter-anchor");
      if (filterAnchor && !filterAnchor.contains(event.target)) {
        state.filterMenuOpen = false;
        syncTopbar();
      }
    }
    // Close upward composer popover when clicking outside composer-shell (and not in portaled dropdown)
    if (state.composerDetailsOpen && !clickedInsideDropdownMenu) {
      const shell = document.getElementById("composer-shell");
      if (shell && !shell.contains(event.target)) {
        closeDropdown(false);
        state.composerDetailsOpen = false;
        syncComposerQuickBar();
        syncComposerDetails(false);
      }
    }

    const target = event.target.closest("[data-action]");
    if (!target) return;
    const action = target.getAttribute("data-action");

    if (action === "toggle-dropdown") {
      const ddId = target.getAttribute("data-dd-id");
      if (!ddId) return;
      if (state.openDropdown && state.openDropdown.id === ddId) {
        closeDropdown(false);
      } else {
        state.openDropdown = { id: ddId, query: "" };
        syncDropdownMenu(false);
        const searchInp = document.getElementById("dropdown-search-input");
        if (searchInp && window.matchMedia("(hover: hover)").matches) {
          requestAnimationFrame(() => searchInp.focus({ preventScroll: true }));
        }
      }
      return;
    }
    if (action === "select-dropdown-option") {
      const val = target.getAttribute("data-val");
      const openInfo = state.openDropdown;
      if (!openInfo || val === null) return;
      const spec = dropdownRegistry.get(openInfo.id);
      closeDropdown(true);
      if (spec && typeof spec.onSelect === "function") {
        spec.onSelect(val);
      }
      return;
    }

    if (action === "scrim-close") {
      if (event.target === target) {
        closeDropdown(false);
        state.activePanel = null;
        syncPanel();
        syncTopbar();
      }
      return;
    }
    if (action === "close-panel") {
      closeDropdown(false);
      state.activePanel = null;
      syncPanel();
      syncTopbar();
      return;
    }
    if (action === "open-panel") {
      closeDropdown(false);
      const panel = target.getAttribute("data-panel");
      if (panel === "translation") initTransDraft();
      state.activePanel = state.activePanel === panel ? null : panel;
      state.filterMenuOpen = false;
      state.composerDetailsOpen = false;
      syncComposerQuickBar();
      syncComposerDetails(false);
      syncPanel();
      syncTopbar();
      return;
    }
    if (action === "enter-landscape") {
      await setLandscapeMode(true);
      return;
    }
    if (action === "exit-landscape") {
      await setLandscapeMode(false);
      return;
    }
    if (action === "toggle-compact-chatbox") {
      state.compactChatboxOpen = !state.compactChatboxOpen;
      state.compactFontOpen = false;
      if (!state.compactChatboxOpen) {
        state.composerDetailsOpen = false;
        closeDropdown(false);
      }
      syncTopbar();
      syncComposerQuickBar();
      syncComposerDetails(false);
      wakeCompactHeader();
      if (state.compactChatboxOpen) {
        requestAnimationFrame(() => document.getElementById("composer-input")?.focus());
      }
      return;
    }
    if (action === "toggle-compact-scroll") {
      prefs.compactScrollMode = prefs.compactScrollMode === "scroll" ? "fit" : "scroll";
      setCompactPinned(true);
      savePrefs();
      syncTopbar();
      lastCompactSignature = "";
      syncCompactStage();
      wakeCompactHeader();
      return;
    }
    if (action === "toggle-compact-font") {
      state.compactFontOpen = !state.compactFontOpen;
      syncTopbar();
      wakeCompactHeader();
      return;
    }
    if (action === "step-compact-font") {
      const delta = Number(target.getAttribute("data-delta") || "0");
      prefs.compactFontSize = normalizeCompactFontSize(prefs.compactFontSize + delta);
      savePrefs();
      applyThemeAndScale();
      syncTopbar();
      lastCompactSignature = "";
      syncCompactStage();
      wakeCompactHeader();
      return;
    }
    if (action === "toggle-filter-menu") {
      closeDropdown(false);
      state.filterMenuOpen = !state.filterMenuOpen;
      if (state.filterMenuOpen) {
        state.composerDetailsOpen = false;
        syncComposerQuickBar();
        syncComposerDetails(false);
      }
      syncTopbar();
      return;
    }
    if (action === "reset-filters") {
      prefs.showSpeaker = true;
      prefs.showMic = true;
      prefs.showChatbox = true;
      prefs.targetFilter = "all";
      savePrefs();
      syncTopbar();
      syncStage();
      return;
    }
    if (action === "toggle-composer-details") {
      closeDropdown(false);
      state.composerDetailsOpen = !state.composerDetailsOpen;
      if (state.composerDetailsOpen && state.filterMenuOpen) {
        state.filterMenuOpen = false;
        syncTopbar();
      }
      syncComposerQuickBar();
      syncComposerDetails(true);
      return;
    }
    if (action === "composer-submit") {
      await submitChatbox();
      return;
    }
    if (action === "scroll-latest") {
      if (state.landscapeMode && prefs.compactScrollMode === "scroll") {
        setCompactPinned(true);
        autoScrollCompactToBottom();
      } else {
        scrollToBottom(false);
      }
      return;
    }
    if (action === "load-older") {
      await loadOlderHistory();
      return;
    }
    if (action === "toggle-awake") {
      await setKeepAwake(!state.keepAwake);
      return;
    }
    if (action === "filter-lang") {
      prefs.targetFilter = target.getAttribute("data-lang") || "all";
      savePrefs();
      syncTopbar();
      syncStage();
      return;
    }
    if (action === "set-pref") {
      const key = target.getAttribute("data-key");
      const val = target.getAttribute("data-val");
      if (key && val) {
        prefs[key] = val;
        savePrefs();
        syncMainFragments();
      }
      return;
    }
    if (action === "toggle-pref") {
      const key = target.getAttribute("data-key");
      if (key) {
        prefs[key] = !prefs[key];
        savePrefs();
        syncMainFragments();
      }
      return;
    }
    if (action === "toggle-ruby") {
      prefs.rubyEnabled = !effectiveRubyEnabled();
      savePrefs();
      syncMainFragments();
      return;
    }
    if (action === "set-ruby-script") {
      prefs.rubyScript = target.getAttribute("data-val") || "hiragana";
      savePrefs();
      syncMainFragments();
      return;
    }
    if (action === "pin-key") {
      handlePinCharInput(target.getAttribute("data-key"));
      return;
    }
    if (action === "copy-sub") {
      const id = Number(target.getAttribute("data-id"));
      const sub = state.subtitles.find((s) => s.id === id);
      if (!sub) return;
      const ok = await copyTextUniversal(buildCopyPayloadForSubtitle(sub));
      if (ok) {
        state.copiedSubId = id;
        syncStage();
        showToast(t("copySuccess"));
        window.setTimeout(() => {
          if (state.copiedSubId === id) {
            state.copiedSubId = null;
            syncStage();
          }
        }, 1600);
      } else {
        showToast(t("copyFailed"), "error");
      }
      return;
    }
    if (action === "translate-sub") {
      const id = Number(target.getAttribute("data-id"));
      if (!Number.isInteger(id) || state.translatingIds.has(id)) return;
      state.translatingIds.add(id);
      syncStage();
      try {
        const res = await apiFetch(`/api/v1/subtitles/${id}/translate`, { method: "POST", body: "{}" });
        if (!res.ok) {
          const data = await res.json().catch(() => ({}));
          state.translatingIds.delete(id);
          let set = state.failedTranslations.get(id);
          if (!set) {
            set = new Set();
            state.failedTranslations.set(id, set);
          }
          set.add("default");
          syncStage();
          showToast(data.detail || t("transFailed"), "error");
        }
      } catch {
        state.translatingIds.delete(id);
        syncStage();
        showToast(t("disconnected"), "error");
      }
      return;
    }
    if (action === "switch-session") {
      const mode = target.getAttribute("data-mode");
      const presetId = target.getAttribute("data-id");
      const body = mode === "preset" ? { mode: "preset", preset_id: presetId } : { mode: "global" };
      state.transBusy = true;
      state.transError = "";
      syncPanel();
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
      syncMainFragments();
      scheduleChatPreview();
      return;
    }
    if (action === "set-trans-mode" && state.transDraft) {
      state.transDraft.translation_mode = target.getAttribute("data-val") || "automatic";
      syncPanel();
      return;
    }
    if (action === "toggle-trans-bool" && state.transDraft) {
      const key = target.getAttribute("data-key");
      if (key) state.transDraft[key] = !state.transDraft[key];
      syncPanel();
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
        syncPanel();
      }
      return;
    }
    if (action === "remove-target" && state.transDraft) {
      const group = target.getAttribute("data-group");
      const idx = Number(target.getAttribute("data-idx"));
      const list = state.transDraft[group];
      if (Array.isArray(list) && list.length > 1 && list[idx]) {
        list.splice(idx, 1);
        syncPanel();
      }
      return;
    }
    if (action === "commit-trans-settings" && state.transDraft && state.translationState) {
      state.transBusy = true;
      state.transError = "";
      syncPanel();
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
      syncMainFragments();
      scheduleChatPreview();
      return;
    }
    if (action === "set-chat-mode") {
      state.chatDraft.sendMode = target.getAttribute("data-val") || "bilingual";
      state.chatDraft.preview = null;
      state.chatDraft.error = "";
      syncComposerQuickBar();
      syncComposerDetails(true);
      scheduleChatPreferencesSync();
      scheduleChatPreview();
      return;
    }
    if (action === "set-chat-output") {
      state.chatDraft.outputTarget = target.getAttribute("data-val") || "both";
      state.chatDraft.preview = null;
      syncComposerQuickBar();
      syncComposerDetails(true);
      scheduleChatPreferencesSync();
      scheduleChatPreview();
      return;
    }
    if (action === "chat-translate") {
      await translateChatDraft();
      return;
    }
    if (action === "load-recent-chat") {
      const idx = Number(target.getAttribute("data-idx"));
      const item = state.chatDraft.recent[idx];
      if (item) {
        state.chatDraft.original = item.original;
        state.chatDraft.translation = item.translation || "";
        state.chatDraft.translationBasis = item.translation
          ? { original: item.original, targetLanguage: effectiveChatTarget() }
          : null;
        const input = document.getElementById("composer-input");
        if (input) {
          input.value = item.original;
          autoResizeTextarea(input);
          input.focus();
        }
        syncComposerQuickBar();
        syncComposerDetails(true);
        scheduleChatPreview();
      }
      return;
    }
    if (action === "clear-unitext") {
      try {
        const res = await apiFetch("/api/v1/chatbox/clear-unitext", { method: "POST", body: "{}" });
        if (res.ok) showToast(t("unitextClearedToast"));
      } catch { /* ignore */ }
    }
  });

  window.addEventListener("scroll", (ev) => {
    if (!state.openDropdown) return;
    const host = document.getElementById("dropdown-host");
    if (host && host.contains(ev.target)) return;
    syncDropdownMenu(true);
  }, { capture: true, passive: true });

  window.addEventListener("resize", () => {
    if (state.openDropdown) syncDropdownMenu(true);
  }, { passive: true });

  // Global Keyboard Support: Auth PIN Entry, Dropdown Navigation & Escape Closing
  document.addEventListener("keydown", (event) => {
    if (isImeComposing(event)) return;
    if (shellMode === "auth" && !state.authenticated && state.requireAuth) {
      if (event.ctrlKey || event.metaKey || event.altKey) return;
      if (/^\d$/.test(event.key)) {
        event.preventDefault();
        handlePinCharInput(event.key);
      } else if (event.key === "Backspace") {
        event.preventDefault();
        handlePinCharInput("⌫");
      } else if (event.key === "Escape" || event.key === "Delete") {
        event.preventDefault();
        handlePinCharInput("C");
      } else if (event.key === "Enter" && state.pinInput.length === 6) {
        event.preventDefault();
        void submitPin();
      }
      return;
    }

    if (state.openDropdown && (event.key === "ArrowDown" || event.key === "ArrowUp")) {
      const host = document.getElementById("dropdown-host");
      const items = host ? Array.from(host.querySelectorAll(".dropdown-option")) : [];
      if (items.length > 0) {
        event.preventDefault();
        const idx = items.indexOf(document.activeElement);
        const nextIdx = event.key === "ArrowUp"
          ? (idx <= 0 ? items.length - 1 : idx - 1)
          : (idx + 1) % items.length;
        items[nextIdx]?.focus();
      }
      return;
    }

    if (event.key === "Escape") {
      if (state.openDropdown) {
        event.preventDefault();
        closeDropdown(true);
      } else if (state.compactFontOpen) {
        event.preventDefault();
        state.compactFontOpen = false;
        syncTopbar();
        wakeCompactHeader();
      } else if (state.activePanel) {
        event.preventDefault();
        state.activePanel = null;
        syncPanel();
        syncTopbar();
      } else if (state.filterMenuOpen) {
        event.preventDefault();
        state.filterMenuOpen = false;
        syncTopbar();
      } else if (state.composerDetailsOpen) {
        event.preventDefault();
        state.composerDetailsOpen = false;
        syncComposerQuickBar();
        syncComposerDetails(false);
        document.getElementById("composer-input")?.focus();
      } else if (state.landscapeMode && state.compactChatboxOpen) {
        event.preventDefault();
        state.compactChatboxOpen = false;
        syncTopbar();
        syncComposerQuickBar();
        wakeCompactHeader();
      } else if (state.landscapeMode) {
        event.preventDefault();
        void setLandscapeMode(false);
      }
    }
  });

  // Sync native browser Fullscreen exit & wake idle compact header on user interaction
  const onNativeFullscreenChange = () => {
    const inFs = Boolean(document.fullscreenElement || document.webkitFullscreenElement);
    if (!inFs && enteredNativeFullscreen && state.landscapeMode) {
      enteredNativeFullscreen = false;
      void setLandscapeMode(false);
    } else if (state.landscapeMode) {
      scheduleCompactReflow();
    }
  };
  document.addEventListener("fullscreenchange", onNativeFullscreenChange);
  document.addEventListener("webkitfullscreenchange", onNativeFullscreenChange);

  ["pointerdown", "pointermove", "touchstart", "wheel", "keydown"].forEach((evName) => {
    document.addEventListener(evName, () => {
      if (state.landscapeMode) wakeCompactHeader();
    }, { passive: true });
  });

  document.addEventListener("selectionchange", () => {
    if (!state.landscapeMode) return;
    const compactEl = document.getElementById("compact-stage");
    const sel = window.getSelection();
    const hasSel = Boolean(
      compactEl
      && sel
      && !sel.isCollapsed
      && (compactEl.contains(sel.anchorNode) || compactEl.contains(sel.focusNode)),
    );
    if (hasSel !== state.compactSelectionFrozen) {
      state.compactSelectionFrozen = hasSel;
      if (!hasSel) scheduleCompactReflow();
    }
  });

  // Clipboard Paste Support on Auth PIN Screen
  document.addEventListener("paste", (event) => {
    if (shellMode !== "auth" || state.authenticated || !state.requireAuth || state.pinBusy) return;
    const raw = (event.clipboardData && event.clipboardData.getData("text")) || "";
    const digits = raw.replace(/\D/g, "").slice(0, 6);
    if (!digits) return;
    event.preventDefault();
    state.pinError = "";
    state.pinInput = digits;
    if (state.pinInput.length === 6) {
      void submitPin();
    } else {
      syncView();
    }
  });

  // Soft Keyboard Dynamic Viewport & Screen Unlock Instant Reconnect
  if (window.visualViewport) {
    const syncViewport = () => {
      const vv = window.visualViewport;
      document.documentElement.style.setProperty("--app-vh", `${Math.round(vv.height)}px`);
      if (vv.offsetTop > 0) {
        window.scrollTo(0, 0);
      }
      if (state.landscapeMode) {
        if (prefs.compactScrollMode === "scroll") autoScrollCompactToBottom();
        else scheduleCompactReflow();
      } else if (state.pinnedBottom) {
        autoScrollStageToBottom();
      }
    };
    window.visualViewport.addEventListener("resize", syncViewport);
    window.visualViewport.addEventListener("scroll", syncViewport);
    syncViewport();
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
