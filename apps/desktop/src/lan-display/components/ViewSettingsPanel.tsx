import { useTranslation } from "react-i18next";
import { X } from "lucide-react";

import type { JaRubyScript } from "../../shared/protocol/ruby.ts";
import { effectiveRubyEnabled, effectiveRubyScript } from "../ruby.ts";
import type {
  HostConfig,
  LanDisplayMode,
  LanDisplayPrefs,
  LanFontScale,
  LanLocale,
  LanRubySnapshot,
  LanTheme,
} from "../types.ts";

export interface ViewSettingsPanelProps {
  prefs: LanDisplayPrefs;
  hostConfig: HostConfig;
  ruby: LanRubySnapshot;
  keepAwake: boolean;
  onClose: () => void;
  onSetPref: <K extends "displayMode" | "scale" | "theme" | "locale">(
    key: K,
    value: LanDisplayPrefs[K],
  ) => void;
  onTogglePref: (key: "showPartials" | "showSpeaker" | "showMic" | "showChatbox") => void;
  onToggleAwake: () => void;
  onToggleRuby: () => void;
  onSetRubyScript: (script: JaRubyScript) => void;
}

export function ViewSettingsPanel({
  prefs,
  hostConfig,
  ruby,
  keepAwake,
  onClose,
  onSetPref,
  onTogglePref,
  onToggleAwake,
  onToggleRuby,
  onSetRubyScript,
}: ViewSettingsPanelProps) {
  const { t } = useTranslation();
  const rubyAvail = Boolean(ruby.dictionary_ready);
  const rubyOn = effectiveRubyEnabled(ruby, prefs);
  const rubyScript = effectiveRubyScript(ruby, prefs);
  const hasAnySourceToggle =
    hostConfig.include_speaker || hostConfig.include_microphone || hostConfig.include_chatbox;

  const displayModes: Array<{ val: LanDisplayMode; label: string }> = [
    { val: "translation_first", label: t("lanDisplay.modeTransFirst") },
    { val: "translation_only", label: t("lanDisplay.modeTransOnly") },
    { val: "original_first", label: t("lanDisplay.modeOrigFirst") },
  ];

  const scales: Array<{ val: LanFontScale; label: string }> = [
    { val: "sm", label: t("lanDisplay.scaleSm") },
    { val: "md", label: t("lanDisplay.scaleMd") },
    { val: "lg", label: t("lanDisplay.scaleLg") },
    { val: "xl", label: t("lanDisplay.scaleXl") },
  ];

  const themes: Array<{ val: LanTheme; label: string }> = [
    { val: "dark", label: t("lanDisplay.themeDark") },
    { val: "oled", label: t("lanDisplay.themeOled") },
    { val: "light", label: t("lanDisplay.themeLight") },
  ];

  const locales: Array<{ val: LanLocale; label: string }> = [
    { val: "zh-CN", label: "简体中文" },
    { val: "zh-Hant", label: "繁體中文" },
    { val: "ja-JP", label: "日本語" },
    { val: "en-US", label: "English" },
  ];

  return (
    <div
      className="sheet-scrim"
      data-action="scrim-close"
      onClick={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <section
        className="sheet-panel"
        role="dialog"
        aria-modal="true"
        aria-label={t("lanDisplay.viewDrawerTitle")}
      >
        <header className="sheet-header">
          <h2>{t("lanDisplay.viewDrawerTitle")}</h2>
          <button
            type="button"
            className="icon-btn"
            data-action="close-panel"
            onClick={onClose}
          >
            <X aria-hidden="true" />
          </button>
        </header>

        <div className="sheet-body">
          <div className="setting-card">
            <span className="setting-card-title">{t("lanDisplay.displayMode")}</span>
            <div className="segmented">
              {displayModes.map((m) => (
                <button
                  key={m.val}
                  type="button"
                  className={prefs.displayMode === m.val ? "active" : ""}
                  data-action="set-pref"
                  data-key="displayMode"
                  data-val={m.val}
                  onClick={() => onSetPref("displayMode", m.val)}
                >
                  {m.label}
                </button>
              ))}
            </div>
          </div>

          <div className="setting-card">
            <span className="setting-card-title">{t("lanDisplay.fontSize")}</span>
            <div className="segmented">
              {scales.map((s) => (
                <button
                  key={s.val}
                  type="button"
                  className={prefs.scale === s.val ? "active" : ""}
                  data-action="set-pref"
                  data-key="scale"
                  data-val={s.val}
                  onClick={() => onSetPref("scale", s.val)}
                >
                  {s.label}
                </button>
              ))}
            </div>
          </div>

          <div className="setting-card">
            <span className="setting-card-title">{t("lanDisplay.theme")}</span>
            <div className="segmented">
              {themes.map((th) => (
                <button
                  key={th.val}
                  type="button"
                  className={prefs.theme === th.val ? "active" : ""}
                  data-action="set-pref"
                  data-key="theme"
                  data-val={th.val}
                  onClick={() => onSetPref("theme", th.val)}
                >
                  {th.label}
                </button>
              ))}
            </div>
          </div>

          <div className="setting-card">
            <div className="row-between">
              <div className="row-label">
                <strong>{t("lanDisplay.keepAwake")}</strong>
                <small>{t("lanDisplay.keepAwakeHint")}</small>
              </div>
              <button
                type="button"
                className="switch-btn"
                role="switch"
                aria-checked={keepAwake}
                data-action="toggle-awake"
                onClick={onToggleAwake}
              >
                <span />
              </button>
            </div>
            <div className="row-between">
              <div className="row-label">
                <strong>{t("lanDisplay.showPartials")}</strong>
              </div>
              <button
                type="button"
                className="switch-btn"
                role="switch"
                aria-checked={prefs.showPartials}
                data-action="toggle-pref"
                data-key="showPartials"
                onClick={() => onTogglePref("showPartials")}
              >
                <span />
              </button>
            </div>
          </div>

          {rubyAvail && (
            <div className="setting-card">
              <div className="row-between">
                <div className="row-label">
                  <strong>{t("lanDisplay.rubyTitle")}</strong>
                </div>
                <button
                  type="button"
                  className="switch-btn"
                  role="switch"
                  aria-checked={rubyOn}
                  data-action="toggle-ruby"
                  onClick={onToggleRuby}
                >
                  <span />
                </button>
              </div>
              {rubyOn && (
                <div className="segmented">
                  <button
                    type="button"
                    className={rubyScript === "hiragana" ? "active" : ""}
                    data-action="set-ruby-script"
                    data-val="hiragana"
                    onClick={() => onSetRubyScript("hiragana")}
                  >
                    {t("lanDisplay.scriptHiragana")}
                  </button>
                  <button
                    type="button"
                    className={rubyScript === "katakana" ? "active" : ""}
                    data-action="set-ruby-script"
                    data-val="katakana"
                    onClick={() => onSetRubyScript("katakana")}
                  >
                    {t("lanDisplay.scriptKatakana")}
                  </button>
                  <button
                    type="button"
                    className={rubyScript === "romaji_hepburn" ? "active" : ""}
                    data-action="set-ruby-script"
                    data-val="romaji_hepburn"
                    onClick={() => onSetRubyScript("romaji_hepburn")}
                  >
                    {t("lanDisplay.scriptRomaji")}
                  </button>
                </div>
              )}
            </div>
          )}

          {hasAnySourceToggle && (
            <div className="setting-card">
              <span className="setting-card-title">{t("lanDisplay.sourceFilter")}</span>
              {hostConfig.include_speaker && (
                <div className="row-between">
                  <div className="row-label">
                    <strong>{t("lanDisplay.srcSpeaker")}</strong>
                  </div>
                  <button
                    type="button"
                    className="switch-btn"
                    role="switch"
                    aria-checked={prefs.showSpeaker}
                    data-action="toggle-pref"
                    data-key="showSpeaker"
                    onClick={() => onTogglePref("showSpeaker")}
                  >
                    <span />
                  </button>
                </div>
              )}
              {hostConfig.include_microphone && (
                <div className="row-between">
                  <div className="row-label">
                    <strong>{t("lanDisplay.srcMic")}</strong>
                  </div>
                  <button
                    type="button"
                    className="switch-btn"
                    role="switch"
                    aria-checked={prefs.showMic}
                    data-action="toggle-pref"
                    data-key="showMic"
                    onClick={() => onTogglePref("showMic")}
                  >
                    <span />
                  </button>
                </div>
              )}
              {hostConfig.include_chatbox && (
                <div className="row-between">
                  <div className="row-label">
                    <strong>{t("lanDisplay.srcChatbox")}</strong>
                  </div>
                  <button
                    type="button"
                    className="switch-btn"
                    role="switch"
                    aria-checked={prefs.showChatbox}
                    data-action="toggle-pref"
                    data-key="showChatbox"
                    onClick={() => onTogglePref("showChatbox")}
                  >
                    <span />
                  </button>
                </div>
              )}
            </div>
          )}

          <div className="setting-card">
            <span className="setting-card-title">{t("lanDisplay.uiLang")}</span>
            <div className="segmented">
              {locales.map((loc) => (
                <button
                  key={loc.val}
                  type="button"
                  className={prefs.locale === loc.val ? "active" : ""}
                  data-action="set-pref"
                  data-key="locale"
                  data-val={loc.val}
                  onClick={() => onSetPref("locale", loc.val)}
                >
                  {loc.label}
                </button>
              ))}
            </div>
          </div>
        </div>
      </section>
    </div>
  );
}
