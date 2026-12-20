import { useEffect, useMemo, useState } from "react";
import { isTauri } from "@tauri-apps/api/core";
import { RotateCcw } from "lucide-react";
import { useTranslation } from "react-i18next";

import {
  formatCssFontFamily,
  getCachedSystemFonts,
  listSystemFonts,
  sanitizeFontFamilyName,
  type SystemFontInfo,
} from "../../shared/custom-font";
import { useCustomFont } from "../../shared/useCustomFont";
import { DropdownField, type DropdownOption } from "../../shared/ui/DropdownField";
import { InlineAlert } from "../../shared/ui/InlineAlert";

const DEFAULT_OPTION_VALUE = "__default__";
const SYSTEM_VALUE_PREFIX = "system:";
const CUSTOM_CREATE_PREFIX = "custom:";

/** System UI font selector in general settings. */
export function FontSettings({
  disabled = false,
}: {
  disabled?: boolean;
}) {
  const { t, i18n } = useTranslation();
  const {
    customFontPreference,
    selectDefaultFont,
    selectSystemFont,
  } = useCustomFont();
  const nativeAvailable = isTauri();
  const locale = i18n.resolvedLanguage ?? i18n.language ?? "en-US";
  const [systemFonts, setSystemFonts] = useState<SystemFontInfo[]>(
    () => (nativeAvailable ? getCachedSystemFonts(locale) ?? [] : []),
  );
  const [dropdownOpen, setDropdownOpen] = useState(false);
  const [loadingFonts, setLoadingFonts] = useState(false);
  const [busy, setBusy] = useState(false);
  const [errorKey, setErrorKey] = useState("");

  useEffect(() => {
    if (!nativeAvailable) return;
    const cached = getCachedSystemFonts(locale);
    if (cached) {
      setSystemFonts(cached);
      setLoadingFonts(false);
      return;
    }
    if (!dropdownOpen) {
      setSystemFonts([]);
      setLoadingFonts(false);
      return;
    }
    let cancelled = false;
    setLoadingFonts(true);
    void listSystemFonts(locale).then(
      (fonts) => {
        if (cancelled) return;
        setSystemFonts(fonts);
        setLoadingFonts(false);
      },
      () => {
        if (cancelled) return;
        setErrorKey("settings.system.fontListFailed");
        setLoadingFonts(false);
      },
    );
    return () => {
      cancelled = true;
    };
  }, [dropdownOpen, locale, nativeAvailable]);

  const knownFontLookup = useMemo(() => {
    const set = new Set<string>();
    for (const font of systemFonts) {
      set.add(font.family.toLowerCase());
      set.add(font.displayName.toLowerCase());
    }
    return set;
  }, [systemFonts]);

  const options = useMemo<DropdownOption[]>(() => {
    const items: DropdownOption[] = [
      {
        value: DEFAULT_OPTION_VALUE,
        label: t("settings.system.fontDefault"),
      },
    ];

    const systemGroupLabel = t("settings.system.fontGroupSystem");
    const knownFamilies = new Set<string>();
    for (const font of systemFonts) {
      knownFamilies.add(font.family.toLowerCase());
      const cssFamily = formatCssFontFamily(font.family);
      items.push({
        value: `${SYSTEM_VALUE_PREFIX}${font.family}`,
        label: font.displayName,
        description: font.displayName !== font.family ? font.family : undefined,
        searchText: `${font.displayName} ${font.family}`,
        group: systemGroupLabel,
        labelStyle: cssFamily
          ? { fontFamily: `${cssFamily}, var(--font-ui-default)` }
          : undefined,
      });
    }

    if (
      customFontPreference.mode === "system"
      && !knownFamilies.has(customFontPreference.family.toLowerCase())
    ) {
      const cssFamily = formatCssFontFamily(customFontPreference.family);
      items.push({
        value: `${SYSTEM_VALUE_PREFIX}${customFontPreference.family}`,
        label: customFontPreference.displayName || customFontPreference.family,
        description: customFontPreference.displayName
          && customFontPreference.displayName !== customFontPreference.family
          ? customFontPreference.family
          : undefined,
        group: systemGroupLabel,
        labelStyle: cssFamily
          ? { fontFamily: `${cssFamily}, var(--font-ui-default)` }
          : undefined,
      });
    }

    return items;
  }, [customFontPreference, systemFonts, t]);

  const selectedValue = customFontPreference.mode === "system"
    ? `${SYSTEM_VALUE_PREFIX}${customFontPreference.family}`
    : DEFAULT_OPTION_VALUE;

  const handleSelect = async (value: string) => {
    if (busy) return;
    setErrorKey("");
    setBusy(true);
    try {
      if (value === DEFAULT_OPTION_VALUE) {
        await selectDefaultFont();
      } else if (value.startsWith(CUSTOM_CREATE_PREFIX)) {
        const family = sanitizeFontFamilyName(value.slice(CUSTOM_CREATE_PREFIX.length));
        if (family) {
          await selectSystemFont(family);
        }
      } else if (value.startsWith(SYSTEM_VALUE_PREFIX)) {
        const family = value.slice(SYSTEM_VALUE_PREFIX.length);
        const match = systemFonts.find((font) => font.family === family);
        await selectSystemFont(family, match?.displayName);
      }
    } catch {
      setErrorKey("settings.system.fontSaveFailed");
    } finally {
      setBusy(false);
    }
  };

  const handleReset = async () => {
    if (busy || customFontPreference.mode === "default") return;
    setErrorKey("");
    setBusy(true);
    try {
      await selectDefaultFont();
    } catch {
      setErrorKey("settings.system.fontSaveFailed");
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="system-font-setting">
      <div>
        <strong>{t("settings.system.font")}</strong>
      </div>
      <div className="system-font-controls">
        <DropdownField
          label={t("settings.system.font")}
          value={selectedValue}
          options={options}
          disabled={disabled || busy}
          floating
          searchable
          searchPlaceholder={t("settings.system.fontSearchPlaceholder")}
          emptyLabel={loadingFonts ? t("settings.system.fontLoading") : t("settings.system.fontNoMatches")}
          createOption={(query) => {
            const trimmed = sanitizeFontFamilyName(query);
            if (!trimmed) return null;
            if (knownFontLookup.has(trimmed.toLowerCase())) return null;
            return {
              value: `${CUSTOM_CREATE_PREFIX}${trimmed}`,
              label: t("settings.system.fontUseCustomName", { name: trimmed }),
            };
          }}
          onOpenChange={setDropdownOpen}
          onChange={(value) => void handleSelect(value)}
        />
        {customFontPreference.mode !== "default" && (
          <button
            type="button"
            className="secondary-button system-font-action-button"
            disabled={disabled || busy}
            aria-label={t("settings.system.fontReset")}
            data-tooltip={t("settings.system.fontReset")}
            onClick={() => void handleReset()}
          >
            <RotateCcw size={16} aria-hidden="true" />
          </button>
        )}
      </div>
      {errorKey && (
        <InlineAlert tone="error" role="alert" className="system-font-error settings-validation-error">
          {t(errorKey)}
        </InlineAlert>
      )}
    </div>
  );
}
