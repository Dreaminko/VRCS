import { invoke, isTauri } from "@tauri-apps/api/core";
import { useState } from "react";
import { useTranslation } from "react-i18next";
import projectLinks from "../about/project-links.json";
import { isAlibabaChinaMainland } from "./provider-catalog";

export const ALIBABA_FREE_TIER_ERROR = "asr.alibaba_free_tier_exhausted";

export function AlibabaQuotaHelp({ detail, region, provider, onChangeSource }: {
  detail?: string;
  region?: string;
  provider?: string;
  onChangeSource: () => void;
}) {
  const { t, i18n } = useTranslation();
  const [openFailed, setOpenFailed] = useState(false);
  const chinese = (i18n.resolvedLanguage ?? i18n.language).startsWith("zh");
  const internationalGuide = chinese ? "alibabaQuotaGuideZh" : "alibabaQuotaGuide";
  const isChinaMainland = isAlibabaChinaMainland(provider, region);
  const target = isChinaMainland ? "alibabaChinaQuotaGuide" : internationalGuide;

  return <div className="alibaba-quota-help">
    <div>
      <button type="button" onClick={onChangeSource}>{t("settings.recognition.changeSource")}</button>
      <a href={projectLinks[target]} target="_blank" rel="noopener noreferrer" onClick={(event) => {
        if (!isTauri()) return;
        event.preventDefault();
        setOpenFailed(false);
        void invoke("open_project_link", { target }).catch(() => setOpenFailed(true));
      }}>{t("settings.recognition.quotaGuide")}</a>
    </div>
    {openFailed && <small role="status">{t("settings.about.openFailed")}</small>}
    {detail && <details><summary>{t("visionWindow.errorDetail")}</summary><code>{detail}</code></details>}
  </div>;
}
