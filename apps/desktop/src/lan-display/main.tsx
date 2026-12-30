import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { I18nextProvider } from "react-i18next";

import { ensureLanDisplayI18n } from "./i18n.ts";
import { loadPrefs } from "./prefs.ts";
import "./lan-display.css";
import { LanDisplayApp } from "./LanDisplayApp.tsx";

const initialPrefs = loadPrefs();
const i18nInstance = ensureLanDisplayI18n(initialPrefs.locale);

const rootEl = document.getElementById("app");
if (rootEl) {
  createRoot(rootEl).render(
    <StrictMode>
      <I18nextProvider i18n={i18nInstance}>
        <LanDisplayApp />
      </I18nextProvider>
    </StrictMode>,
  );
}
