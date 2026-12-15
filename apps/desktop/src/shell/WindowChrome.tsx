import { useEffect, useState, type ReactNode } from "react";
import { isTauri } from "@tauri-apps/api/core";
import { useTranslation } from "react-i18next";
import { Copy, Minus, Square, X } from "lucide-react";

export function WindowChrome({ center }: { center?: ReactNode }) {
  const { t } = useTranslation();
  const [isMaximized, setIsMaximized] = useState(false);

  useEffect(() => {
    let disposed = false;
    let stopListening: (() => void) | undefined;
    let resizeFrame: number | null = null;

    const watchMaximizedState = async () => {
      if (!isTauri()) return;
      try {
        const { getCurrentWindow } = await import("@tauri-apps/api/window");
        const appWindow = getCurrentWindow();
        const syncMaximizedState = async () => {
          const maximized = await appWindow.isMaximized();
          if (!disposed) setIsMaximized(maximized);
        };

        await syncMaximizedState();
        stopListening = await appWindow.onResized(() => {
          if (resizeFrame !== null) return;
          resizeFrame = window.requestAnimationFrame(() => {
            resizeFrame = null;
            void syncMaximizedState().catch((reason) => {
              console.warn("Could not sync window maximized state", reason);
            });
          });
        });
        if (disposed) stopListening();
      } catch (reason) {
        console.warn("Could not initialize window state listener", reason);
      }
    };

    void watchMaximizedState();
    return () => {
      disposed = true;
      if (resizeFrame !== null) window.cancelAnimationFrame(resizeFrame);
      stopListening?.();
    };
  }, []);

  const runWindowAction = async (action: "minimize" | "maximize" | "close") => {
    if (!isTauri()) return;
    try {
      const { getCurrentWindow } = await import("@tauri-apps/api/window");
      const appWindow = getCurrentWindow();
      if (action === "minimize") await appWindow.minimize();
      if (action === "maximize") {
        await appWindow.toggleMaximize();
        setIsMaximized(await appWindow.isMaximized());
      }
      if (action === "close") await appWindow.close();
    } catch (reason) {
      console.warn(`Window action "${action}" failed`, reason);
    }
  };

  return (
    <header
      className={`window-chrome${center ? " window-chrome-has-center" : ""}`}
      data-maximized={isMaximized}
      data-tauri-drag-region
      aria-label={t("window.controls")}
    >
      <div className="window-drag-region" data-tauri-drag-region />
      {center && <div className="window-chrome-center">{center}</div>}
      <div className="window-chrome-right" data-tauri-drag-region>
        {center && <div className="window-drag-region" data-tauri-drag-region />}
        <div className="window-actions">
          <button type="button" aria-label={t("window.minimize")} data-tooltip={t("window.minimizeShort")} onClick={() => void runWindowAction("minimize")}><Minus size={15} strokeWidth={1.8} /></button>
          <button type="button" aria-label={t("window.maximize")} data-tooltip={t("window.maximizeShort")} onClick={() => void runWindowAction("maximize")}>
            {isMaximized ? <Copy size={12} strokeWidth={1.7} /> : <Square size={12} strokeWidth={1.7} />}
          </button>
          <button className="window-close" type="button" aria-label={t("window.close")} data-tooltip={t("common.close")} onClick={() => void runWindowAction("close")}><X size={15} strokeWidth={1.8} /></button>
        </div>
      </div>
    </header>
  );
}
