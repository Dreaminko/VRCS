import { useEffect, useState, type ReactNode } from "react";
import { isTauri } from "@tauri-apps/api/core";
import { useTranslation } from "react-i18next";
import { Copy, Minus, Square, X } from "lucide-react";

import { IS_MACOS } from "../shared/app-environment";

type WindowAction = "minimize" | "maximize" | "close";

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

  const runWindowAction = async (action: WindowAction) => {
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

  const iconSize = IS_MACOS ? 8 : 15;
  const maxIconSize = IS_MACOS ? 7 : 12;
  const actionOrder: WindowAction[] = IS_MACOS
    ? ["close", "minimize", "maximize"]
    : ["minimize", "maximize", "close"];

  const actionMeta: Record<WindowAction, { className: string; ariaLabel: string; tooltip: string; icon: ReactNode }> = {
    minimize: {
      className: "window-minimize",
      ariaLabel: t("window.minimize"),
      tooltip: t("window.minimizeShort"),
      icon: <Minus size={iconSize} strokeWidth={IS_MACOS ? 2.4 : 1.8} />,
    },
    maximize: {
      className: "window-maximize",
      ariaLabel: t("window.maximize"),
      tooltip: t("window.maximizeShort"),
      icon: isMaximized
        ? <Copy size={maxIconSize} strokeWidth={IS_MACOS ? 2.2 : 1.7} />
        : <Square size={maxIconSize} strokeWidth={IS_MACOS ? 2.2 : 1.7} />,
    },
    close: {
      className: "window-close",
      ariaLabel: t("window.close"),
      tooltip: t("common.close"),
      icon: <X size={iconSize} strokeWidth={IS_MACOS ? 2.4 : 1.8} />,
    },
  };

  const windowActions = (
    <div className="window-actions">
      {actionOrder.map((action) => {
        const meta = actionMeta[action];
        return (
          <button
            key={action}
            className={meta.className}
            type="button"
            aria-label={meta.ariaLabel}
            data-tooltip={meta.tooltip}
            onClick={() => void runWindowAction(action)}
          >
            {meta.icon}
          </button>
        );
      })}
    </div>
  );

  return (
    <header
      className={`window-chrome${center ? " window-chrome-has-center" : ""}`}
      data-maximized={isMaximized}
      data-platform={IS_MACOS ? "macos" : undefined}
      data-tauri-drag-region
      aria-label={t("window.controls")}
    >
      {IS_MACOS ? (
        <div className="window-chrome-left" data-tauri-drag-region>
          {windowActions}
          <div className="window-drag-region" data-tauri-drag-region />
        </div>
      ) : (
        <div className="window-drag-region" data-tauri-drag-region />
      )}
      {center && <div className="window-chrome-center">{center}</div>}
      <div className="window-chrome-right" data-tauri-drag-region>
        {center && <div className="window-drag-region" data-tauri-drag-region />}
        {!IS_MACOS && windowActions}
      </div>
    </header>
  );
}
