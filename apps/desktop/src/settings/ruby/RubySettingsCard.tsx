import { BookOpenText } from "lucide-react";
import { useState, type CSSProperties } from "react";
import { useTranslation } from "react-i18next";

import { RubyText } from "../../ruby/RubyText";
import { useRubyAssets } from "../../ruby/useRubyAssets";
import {
  normalizeRubySettings,
  type JaRubyScript,
  type RubyAnkiExportMode,
  type RubyRun,
  type RubySettings,
} from "../../shared/protocol/ruby";
import type { FeatureSettings } from "../types";
import { PreferenceToggle, RangeField, Select } from "../SettingsControls";
import { LocalPanelStatusGate } from "../shared/LocalPanelStatusGate";
import { RubyDictionaryRow } from "./RubyDictionaryManagerPanel";

const PREVIEW_TEXT = "今日は食べ物を申し込む / 株式会社";

const STATIC_PREVIEW_RUNS: Record<JaRubyScript, RubyRun[]> = {
  hiragana: [
    { k: "ruby", b: "今日", r: "きょう" },
    { k: "plain", t: "は" },
    { k: "ruby", b: "食", r: "た" },
    { k: "plain", t: "べ" },
    { k: "ruby", b: "物", r: "もの" },
    { k: "plain", t: "を" },
    { k: "ruby", b: "申", r: "もう" },
    { k: "plain", t: "し" },
    { k: "ruby", b: "込", r: "こ" },
    { k: "plain", t: "む / " },
    { k: "ruby", b: "株式", r: "かぶしき" },
    { k: "ruby", b: "会社", r: "がいしゃ" },
  ],
  katakana: [
    { k: "ruby", b: "今日", r: "キョウ" },
    { k: "plain", t: "は" },
    { k: "ruby", b: "食", r: "タ" },
    { k: "plain", t: "べ" },
    { k: "ruby", b: "物", r: "モノ" },
    { k: "plain", t: "を" },
    { k: "ruby", b: "申", r: "モウ" },
    { k: "plain", t: "し" },
    { k: "ruby", b: "込", r: "コ" },
    { k: "plain", t: "む / " },
    { k: "ruby", b: "株式", r: "カブシキ" },
    { k: "ruby", b: "会社", r: "ガイシャ" },
  ],
  romaji_hepburn: [
    { k: "ruby", b: "今日", r: "kyō" },
    { k: "ruby", b: "は", r: "wa" },
    { k: "ruby", b: "食べ", r: "tabe" },
    { k: "ruby", b: "物", r: "mono" },
    { k: "ruby", b: "を", r: "o" },
    { k: "ruby", b: "申し込む", r: "mōshikomu" },
    { k: "plain", t: " / " },
    { k: "ruby", b: "株式", r: "kabushiki" },
    { k: "ruby", b: "会社", r: "gaisha" },
  ],
};

export function RubySettingsCard({
  ruby: rawRuby,
  features,
  locale,
  disabled = false,
  onChange,
}: {
  ruby?: Partial<RubySettings> | null;
  features: FeatureSettings;
  locale: string;
  disabled?: boolean;
  onChange: (updater: (current: RubySettings) => RubySettings) => void;
}) {
  const { t } = useTranslation();
  const ruby = normalizeRubySettings(rawRuby);
  const rubyAssets = useRubyAssets(true);
  const [previewScale, setPreviewScale] = useState<number | null>(null);
  const effectiveScale = previewScale ?? ruby.font_scale;
  const script = ruby.languages.ja.script;
  const dictReady = rubyAssets.asset?.state === "ready";
  const surfacesDisabled = disabled || !ruby.enabled;

  const update = (patcher: (current: RubySettings) => RubySettings) => {
    onChange((prev) => patcher(normalizeRubySettings(prev)));
  };

  return (
    <div
      className="translation-config-row translation-ruby-row"
      role="region"
      aria-labelledby="translation-ruby-title"
    >
      <div className="translation-config-title">
        <BookOpenText size={17} />
        <span>
          <strong id="translation-ruby-title">{t("settings.ruby.title")}</strong>
        </span>
      </div>

      <div className="ruby-settings-stack">
        <div className="ruby-master-toggle">
          <PreferenceToggle
            title={t("settings.ruby.enable")}
            checked={ruby.enabled}
            disabled={disabled}
            onChange={(enabled) => update((cur) => ({ ...cur, enabled }))}
          />
        </div>

        <div className="ruby-inline-dictionary">
          <LocalPanelStatusGate
            ready={Boolean(rubyAssets.asset)}
            loading={rubyAssets.loading}
            error={rubyAssets.error}
            checkingLabel={t("common.loading")}
            disabled={disabled}
            onRetry={rubyAssets.retry}
          >
            {rubyAssets.asset ? (
              <div className="model-list">
                <RubyDictionaryRow locale={locale} disabled={disabled} rubyAssets={rubyAssets} />
              </div>
            ) : null}
          </LocalPanelStatusGate>
        </div>

        <div className="ruby-style-card">
          <div className={`ruby-setting-row${disabled ? " disabled" : ""}`}>
            <div className="ruby-setting-label">
              <strong>{t("settings.ruby.jaScript")}</strong>
            </div>
            <Select
              label={t("settings.ruby.jaScript")}
              value={script}
              options={[
                { value: "hiragana", label: t("settings.ruby.scripts.hiragana") },
                { value: "katakana", label: t("settings.ruby.scripts.katakana") },
                { value: "romaji_hepburn", label: t("settings.ruby.scripts.romaji_hepburn") },
              ]}
              disabled={disabled}
              hideLabel
              onChange={(value) =>
                update((cur) => ({
                  ...cur,
                  languages: {
                    ...cur.languages,
                    ja: { ...cur.languages.ja, script: value as JaRubyScript },
                  },
                }))}
            />
          </div>

          <div className="ruby-scale-row">
            <RangeField
              label={t("settings.ruby.fontScale")}
              value={ruby.font_scale}
              min={0.4}
              max={0.8}
              step={0.05}
              disabled={disabled}
              formatValue={(val) => `${Math.round(val * 100)}%`}
              onPreview={(val) => setPreviewScale(val)}
              onCommit={(font_scale) => {
                setPreviewScale(null);
                update((cur) => ({ ...cur, font_scale: Number(font_scale.toFixed(2)) }));
              }}
            />
          </div>

          <div
            className="ruby-preview-card"
            style={{ "--vrcs-ruby-scale": String(effectiveScale) } as CSSProperties}
          >
            <span className="ruby-preview-label">{t("settings.ruby.preview")}</span>
            <p className="ruby-preview-sentence" lang="ja">
              {dictReady ? (
                <RubyText text={PREVIEW_TEXT} language="ja" previewScript={script} />
              ) : (
                <span className="vrcs-ruby-inline has-ruby">
                  {STATIC_PREVIEW_RUNS[script].map((run, idx) =>
                    run.k === "ruby" ? (
                      <ruby key={idx} className="vrcs-ruby">
                        {run.b}
                        <rt aria-hidden="true">{run.r}</rt>
                      </ruby>
                    ) : (
                      run.t
                    ),
                  )}
                </span>
              )}
            </p>
          </div>
        </div>

        <div className="ruby-surfaces-card">
          <PreferenceToggle
            title={t("settings.ruby.surfaces.desktop")}
            checked={ruby.surfaces.desktop}
            disabled={surfacesDisabled}
            onChange={(desktop) =>
              update((cur) => ({ ...cur, surfaces: { ...cur.surfaces, desktop } }))}
          />
          <PreferenceToggle
            title={t("settings.ruby.surfaces.compact")}
            checked={ruby.surfaces.compact}
            disabled={surfacesDisabled}
            onChange={(compact) =>
              update((cur) => ({ ...cur, surfaces: { ...cur.surfaces, compact } }))}
          />
          {features.lan_display && (
            <PreferenceToggle
              title={t("settings.ruby.surfaces.lanDisplay")}
              checked={ruby.surfaces.lan_display}
              disabled={surfacesDisabled}
              onChange={(lan_display) =>
                update((cur) => ({ ...cur, surfaces: { ...cur.surfaces, lan_display } }))}
            />
          )}
          {features.vr_overlay && (
            <>
              <PreferenceToggle
                title={t("settings.ruby.surfaces.vrHeadset")}
                checked={ruby.surfaces.vr_headset}
                disabled={surfacesDisabled}
                onChange={(vr_headset) =>
                  update((cur) => ({ ...cur, surfaces: { ...cur.surfaces, vr_headset } }))}
              />
              <PreferenceToggle
                title={t("settings.ruby.surfaces.vrPanel")}
                checked={ruby.surfaces.vr_panel}
                disabled={surfacesDisabled}
                onChange={(vr_panel) =>
                  update((cur) => ({ ...cur, surfaces: { ...cur.surfaces, vr_panel } }))}
              />
            </>
          )}
          {features.anki && (
            <div className={`ruby-setting-row${surfacesDisabled ? " disabled" : ""}`}>
              <div className="ruby-setting-label">
                <strong>{t("settings.ruby.surfaces.ankiExport")}</strong>
              </div>
              <Select
                label={t("settings.ruby.surfaces.ankiExport")}
                value={ruby.surfaces.anki_export}
                options={[
                  { value: "off", label: t("settings.ruby.ankiModes.off") },
                  { value: "back_only", label: t("settings.ruby.ankiModes.back_only") },
                  { value: "front_and_back", label: t("settings.ruby.ankiModes.front_and_back") },
                ]}
                disabled={surfacesDisabled}
                hideLabel
                onChange={(value) =>
                  update((cur) => ({
                    ...cur,
                    surfaces: { ...cur.surfaces, anki_export: value as RubyAnkiExportMode },
                  }))}
              />
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
