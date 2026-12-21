import { useCallback, useEffect, useRef, useState, type PointerEvent } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Hand, Layers3, RotateCcw, StepForward } from "lucide-react";
import { useTranslation } from "react-i18next";
import type { VrOverlayWristMenuItemId } from "../integrations/types";
import {
  ALL_WRIST_MENU_ITEMS,
  DEFAULT_WRIST_MENU_ITEMS,
  MAX_WRIST_MENU_ITEMS,
  insertWristMenuItem,
  removeWristMenuItem,
} from "../settings/vr-overlay-settings";
import { localizedError } from "../shared/app-utils";
import { DropdownField } from "../shared/ui/DropdownField";
import { texturePoint } from "./coordinates";
import { previewQueue, type PreviewOperation } from "./queue";
import "../styles/components/dropdown.css";
import "./preview.css";

interface Info {
  session: number;
  live: boolean;
  panels: string[];
  panel: number;
  scene: string;
  generation: number;
  revision: number;
  dark: boolean;
  fail_save: boolean;
  tracking: boolean;
  mode: string;
  follow_view: boolean;
  edit_mode: boolean;
  dragging: boolean;
  busy: boolean;
  pose: number[][] | null;
  last_action: string;
  frame_id: number;
  width: number;
  height: number;
  has_pointer: boolean;
  pointer: [number, number] | null;
  menu_pointer: boolean;
  can_scroll: boolean;
  closed: boolean;
  menu_items: VrOverlayWristMenuItemId[];
  menu_opacity: number;
  menu_openxr_settings: boolean;
}

const PANEL_KEYS = [
  "wristMenu",
  "steamvrDashboard",
  "wristDialogue",
  "headsetSubtitles",
  "ocrReader",
  "visionQa",
  "ocrSelection",
  "spatialOcrResult",
  "ocrProgress",
  "visionRecordingConfirm",
  "dashboardThumbnail",
  "keyFetchProgress",
  "visionDraftCapsule",
  "layoutEditToolbar",
  "playerAudioConfirm",
] as const;

const SCENE_KEYS = [
  "normal",
  "empty",
  "long",
  "partial",
  "expired",
  "busy",
  "unavailable",
  "error",
  "timeout",
] as const;

const WRIST_MENU_PRESETS: ReadonlyArray<{
  id: "default" | "extended" | "compact";
  items: VrOverlayWristMenuItemId[];
}> = [
  { id: "default", items: [...DEFAULT_WRIST_MENU_ITEMS] },
  {
    id: "extended",
    items: ["wrist", "headset", "osc", "unitext", "osc_mute_sync", "translation", "ocr", "vision", "layout_edit", "capture"],
  },
  { id: "compact", items: ["wrist", "headset", "players", "capture"] },
];

const ROTATION_AXES = ["pitch", "yaw", "roll"] as const;

export function VrPreview() {
  const { t } = useTranslation();
  const [info, setInfo] = useState<Info | null>(null);
  const [errorReason, setErrorReason] = useState<unknown>(null);
  const [openError, setOpenError] = useState(false);
  const [reloadCount, setReloadCount] = useState(0);
  const [background, setBackground] = useState("checker");
  const [depth, setDepth] = useState(0.8);
  const [rotation, setRotation] = useState([0, 0, 0]);
  const [source, setSource] = useState("Welcome to VRCS.\n欢迎使用 VRCS。");
  const [translation, setTranslation] = useState(() => t("vrPreview.subtitleContent.defaultTranslation"));
  const [stageSize, setStageSize] = useState({ width: 0, height: 0 });
  const stage = useRef<HTMLDivElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const frameRequest = useRef({ seq: 0, rendered: 0 });
  const shown = useRef<{ width: number; height: number; panel: number; generation: number; revision: number } | null>(null);
  const queue = useRef<ReturnType<typeof previewQueue> | null>(null);
  const pointer = useRef<{ point: [number, number] | null; buttons: number }>({ point: null, buttons: 0 });
  const pose = useRef({ depth, rotation });
  pose.current = { depth, rotation };

  const title = t("vrPreview.title");
  useEffect(() => {
    document.title = title;
  }, [title]);

  const retry = useCallback(() => {
    setOpenError(false);
    setErrorReason(null);
    setReloadCount((count) => count + 1);
  }, []);

  useEffect(() => {
    const element = stage.current;
    if (!element) return;
    const measure = () => setStageSize({ width: element.clientWidth, height: element.clientHeight });
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    measure();
    return () => observer.disconnect();
  }, []);

  useEffect(() => {
    let disposed = false;
    let session = 0;
    function display(next: Info) {
      if (disposed) return;
      if (next.width > 0 && next.height > 0) {
        shown.current = {
          width: next.width,
          height: next.height,
          panel: next.panel,
          generation: next.generation,
          revision: next.revision,
        };
      } else {
        shown.current = null;
      }
      document.documentElement.dataset.theme = next.dark ? "dark" : "light";
      setInfo(next);
    }
    const transport = previewQueue(async (operation) => {
      try {
        const next = await invoke<Info>("vr_preview_update", { session, operation });
        display(next);
        if (!disposed) setErrorReason(null);
      } catch (reason) {
        if (!disposed) {
          pointer.current.buttons = 0;
          setErrorReason(reason);
        }
      }
    });
    void invoke<Info>("vr_preview_open").then((next) => {
      if (disposed) return;
      session = next.session;
      queue.current = transport;
      setOpenError(false);
      setErrorReason(null);
      display(next);
    }).catch((reason) => {
      if (!disposed) {
        setOpenError(true);
        setErrorReason(reason);
      }
    });
    const timer = window.setInterval(() => {
      if (!document.hidden && queue.current === transport) transport.push({ type: "refresh" });
    }, 400);
    const holdTimer = window.setInterval(() => {
      const displayed = shown.current;
      if (queue.current !== transport || displayed?.panel !== 0 || !(pointer.current.buttons & 1)) return;
      transport.push({
        type: "pointer",
        input: {
          panel: displayed.panel,
          generation: displayed.generation,
          revision: displayed.revision,
          ...pointer.current,
          ...pose.current,
        },
      });
    }, 40);
    const cancel = () => {
      pointer.current.buttons = 0;
      transport.push({ type: "cancel" });
    };
    const visibility = () => {
      if (document.hidden) cancel();
    };
    window.addEventListener("blur", cancel);
    document.addEventListener("visibilitychange", visibility);
    return () => {
      disposed = true;
      window.clearInterval(timer);
      window.clearInterval(holdTimer);
      window.removeEventListener("blur", cancel);
      document.removeEventListener("visibilitychange", visibility);
      transport.close();
      if (session) void invoke("vr_preview_update", { session, operation: { type: "cancel" } }).catch(() => {});
      if (queue.current === transport) queue.current = null;
      shown.current = null;
      frameRequest.current.rendered = 0;
    };
  }, [reloadCount]);

  useEffect(() => {
    if (!info || info.closed || info.width <= 0 || info.height <= 0) return;
    if (info.frame_id === frameRequest.current.rendered) return;
    const seq = ++frameRequest.current.seq;
    const { session, frame_id: frameId, width, height } = info;
    void invoke<ArrayBuffer>("vr_preview_frame", { session }).then((buffer) => {
      if (frameRequest.current.seq !== seq) return;
      const canvas = canvasRef.current;
      if (!canvas) return;
      if (buffer.byteLength !== width * height * 4) return;
      if (canvas.width !== width) canvas.width = width;
      if (canvas.height !== height) canvas.height = height;
      const ctx = canvas.getContext("2d");
      if (!ctx) return;
      ctx.putImageData(new ImageData(new Uint8ClampedArray(buffer), width, height), 0, 0);
      frameRequest.current.rendered = frameId;
    }).catch((reason) => {
      if (frameRequest.current.seq === seq) setErrorReason(reason);
    });
  }, [info?.session, info?.frame_id, info?.width, info?.height, info?.closed]);

  function send(operation: PreviewOperation) {
    queue.current?.push(operation);
  }
  function cancel() {
    pointer.current.buttons = 0;
    send({ type: "cancel" });
  }
  function input(point = pointer.current.point, buttons = pointer.current.buttons) {
    const displayed = shown.current;
    if (!displayed) return;
    send({
      type: "pointer",
      input: {
        panel: displayed.panel,
        generation: displayed.generation,
        revision: displayed.revision,
        point,
        buttons,
        ...pose.current,
      },
    });
  }
  function handlePointer(event: PointerEvent<HTMLElement>) {
    if (event.pointerType !== "mouse" && event.pointerType !== "pen") return;
    const box = event.currentTarget.getBoundingClientRect();
    const displayed = shown.current;
    const point = displayed ? texturePoint(event.clientX - box.left, event.clientY - box.top, box, displayed) : null;
    pointer.current = { point, buttons: event.buttons & 3 };
    if (event.type === "pointerdown") event.currentTarget.setPointerCapture(event.pointerId);
    input();
  }

  const hasSurface = Boolean(info && info.width > 0 && info.height > 0);
  const scale = info && info.width > 0 && info.height > 0
    ? Math.min(stageSize.width / info.width, stageSize.height / info.height)
    : 1;
  const pointerHandlers = {
    onPointerMove: handlePointer,
    onPointerDown: handlePointer,
    onPointerUp: handlePointer,
    onPointerLeave: () => {
      pointer.current.point = null;
      cancel();
    },
    onPointerCancel: cancel,
    onLostPointerCapture: () => {
      if (pointer.current.buttons) cancel();
    },
  };

  const ready = Boolean(info);
  const error = errorReason !== null ? localizedError(errorReason, t, "vrPreview.errors.failed") : "";
  const panelLabels = PANEL_KEYS.map((key) => t(`vrPreview.panels.${key}`));
  return <main className="vr-preview">
    <header className="vr-preview-header">
      <div className="vr-preview-title">
        <Layers3 size={22} />
        <div>
          <h1>{title}</h1>
          <p>{t("vrPreview.subtitle")}</p>
        </div>
      </div>
      <span className={`vr-preview-mode ${info?.live ? "live" : ""}`}>
        {info?.live ? t("vrPreview.modeLive") : t("vrPreview.modeMock")}
      </span>
    </header>
    <div className="vr-preview-layout">
      <section className="vr-preview-main">
        <div className="vr-preview-toolbar">
          <DropdownField
            label={t("vrPreview.panelLabel")}
            value={String(info?.panel ?? 0)}
            options={(info?.panels ?? panelLabels).map((label, i) => ({ label: panelLabels[i] ?? label, value: String(i) }))}
            disabled={!ready}
            floating
            onChange={(value) => {
              cancel();
              send({ type: "select", panel: Number(value) });
            }}
          />
          <DropdownField
            label={t("vrPreview.sceneLabel")}
            value={info?.scene ?? "normal"}
            options={SCENE_KEYS.map((value) => ({ value, label: t(`vrPreview.scenes.${value}`) }))}
            disabled={!ready}
            floating
            onChange={(scene) => {
              cancel();
              send({ type: "scene", scene });
            }}
          />
          <button className="secondary-button" disabled={!ready} onClick={() => send({ type: "advance" })}>
            <StepForward size={16} />{t("vrPreview.advanceState")}
          </button>
        </div>
        <div ref={stage} className={`vr-preview-stage ${background}`}>
          {info && hasSurface && <div
            className="vr-preview-surface"
            style={{
              width: info.width * scale,
              height: info.height * scale,
              visibility: info.closed ? "hidden" : "visible",
            }}
            tabIndex={0}
            aria-label={t("vrPreview.surfaceAriaLabel")}
            {...pointerHandlers}
            onContextMenu={(event) => event.preventDefault()}
            onKeyDown={(event) => {
              if (event.key === "Escape") cancel();
            }}
            onWheel={(event) => {
              if (pointer.current.buttons & 2) {
                const next = Math.max(0.2, Math.min(3, pose.current.depth + event.deltaY * 0.001));
                pose.current.depth = next;
                setDepth(next);
                input();
              } else if (info.can_scroll) {
                event.preventDefault();
                const delta = event.deltaMode === 1
                  ? (event.deltaY * 40) / info.height
                  : event.deltaMode === 2
                    ? event.deltaY
                    : event.deltaY / Math.max(info.height * scale, 1);
                if (delta !== 0) send({ type: "scroll", delta });
              }
            }}
          >
            <canvas
              ref={canvasRef}
              className="vr-preview-canvas"
              style={{ opacity: info.panel === 0 && !info.edit_mode ? info.menu_opacity : 1 }}
            />
            {info.has_pointer && info.pointer && <span
              className={info.menu_pointer ? "vr-preview-pointer is-menu" : "vr-preview-pointer"}
              aria-hidden="true"
              style={{ left: `${info.pointer[0] * 100}%`, top: `${info.pointer[1] * 100}%` }}
            />}
          </div>}
        </div>
        <p className="vr-preview-hint">{t("vrPreview.hint")}</p>
        <div className={error ? "vr-preview-output is-error" : "vr-preview-output"} role={error ? "alert" : "status"} aria-live="polite">
          <output className="vr-preview-output-text">
            {error || info?.last_action || t("vrPreview.connecting")}
          </output>
          {openError && !ready && (
            <button className="secondary-button vr-preview-retry" type="button" onClick={retry}>
              {t("common.retry")}
            </button>
          )}
        </div>
      </section>
      <aside className="vr-preview-options">
        <section>
          <h2>{t("vrPreview.display.title")}</h2>
          <DropdownField
            label={t("vrPreview.display.background")}
            value={background}
            options={[
              { value: "checker", label: t("vrPreview.display.backgroundChecker") },
              { value: "plain", label: t("vrPreview.display.backgroundPlain") },
            ]}
            floating
            onChange={setBackground}
          />
          <label className="vr-preview-check">
            <input type="checkbox" checked={info?.dark ?? false} disabled={!ready} onChange={(e) => send({ type: "dark", enabled: e.target.checked })} />
            {t("vrPreview.display.darkPanel")}
          </label>
          <label className="vr-preview-check">
            <input type="checkbox" checked={info?.edit_mode ?? false} disabled={!ready} onChange={(e) => send({ type: "edit_mode", enabled: e.target.checked })} />
            {t("vrPreview.display.layoutEditMode")}
          </label>
        </section>
        {info?.panel === 0 && <section>
          <h2>{t("vrPreview.wristMenu.title")}</h2>
          <label className="vr-preview-range">
            {t("vrPreview.wristMenu.opacity", { percent: Math.round(info.menu_opacity * 100) })}
            <input
              type="range"
              min="0.1"
              max="1"
              step="0.05"
              value={info.menu_opacity}
              disabled={!ready || info.live}
              onChange={(e) => send({ type: "menu_opacity", opacity: Number(e.target.value) })}
            />
          </label>
          {info.edit_mode && <small>{t("vrPreview.wristMenu.editModeOpacityNote")}</small>}
          {!info.live ? <>
            <label className="vr-preview-check">
              <input
                type="checkbox"
                checked={info.menu_openxr_settings}
                disabled={!ready}
                onChange={(e) => send({ type: "menu_openxr_settings", enabled: e.target.checked })}
              />
              {t("vrPreview.wristMenu.showOpenXrSettings")}
            </label>
            <div className="vr-preview-presets">
              {WRIST_MENU_PRESETS.map((preset) => (
                <button
                  key={preset.id}
                  className="secondary-button"
                  disabled={!ready}
                  onClick={() => {
                    cancel();
                    send({ type: "menu_items", items: preset.items });
                  }}
                >
                  {t(`vrPreview.wristMenu.presets.${preset.id}`)}
                </button>
              ))}
            </div>
            <small>{t("vrPreview.wristMenu.menuButtonsCount", { count: info.menu_items.length, max: MAX_WRIST_MENU_ITEMS })}</small>
            <div className="vr-preview-chips">
              {ALL_WRIST_MENU_ITEMS.map((id) => {
                const active = info.menu_items.includes(id);
                const disabled = !ready || (active ? info.menu_items.length <= 1 : info.menu_items.length >= MAX_WRIST_MENU_ITEMS);
                return <button
                  key={id}
                  type="button"
                  className={active ? "vr-preview-chip is-active" : "vr-preview-chip"}
                  aria-pressed={active}
                  disabled={disabled}
                  onClick={() => {
                    cancel();
                    const next = active ? removeWristMenuItem(info.menu_items, id) : insertWristMenuItem(info.menu_items, id);
                    send({ type: "menu_items", items: next });
                  }}
                >
                  {t(`vrPreview.wristMenu.items.${id}`)}
                </button>;
              })}
            </div>
          </> : <>
            <small>{t("vrPreview.wristMenu.liveSyncNote")}</small>
            <div className="vr-preview-chips">
              {info.menu_items.map((id) => (
                <span key={id} className="vr-preview-chip is-active">{t(`vrPreview.wristMenu.items.${id}`, { defaultValue: id })}</span>
              ))}
            </div>
          </>}
        </section>}
        <section>
          <h2>{info?.panel === 4 || info?.panel === 5 || info?.panel === 9 ? t("vrPreview.position.cardTitle") : t("vrPreview.position.subtitleTitle")}</h2>
          <div className="vr-preview-actions">
            <button className="secondary-button" disabled={!ready || info?.busy} onClick={() => send({ type: "place", mode: "wrist" })}>
              <Hand size={15} />{t("vrPreview.position.returnToWrist")}
            </button>
            <button className="secondary-button" disabled={!ready || info?.busy} onClick={() => send({ type: "place", mode: "world" })}>
              {t("vrPreview.position.moveToFront")}
            </button>
          </div>
          <p>{info?.dragging ? t("vrPreview.position.stateDragging") : info?.busy ? t("vrPreview.position.stateSaving") : info?.mode === "world" ? (info?.follow_view ? t("vrPreview.position.stateWorldFollow") : t("vrPreview.position.stateWorld")) : t("vrPreview.position.stateWrist")}</p>
          <label className="vr-preview-range">
            {t("vrPreview.position.depth", { meters: depth.toFixed(2) })}
            <input
              type="range"
              min="0.2"
              max="3"
              step="0.05"
              value={depth}
              onChange={(e) => {
                const next = Number(e.target.value);
                setDepth(next);
                pose.current.depth = next;
                input();
              }}
            />
          </label>
          {ROTATION_AXES.map((axis, i) => (
            <label className="vr-preview-range" key={axis}>
              {t(`vrPreview.position.${axis}`, { degrees: rotation[i] })}
              <input
                type="range"
                min="-180"
                max="180"
                step="5"
                value={rotation[i]}
                onChange={(e) => {
                  const next = rotation.map((v, index) => (index === i ? Number(e.target.value) : v));
                  setRotation(next);
                  pose.current.rotation = next;
                  input();
                }}
              />
            </label>
          ))}
          <label className="vr-preview-check">
            <input type="checkbox" checked={info?.tracking ?? true} disabled={!ready} onChange={(e) => send({ type: "tracking", available: e.target.checked })} />
            {t("vrPreview.position.trackingValid")}
          </label>
          <button className="secondary-button" disabled={!ready} onClick={() => send({ type: "origin_changed" })}>
            {t("vrPreview.position.simulateOriginChanged")}
          </button>
          <code className="vr-preview-pose">{info?.pose?.map((row) => row.map((v) => v.toFixed(3)).join("  ")).join("\n")}</code>
          <small>{t("vrPreview.position.poseNote")}</small>
        </section>
        <section>
          <h2>{t("vrPreview.subtitleContent.title")}</h2>
          <label>{t("vrPreview.subtitleContent.source")}<textarea value={source} maxLength={8000} onChange={(e) => setSource(e.target.value)} /></label>
          <label>{t("vrPreview.subtitleContent.translation")}<textarea value={translation} maxLength={8000} onChange={(e) => setTranslation(e.target.value)} /></label>
          <button className="secondary-button" disabled={!ready} onClick={() => send({ type: "text", source, translation })}>{t("vrPreview.subtitleContent.inject")}</button>
        </section>
        {!info?.live && <section>
          <h2>{t("vrPreview.simulation.title")}</h2>
          <label className="vr-preview-check">
            <input type="checkbox" checked={info?.fail_save ?? false} disabled={!ready} onChange={(e) => send({ type: "save_failure", enabled: e.target.checked })} />
            {t("vrPreview.simulation.failSave")}
          </label>
          <button className="secondary-button" disabled={!ready} onClick={() => { cancel(); send({ type: "reset" }); }}>
            <RotateCcw size={15} />{t("vrPreview.simulation.reset")}
          </button>
        </section>}
        <small>{t("vrPreview.headsetVerificationNote")}</small>
      </aside>
    </div>
  </main>;
}
