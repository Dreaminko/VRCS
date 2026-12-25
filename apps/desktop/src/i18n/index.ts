import i18n from "i18next";
import { initReactI18next } from "react-i18next";
import { invoke, isTauri } from "@tauri-apps/api/core";
import * as catalog from "./catalog";
import {
  loadUiLanguagePreference,
  resolveUiLocale,
  saveUiLanguagePreference,
} from "../shared/ui-language";
import type { UiLanguagePreference, UiLocale } from "../shared/ui-language";

let selectedPreference: UiLanguagePreference = "system";

async function loadLocaleTranslation(locale: string): Promise<Record<string, unknown>> {
  const loadLocaleResource = Reflect.get(catalog, "loadLocaleResource") as
    | ((targetLocale: string) => Promise<{ translation: Record<string, unknown> }>)
    | undefined;
  if (typeof loadLocaleResource === "function") {
    return (await loadLocaleResource(locale)).translation;
  }
  const bundled = Reflect.get(catalog, "localeResources") as
    | Record<string, { translation: Record<string, unknown> }>
    | undefined;
  const translation = bundled?.[locale]?.translation;
  if (!translation) throw new Error(`Unsupported locale: ${locale}`);
  return translation;
}

function applyDocumentLocale(locale: UiLocale): void {
  document.documentElement.lang = locale;
  document.documentElement.dir = catalog.localeCatalog.find(
    (resource) => resource._meta.locale === locale,
  )?._meta.direction ?? "ltr";
}

async function syncNativeLabels(): Promise<void> {
  if (!isTauri()) return;
  await invoke("update_native_labels", {
    labels: {
      tray: {
        show: i18n.t("native.tray.show"),
        startCapture: i18n.t("native.tray.startCapture"),
        stopCapture: i18n.t("native.tray.stopCapture"),
        enterCompact: i18n.t("native.tray.enterCompact"),
        exitCompact: i18n.t("native.tray.exitCompact"),
        settings: i18n.t("native.tray.settings"),
        quit: i18n.t("native.tray.quit"),
      },
      menu: {
        file: i18n.t("native.menu.file"),
        edit: i18n.t("native.menu.edit"),
        view: i18n.t("native.menu.view"),
        window: i18n.t("native.menu.window"),
        help: i18n.t("native.menu.help"),
        about: i18n.t("native.menu.about"),
        checkForUpdates: i18n.t("native.menu.checkForUpdates"),
        settings: i18n.t("native.menu.settings"),
        services: i18n.t("native.menu.services"),
        hide: i18n.t("native.menu.hide"),
        hideOthers: i18n.t("native.menu.hideOthers"),
        showAll: i18n.t("native.menu.showAll"),
        quit: i18n.t("native.menu.quit"),
        newConversation: i18n.t("native.menu.newConversation"),
        startCapture: i18n.t("native.menu.startCapture"),
        stopCapture: i18n.t("native.menu.stopCapture"),
        desktopOcr: i18n.t("native.menu.desktopOcr"),
        desktopVision: i18n.t("native.menu.desktopVision"),
        exportErrorReport: i18n.t("native.menu.exportErrorReport"),
        openLogDirectory: i18n.t("native.menu.openLogDirectory"),
        closeWindow: i18n.t("native.menu.closeWindow"),
        undo: i18n.t("native.menu.undo"),
        redo: i18n.t("native.menu.redo"),
        cut: i18n.t("native.menu.cut"),
        copy: i18n.t("native.menu.copy"),
        paste: i18n.t("native.menu.paste"),
        selectAll: i18n.t("native.menu.selectAll"),
        find: i18n.t("native.menu.find"),
        globalSearch: i18n.t("native.menu.globalSearch"),
        live: i18n.t("native.menu.live"),
        learning: i18n.t("native.menu.learning"),
        automation: i18n.t("native.menu.automation"),
        toggleSidebar: i18n.t("native.menu.toggleSidebar"),
        toggleChatbox: i18n.t("native.menu.toggleChatbox"),
        compactMode: i18n.t("native.menu.compactMode"),
        zoomIn: i18n.t("native.menu.zoomIn"),
        zoomOut: i18n.t("native.menu.zoomOut"),
        zoomReset: i18n.t("native.menu.zoomReset"),
        minimize: i18n.t("native.menu.minimize"),
        zoom: i18n.t("native.menu.zoom"),
        showMainWindow: i18n.t("native.menu.showMainWindow"),
        bringAllToFront: i18n.t("native.menu.bringAllToFront"),
        github: i18n.t("native.menu.github"),
        discord: i18n.t("native.menu.discord"),
        qq: i18n.t("native.menu.qq"),
        vrchat: i18n.t("native.menu.vrchat"),
        restartOnboarding: i18n.t("native.menu.restartOnboarding"),
      },
    },
  });
}

export async function initializeI18n({ nativePreferences = true }: { nativePreferences?: boolean } = {}): Promise<void> {
  selectedPreference = nativePreferences ? await loadUiLanguagePreference(catalog.supportedUiLocales) : "system";
  const locale = resolveUiLocale(selectedPreference, catalog.supportedUiLocales);
  const loaded = [[locale, { translation: await loadLocaleTranslation(locale) }] as const];

  await i18n
    .use(initReactI18next)
    .init({
      resources: Object.fromEntries(loaded),
      lng: locale,
      fallbackLng: "en-US",
      supportedLngs: catalog.supportedUiLocales,
      load: "currentOnly",
      returnEmptyString: false,
      interpolation: { escapeValue: false },
      react: { useSuspense: false },
    });

  applyDocumentLocale(locale);
  if (nativePreferences) {
    void syncNativeLabels().catch((reason) => {
      console.warn("Failed to sync native UI labels", reason);
    });
  }
}

export function currentUiLanguagePreference(): UiLanguagePreference {
  return selectedPreference;
}

export async function changeUiLanguage(
  preference: UiLanguagePreference,
): Promise<void> {
  const previous = selectedPreference;
  const previousLocale = resolveUiLocale(previous, catalog.supportedUiLocales);
  selectedPreference = preference;
  const locale = resolveUiLocale(preference, catalog.supportedUiLocales);

  try {
    if (!i18n.hasResourceBundle(locale, "translation")) {
      i18n.addResourceBundle(locale, "translation", await loadLocaleTranslation(locale), true, true);
    }
    await i18n.changeLanguage(locale);
    applyDocumentLocale(locale);
    await syncNativeLabels().catch((reason) => {
      console.warn("Failed to sync native UI labels", reason);
    });
    await saveUiLanguagePreference(preference);
    if (previousLocale !== locale && i18n.hasResourceBundle(previousLocale, "translation")) {
      i18n.removeResourceBundle(previousLocale, "translation");
    }
  } catch (error) {
    selectedPreference = previous;
    if (!i18n.hasResourceBundle(previousLocale, "translation")) {
      try {
        i18n.addResourceBundle(
          previousLocale,
          "translation",
          await loadLocaleTranslation(previousLocale),
          true,
          true,
        );
      } catch (rollbackError) {
        console.warn(`Failed to reload previous locale "${previousLocale}"`, rollbackError);
      }
    }
    await i18n.changeLanguage(previousLocale);
    applyDocumentLocale(previousLocale);
    await syncNativeLabels().catch((reason) => {
      console.warn("Failed to sync native UI labels", reason);
    });
    throw error;
  }
}

export default i18n;
