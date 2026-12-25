import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { isTauri } from "@tauri-apps/api/core";
import { AppErrorBoundary, FatalErrorScreen } from "./shared/ui/AppErrorBoundary";
import { ControlTooltip } from "./shared/ui/ControlTooltip";
import {
  installGlobalErrorReporting,
  normalizeFrontendError,
  reportFrontendError,
} from "./shared/diagnostics";
import { initializeI18n } from "./i18n";
import { initializeCustomFont } from "./shared/custom-font";
import { initializeMotionPreference } from "./shared/app-motion";
import { installAutoHideScrollbars } from "./shared/auto-hide-scrollbars";
import { installSegmentedToggleMotion } from "./shared/segmented-toggle-motion";
import { installTouchWindowDrag } from "./shell/touch-window-drag";
import "./styles.css";

const rootElement = document.getElementById("root")!;

async function render() {
  const parameters = new URLSearchParams(window.location.search);
  const route = parameters.get("window");
  initializeMotionPreference();
  initializeCustomFont();
  const windowLabel = isTauri() ? (await import("@tauri-apps/api/window")).getCurrentWindow().label : "";
  const vrPreview = import.meta.env.DEV && (route === "vr-preview" || windowLabel === "vr-preview");
  const ocrWindow = route === "ocr" || windowLabel === "ocr";
  const visionWindow = route === "vision" || windowLabel === "vision";
  if (vrPreview) {
    const [, { VrPreview }] = await Promise.all([
      initializeI18n({ nativePreferences: false }),
      import("./vr-preview/VrPreview"),
    ]);
    createRoot(rootElement).render(<StrictMode><AppErrorBoundary><VrPreview /></AppErrorBoundary></StrictMode>);
    return;
  }
  const [, Component] = await Promise.all([
    initializeI18n({ nativePreferences: true }),
    visionWindow
      ? import("./vision/VisionWindow").then(({ VisionWindow }) => VisionWindow)
      : ocrWindow
        ? import("./ocr/OcrWindow").then(({ OcrWindow }) => OcrWindow)
        : import("./app/App").then(({ default: App }) => App),
  ]);
  createRoot(rootElement).render(
    <StrictMode>
      <AppErrorBoundary>
        <Component />
        <ControlTooltip />
      </AppErrorBoundary>
    </StrictMode>,
  );
}

installGlobalErrorReporting();
installTouchWindowDrag();
installSegmentedToggleMotion();
installAutoHideScrollbars();
void render().catch(async (reason) => {
  const error = normalizeFrontendError(reason);
  const reportId = await reportFrontendError({
    kind: "startup",
    operation: "frontend_startup",
    ...error,
  });
  createRoot(rootElement).render(<FatalErrorScreen reportId={reportId} />);
});
