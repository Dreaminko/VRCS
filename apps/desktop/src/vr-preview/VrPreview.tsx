import { useEffect, useRef, useState, type PointerEvent } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Hand, Layers3, RotateCcw, StepForward } from "lucide-react";
import type { VrOverlayWristMenuItemId } from "../integrations/types";
import {
  ALL_WRIST_MENU_ITEMS,
  DEFAULT_WRIST_MENU_ITEMS,
  MAX_WRIST_MENU_ITEMS,
  insertWristMenuItem,
  removeWristMenuItem,
} from "../settings/vr-overlay-settings";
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

const panels = [
  "手腕菜单",
  "SteamVR Dashboard",
  "手腕对话",
  "面前字幕",
  "OCR 阅读器",
  "视觉问答",
  "OCR 选区",
  "空间 OCR 结果",
  "OCR 进度",
  "问答录音 / 确认",
  "Dashboard 缩略图",
  "Key 获取进度",
  "视觉问答草稿胶囊",
  "布局编辑工具栏",
  "玩家音频确认",
];

const scenes = [
  ["normal", "正常"],
  ["empty", "空内容"],
  ["long", "长文本"],
  ["partial", "流式 / 部分结果"],
  ["expired", "内容过期"],
  ["busy", "处理中"],
  ["unavailable", "不可用"],
  ["error", "错误"],
  ["timeout", "超时"],
];

const wristMenuLabels: Record<VrOverlayWristMenuItemId, string> = {
  wrist: "手腕对话",
  headset: "面前字幕",
  osc: "OSC",
  ocr_gesture: "框选手势",
  players: "采集管理",
  network_capture: "网络捕获",
  capture: "转录",
  settings: "VR 设置",
  unitext: "UniText",
  osc_mute_sync: "静音同步",
  translation: "自动翻译",
  ocr: "VR OCR",
  vision: "视觉问答",
  layout_edit: "编辑布局",
};

const wristMenuPresets: ReadonlyArray<{ label: string; items: VrOverlayWristMenuItemId[] }> = [
  { label: "默认 (8)", items: [...DEFAULT_WRIST_MENU_ITEMS] },
  {
    label: "新增项 (10)",
    items: ["wrist", "headset", "osc", "unitext", "osc_mute_sync", "translation", "ocr", "vision", "layout_edit", "capture"],
  },
  { label: "精简 (4)", items: ["wrist", "headset", "players", "capture"] },
];

export function VrPreview() {
  const [info, setInfo] = useState<Info | null>(null);
  const [error, setError] = useState("");
  const [background, setBackground] = useState("checker");
  const [depth, setDepth] = useState(0.8);
  const [rotation, setRotation] = useState([0, 0, 0]);
  const [source, setSource] = useState("Welcome to VRCS.\n欢迎使用 VRCS。");
  const [translation, setTranslation] = useState("操作面板时仍可在游戏中移动。");
  const [stageSize, setStageSize] = useState({ width: 0, height: 0 });
  const stage = useRef<HTMLDivElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const frameRequest = useRef({ seq: 0, rendered: 0 });
  const shown = useRef<{ width: number; height: number; panel: number; generation: number; revision: number } | null>(null);
  const queue = useRef<ReturnType<typeof previewQueue> | null>(null);
  const pointer = useRef<{ point: [number, number] | null; buttons: number }>({ point: null, buttons: 0 });
  const pose = useRef({ depth, rotation });
  pose.current = { depth, rotation };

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
        if (!disposed) setError("");
      } catch (reason) {
        if (!disposed) {
          pointer.current.buttons = 0;
          setError(String(reason));
        }
      }
    });
    void invoke<Info>("vr_preview_open").then((next) => {
      if (disposed) return;
      session = next.session;
      queue.current = transport;
      display(next);
    }).catch((reason) => {
      if (!disposed) setError(String(reason));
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
    };
  }, []);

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
      if (frameRequest.current.seq === seq) setError(String(reason));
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
  return <main className="vr-preview">
    <header className="vr-preview-header">
      <div className="vr-preview-title">
        <Layers3 size={22} />
        <div>
          <h1>VR 功能预览</h1>
          <p>Rust GPU · 合成姿态</p>
        </div>
      </div>
      <span className={`vr-preview-mode ${info?.live ? "live" : ""}`}>
        {info?.live ? "LIVE · 操作真实配置与服务" : "MOCK · 仅内存模拟"}
      </span>
    </header>
    <div className="vr-preview-layout">
      <section className="vr-preview-main">
        <div className="vr-preview-toolbar">
          <DropdownField
            label="面板"
            value={String(info?.panel ?? 0)}
            options={(info?.panels ?? panels).map((label, i) => ({ label: panels[i] ?? label, value: String(i) }))}
            disabled={!ready}
            floating
            onChange={(value) => {
              cancel();
              send({ type: "select", panel: Number(value) });
            }}
          />
          <DropdownField
            label="场景"
            value={info?.scene ?? "normal"}
            options={scenes.map(([value, label]) => ({ value, label }))}
            disabled={!ready}
            floating
            onChange={(scene) => {
              cancel();
              send({ type: "scene", scene });
            }}
          />
          <button className="secondary-button" disabled={!ready} onClick={() => send({ type: "advance" })}>
            <StepForward size={16} />推进状态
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
            aria-label="Rust GPU VR 面板预览，左键点击，右键抓取字幕把手，滚轮滚动阅读内容"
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
        <p className="vr-preview-hint">左键 = Trigger；滚轮滚动对话 / OCR / 问答 / 音频确认内容；右键抓取字幕或视觉问答把手，滚轮调深度，释放后固定；Esc 取消。先移入再按下。</p>
        <output className={error ? "vr-preview-output is-error" : "vr-preview-output"} role={error ? "alert" : "status"} aria-live="polite">
          {error || info?.last_action || "正在连接预览窗口…"}
        </output>
      </section>
      <aside className="vr-preview-options">
        <section>
          <h2>显示</h2>
          <DropdownField
            label="背景"
            value={background}
            options={[{ value: "checker", label: "透明棋盘格" }, { value: "plain", label: "纯色背景" }]}
            floating
            onChange={setBackground}
          />
          <label className="vr-preview-check">
            <input type="checkbox" checked={info?.dark ?? false} disabled={!ready} onChange={(e) => send({ type: "dark", enabled: e.target.checked })} />
            深色面板
          </label>
          <label className="vr-preview-check">
            <input type="checkbox" checked={info?.edit_mode ?? false} disabled={!ready} onChange={(e) => send({ type: "edit_mode", enabled: e.target.checked })} />
            布局编辑模式
          </label>
        </section>
        {info?.panel === 0 && <section>
          <h2>手腕菜单</h2>
          <label className="vr-preview-range">
            不透明度 {Math.round(info.menu_opacity * 100)}%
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
          {info.edit_mode && <small>布局编辑模式下临时以 100% 不透明度显示。</small>}
          {!info.live ? <>
            <label className="vr-preview-check">
              <input
                type="checkbox"
                checked={info.menu_openxr_settings}
                disabled={!ready}
                onChange={(e) => send({ type: "menu_openxr_settings", enabled: e.target.checked })}
              />
              显示 OpenXR 设置按钮
            </label>
            <div className="vr-preview-presets">
              {wristMenuPresets.map((preset) => (
                <button
                  key={preset.label}
                  className="secondary-button"
                  disabled={!ready}
                  onClick={() => {
                    cancel();
                    send({ type: "menu_items", items: preset.items });
                  }}
                >
                  {preset.label}
                </button>
              ))}
            </div>
            <small>菜单按钮 ({info.menu_items.length} / {MAX_WRIST_MENU_ITEMS})</small>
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
                  {wristMenuLabels[id]}
                </button>;
              })}
            </div>
          </> : <>
            <small>菜单项与不透明度由当前应用设置实时同步。</small>
            <div className="vr-preview-chips">
              {info.menu_items.map((id) => (
                <span key={id} className="vr-preview-chip is-active">{wristMenuLabels[id] ?? id}</span>
              ))}
            </div>
          </>}
        </section>}
        <section>
          <h2>{info?.panel === 4 || info?.panel === 5 || info?.panel === 9 ? "卡片位置" : "字幕位置"}</h2>
          <div className="vr-preview-actions">
            <button className="secondary-button" disabled={!ready || info?.busy} onClick={() => send({ type: "place", mode: "wrist" })}>
              <Hand size={15} />回到手腕
            </button>
            <button className="secondary-button" disabled={!ready || info?.busy} onClick={() => send({ type: "place", mode: "world" })}>
              移到面前
            </button>
          </div>
          <p>{info?.dragging ? "抓取中" : info?.busy ? "正在保存锚定模式" : info?.mode === "world" ? (info?.follow_view ? "固定在空间（跟随视角）" : "固定在空间") : "固定在手腕"}</p>
          <label className="vr-preview-range">
            深度 {depth.toFixed(2)} m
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
          {["俯仰", "偏航", "滚转"].map((label, i) => (
            <label className="vr-preview-range" key={label}>
              {label} {rotation[i]}°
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
            控制器追踪有效
          </label>
          <button className="secondary-button" disabled={!ready} onClick={() => send({ type: "origin_changed" })}>
            模拟追踪原点变化
          </button>
          <code className="vr-preview-pose">{info?.pose?.map((row) => row.map((v) => v.toFixed(3)).join("  ")).join("\n")}</code>
          <small>位置为合成 pose；LIVE 只保存锚定模式。</small>
        </section>
        <section>
          <h2>字幕内容</h2>
          <label>原文<textarea value={source} maxLength={8000} onChange={(e) => setSource(e.target.value)} /></label>
          <label>译文<textarea value={translation} maxLength={8000} onChange={(e) => setTranslation(e.target.value)} /></label>
          <button className="secondary-button" disabled={!ready} onClick={() => send({ type: "text", source, translation })}>注入字幕</button>
        </section>
        {!info?.live && <section>
          <h2>模拟执行</h2>
          <label className="vr-preview-check">
            <input type="checkbox" checked={info?.fail_save ?? false} disabled={!ready} onChange={(e) => send({ type: "save_failure", enabled: e.target.checked })} />
            模拟保存失败
          </label>
          <button className="secondary-button" disabled={!ready} onClick={() => { cancel(); send({ type: "reset" }); }}>
            <RotateCcw size={15} />重置模拟
          </button>
        </section>}
        <small>截图、设备绑定、真实追踪和游戏输入共存需要头显验证。</small>
      </aside>
    </div>
  </main>;
}
