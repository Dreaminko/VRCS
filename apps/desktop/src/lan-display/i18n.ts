import i18n from "i18next";
import { initReactI18next } from "react-i18next";

import enUS from "../i18n/locales/en-US.json";
import jaJP from "../i18n/locales/ja-JP.json";
import zhCN from "../i18n/locales/zh-CN.json";
import zhHant from "../i18n/locales/zh-Hant.json";
import type { LanLocale } from "./types.ts";

function pickCompanionBundle(doc: {
  translation: {
    lanDisplay: Record<string, string>;
    common: {
      dropdownSearchPlaceholder: string;
      dropdownEmpty: string;
    };
  };
}) {
  return {
    translation: {
      lanDisplay: doc.translation.lanDisplay,
      common: {
        dropdownSearchPlaceholder: doc.translation.common.dropdownSearchPlaceholder,
        dropdownEmpty: doc.translation.common.dropdownEmpty,
      },
    },
  };
}

export const COMPANION_I18N_RESOURCES: Record<LanLocale, ReturnType<typeof pickCompanionBundle>> = {
  "en-US": pickCompanionBundle(enUS),
  "ja-JP": pickCompanionBundle(jaJP),
  "zh-CN": pickCompanionBundle(zhCN),
  "zh-Hant": pickCompanionBundle(zhHant),
};

let initialized = false;

export function ensureLanDisplayI18n(initialLocale: LanLocale): typeof i18n {
  if (!initialized) {
    initialized = true;
    void i18n.use(initReactI18next).init({
      resources: COMPANION_I18N_RESOURCES,
      lng: initialLocale,
      fallbackLng: "en-US",
      supportedLngs: ["en-US", "ja-JP", "zh-CN", "zh-Hant"],
      interpolation: { escapeValue: false },
      returnEmptyString: false,
      react: { useSuspense: false },
    });
  } else if (i18n.language !== initialLocale) {
    void i18n.changeLanguage(initialLocale);
  }
  return i18n;
}
