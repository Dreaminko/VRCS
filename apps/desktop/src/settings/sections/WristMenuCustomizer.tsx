import {
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type ComponentType,
  type KeyboardEvent as ReactKeyboardEvent,
  type PointerEvent as ReactPointerEvent,
} from "react";
import {
  Bell,
  Captions,
  Crop,
  Globe,
  Languages,
  Layers3,
  Maximize2,
  MessageSquare,
  Mic,
  Radar,
  Radio,
  RotateCcw,
  ScanEye,
  ScanText,
  Settings2,
  UsersRound,
  VolumeX,
  Workflow,
  Zap,
} from "lucide-react";
import { useTranslation } from "react-i18next";

import { automationApi, subscribeAutomationsChanged } from "../../automation/api";
import type { AutomationRule } from "../../automation/types";
import { prefersReducedMotion } from "../../shared/app-motion";
import { useConfirmAction } from "../../shared/hooks/use-confirm-action";
import { networkCaptureFeatureEnabled } from "../../capture/vrchat-network";
import {
  makeAutomationWristMenuItemId,
  parseAutomationWristMenuItemId,
  type VrOverlayWristMenuItemId,
} from "../../shared/protocol/settings";
import { UniTextIcon } from "../../shared/ui/UniTextIcon";
import { hasUniTextPortConflict } from "../../shared/protocol/vr-dashboard";
import type { Settings } from "../types";
import {
  ALL_WRIST_MENU_ITEMS,
  DEFAULT_WRIST_MENU_ITEMS,
  MAX_WRIST_MENU_ITEMS,
  insertWristMenuItem,
  moveWristMenuItem,
  normalizeWristMenuItems,
  removeWristMenuItem,
} from "../vr-overlay-settings";

interface WristMenuItemMeta {
  id: VrOverlayWristMenuItemId;
  icon: ComponentType<{ size?: number; strokeWidth?: number; "aria-hidden"?: boolean | "true" | "false" }>;
  labelKey: string;
  primary?: boolean;
}

const ITEM_CATALOG: readonly WristMenuItemMeta[] = [
  { id: "wrist", icon: MessageSquare, labelKey: "settings.vrDashboard.wrist" },
  { id: "headset", icon: Captions, labelKey: "settings.vrDashboard.headset" },
  { id: "osc", icon: Radio, labelKey: "settings.vrOverlay.wristMenuItemOsc" },
  { id: "ocr_gesture", icon: Crop, labelKey: "settings.vrDashboard.gesture" },
  { id: "players", icon: UsersRound, labelKey: "settings.vrOverlay.wristMenuItemPlayers" },
  { id: "network_capture", icon: Radar, labelKey: "settings.vrOverlay.wristMenuItemNetworkCapture" },
  { id: "capture", icon: Mic, labelKey: "settings.vrOverlay.wristMenuItemCapture", primary: true },
  { id: "settings", icon: Settings2, labelKey: "settings.vrOverlay.settings" },
  { id: "unitext", icon: UniTextIcon, labelKey: "settings.unitext.title" },
  { id: "osc_mute_sync", icon: VolumeX, labelKey: "settings.vrOverlay.wristMenuItemOscMuteSync" },
  { id: "translation", icon: Languages, labelKey: "settings.vrOverlay.wristMenuItemTranslation" },
  { id: "ocr", icon: ScanText, labelKey: "settings.vrDashboard.ocr" },
  { id: "vision", icon: ScanEye, labelKey: "settings.vrDashboard.vision" },
  { id: "layout_edit", icon: Maximize2, labelKey: "settings.vrDashboard.layoutEditEnter" },
];

const ITEM_META_MAP = new Map<VrOverlayWristMenuItemId, WristMenuItemMeta>(
  ITEM_CATALOG.map((item) => [item.id, item]),
);

function automationIconComponent(
  icon: string,
): ComponentType<{ size?: number; strokeWidth?: number; "aria-hidden"?: boolean | "true" | "false" }> {
  switch (icon) {
    case "globe":
      return Globe;
    case "languages":
      return Languages;
    case "mic":
      return Mic;
    case "zap":
    case "sparkles":
      return Zap;
    case "layers":
      return Layers3;
    case "bell":
      return Bell;
    default:
      return Workflow;
  }
}

const DRAG_THRESHOLD_PX = 6;
const FLIP_DURATION_MS = 220;
const FLIP_EASING = "cubic-bezier(0.16, 1, 0.3, 1)";

type DragSource = "active" | "pool";

interface DragSession {
  id: VrOverlayWristMenuItemId;
  source: DragSource;
  pointerId: number;
  startX: number;
  startY: number;
  clientX: number;
  clientY: number;
  started: boolean;
  initialItems: VrOverlayWristMenuItemId[];
}

function arraysEqual(a: readonly VrOverlayWristMenuItemId[], b: readonly VrOverlayWristMenuItemId[]): boolean {
  return a.length === b.length && a.every((item, index) => item === b[index]);
}

function pointInside(rect: DOMRect, x: number, y: number, pad = 14): boolean {
  return x >= rect.left - pad && x <= rect.right + pad && y >= rect.top - pad && y <= rect.bottom + pad;
}

export function WristMenuCustomizer({
  draft,
  os,
  previewOpacity,
  onChange,
}: {
  draft: Settings;
  os?: string;
  previewOpacity?: number | null;
  onChange: (items: VrOverlayWristMenuItemId[]) => void;
}) {
  const { t } = useTranslation();
  const confirmAction = useConfirmAction();
  const [automations, setAutomations] = useState<AutomationRule[]>([]);
  const [automationsLoaded, setAutomationsLoaded] = useState(false);

  useEffect(() => {
    if (!draft.features.automation) {
      setAutomations([]);
      setAutomationsLoaded(false);
      return;
    }
    let cancelled = false;
    const load = () => {
      void automationApi
        .list()
        .then((res) => {
          if (!cancelled) {
            setAutomations(res.automations);
            setAutomationsLoaded(true);
          }
        })
        .catch(() => {
          if (!cancelled) setAutomationsLoaded(true);
        });
    };
    load();
    return subscribeAutomationsChanged(load);
  }, [draft.features.automation]);

  const automationsById = new Map<string, AutomationRule>(
    automations.map((rule) => [rule.id, rule]),
  );

  function resolveItem(id: VrOverlayWristMenuItemId): {
    icon: ComponentType<{ size?: number; strokeWidth?: number; "aria-hidden"?: boolean | "true" | "false" }>;
    label: string;
    primary?: boolean;
  } | null {
    const builtin = ITEM_META_MAP.get(id);
    if (builtin) {
      return {
        icon: builtin.icon,
        label: t(builtin.labelKey),
        primary: builtin.primary,
      };
    }
    const autoId = parseAutomationWristMenuItemId(id);
    if (!autoId) return null;
    const rule = automationsById.get(autoId);
    return {
      icon: automationIconComponent(rule?.icon ?? "workflow"),
      label: rule?.name ?? t("automation.title"),
    };
  }

  const supportsSettingsItem = os === "linux";
  const defaultItems: VrOverlayWristMenuItemId[] = supportsSettingsItem
    ? [...DEFAULT_WRIST_MENU_ITEMS]
    : DEFAULT_WRIST_MENU_ITEMS.filter((id) => id !== "settings");
  const rawCommitted = normalizeWristMenuItems(draft.vr_overlay.wrist_menu.items);
  const filteredCommitted = supportsSettingsItem
    ? rawCommitted
    : rawCommitted.filter((id) => id !== "settings");
  const committedItems = filteredCommitted.length > 0 ? filteredCommitted : defaultItems;
  const [previewItems, setPreviewItems] = useState<VrOverlayWristMenuItemId[] | null>(null);
  const [dragVisual, setDragVisual] = useState<{
    id: VrOverlayWristMenuItemId;
    x: number;
    y: number;
    overPool: boolean;
  } | null>(null);

  const capsuleRef = useRef<HTMLDivElement>(null);
  const poolRef = useRef<HTMLDivElement>(null);
  const dragRef = useRef<DragSession | null>(null);
  const previewRef = useRef<VrOverlayWristMenuItemId[]>(committedItems);
  const onChangeRef = useRef(onChange);
  onChangeRef.current = onChange;

  const tilePositionsRef = useRef<Map<string, number> | null>(null);
  const capsuleWidthRef = useRef<number | null>(null);
  const capsuleAnimRef = useRef<Animation | null>(null);
  const animationsRef = useRef(new Map<HTMLElement, Animation>());

  const activeItems = previewItems ?? committedItems;
  if (!previewItems) {
    previewRef.current = committedItems;
  }

  const automationPoolIds: VrOverlayWristMenuItemId[] = draft.features.automation
    ? automations.map((rule) => makeAutomationWristMenuItemId(rule.id))
    : [];
  const availableItems: VrOverlayWristMenuItemId[] = [
    ...ALL_WRIST_MENU_ITEMS.filter(
      (id) => (supportsSettingsItem || id !== "settings") && !activeItems.includes(id),
    ),
    ...automationPoolIds.filter((id) => !activeItems.includes(id)),
  ];
  const isDefault = arraysEqual(activeItems, defaultItems);
  const cannotRemove = activeItems.length <= 1;
  const atMax = activeItems.length >= MAX_WRIST_MENU_ITEMS;

  function itemActive(id: VrOverlayWristMenuItemId): boolean {
    switch (id) {
      case "wrist":
        return draft.vr_overlay.wrist.enabled;
      case "headset":
        return draft.vr_overlay.headset.enabled;
      case "osc":
        return draft.osc.enabled;
      case "ocr_gesture":
        return draft.ocr.hand_gesture_enabled;
      case "unitext":
        return draft.unitext.enabled;
      case "osc_mute_sync":
        return draft.osc.mute_sync_enabled;
      case "translation":
        return draft.translation.mode === "automatic";
      case "ocr":
        return draft.ocr.enabled;
      case "vision":
        return draft.vision.vr_enabled;
      default:
        return false;
    }
  }

  function itemHint(id: VrOverlayWristMenuItemId): string | null {
    const autoId = parseAutomationWristMenuItemId(id);
    if (autoId) {
      if (!draft.features.automation) {
        return t("settings.vrOverlay.wristMenuFeatureDisabled");
      }
      if (automationsLoaded && !automationsById.has(autoId)) {
        return t("settings.vrOverlay.wristMenuAutomationMissing");
      }
      return null;
    }
    if (id === "ocr_gesture" && !draft.features.ocr && !draft.features.visual_question_answering) {
      return t("settings.vrOverlay.wristMenuFeatureDisabled");
    }
    if (id === "ocr" && (!draft.features.ocr || !draft.ocr.master_enabled)) {
      return t("settings.vrOverlay.wristMenuFeatureDisabled");
    }
    if (id === "vision" && (!draft.features.visual_question_answering || !draft.vision.enabled)) {
      return t("settings.vrOverlay.wristMenuFeatureDisabled");
    }
    if (id === "network_capture" && !networkCaptureFeatureEnabled(draft)) {
      return t("settings.vrOverlay.wristMenuFeatureDisabled");
    }
    if (id === "unitext" && !draft.features.unitext) {
      return t("settings.vrOverlay.wristMenuFeatureDisabled");
    }
    if (id === "unitext" && hasUniTextPortConflict(draft)) {
      return t("settings.vrOverlay.wristMenuPortConflict");
    }
    if (id === "settings" && draft.vr_overlay.backend === "openvr") {
      return t("settings.vrOverlay.wristMenuOpenXrOnly");
    }
    return null;
  }

  function snapshotLayout() {
    const capsule = capsuleRef.current;
    if (!capsule) return;
    if (capsuleWidthRef.current === null) {
      capsuleWidthRef.current = capsule.getBoundingClientRect().width;
    }
    if (tilePositionsRef.current === null) {
      const map = new Map<string, number>();
      for (const node of capsule.querySelectorAll<HTMLElement>("[data-menu-item]")) {
        const id = node.dataset.menuItem;
        if (id) map.set(id, node.getBoundingClientRect().left);
      }
      tilePositionsRef.current = map;
    }
  }

  function updatePreview(next: VrOverlayWristMenuItemId[]) {
    if (arraysEqual(next, previewRef.current)) return;
    snapshotLayout();
    previewRef.current = next;
    setPreviewItems(next);
  }

  useLayoutEffect(() => {
    const previous = tilePositionsRef.current;
    const prevWidth = capsuleWidthRef.current;
    tilePositionsRef.current = null;
    capsuleWidthRef.current = null;

    const capsule = capsuleRef.current;
    if (capsuleAnimRef.current) {
      capsuleAnimRef.current.cancel();
      capsuleAnimRef.current = null;
    }
    if (capsule) {
      capsule.style.flexWrap = "";
      capsule.style.overflow = "";
    }
    for (const anim of animationsRef.current.values()) anim.cancel();
    animationsRef.current.clear();

    if ((!previous && prevWidth === null) || prefersReducedMotion() || !capsule) return;

    const nodes = [...capsule.querySelectorAll<HTMLElement>("[data-menu-item]")];
    const nextWidth = capsule.getBoundingClientRect().width;
    const rects = nodes.map((node) => ({
      node,
      id: node.dataset.menuItem,
      rect: node.getBoundingClientRect(),
    }));
    const tops = rects.map((entry) => entry.rect.top);
    const isSingleRow = tops.length <= 1 || Math.max(...tops) - Math.min(...tops) < 8;

    const deltas = rects.map(({ node, id, rect }) => ({
      node,
      id,
      prevLeft: id && previous ? previous.get(id) : undefined,
      delta: id && previous && previous.get(id) !== undefined ? previous.get(id)! - rect.left : 0,
    }));

    if (prevWidth !== null && Math.abs(nextWidth - prevWidth) >= 0.5 && capsule.animate) {
      if (isSingleRow) {
        capsule.style.flexWrap = "nowrap";
        capsule.style.overflow = "clip";
      }
      const anim = capsule.animate(
        [{ width: `${prevWidth}px` }, { width: `${nextWidth}px` }],
        { duration: FLIP_DURATION_MS, easing: FLIP_EASING },
      );
      capsuleAnimRef.current = anim;
      void anim.finished.then(() => {
        if (capsuleAnimRef.current === anim) {
          capsuleAnimRef.current = null;
          capsule.style.flexWrap = "";
          capsule.style.overflow = "";
        }
      }, () => {});
    }

    for (const { node, id, prevLeft, delta } of deltas) {
      if (id === dragRef.current?.id || !node.animate) continue;
      if (prevLeft === undefined) {
        if (!previous) continue;
        const anim = node.animate(
          [
            { opacity: 0, transform: "scale(0.82)" },
            { opacity: 1, transform: "scale(1)" },
          ],
          { duration: FLIP_DURATION_MS, easing: FLIP_EASING },
        );
        animationsRef.current.set(node, anim);
        void anim.finished.then(() => {
          if (animationsRef.current.get(node) === anim) animationsRef.current.delete(node);
        }, () => {});
      } else if (Math.abs(delta) >= 0.5) {
        const anim = node.animate(
          [{ transform: `translateX(${delta}px)` }, { transform: "translateX(0px)" }],
          { duration: FLIP_DURATION_MS, easing: FLIP_EASING },
        );
        animationsRef.current.set(node, anim);
        void anim.finished.then(() => {
          if (animationsRef.current.get(node) === anim) animationsRef.current.delete(node);
        }, () => {});
      }
    }
  }, [activeItems]);

  function commitItems(next: VrOverlayWristMenuItemId[]) {
    if (!arraysEqual(next, committedItems)) {
      snapshotLayout();
      onChangeRef.current(next);
    }
  }

  function finishDrag(cancelled: boolean) {
    const session = dragRef.current;
    dragRef.current = null;
    setDragVisual(null);
    if (!session || !session.started) return;
    const finalItems = cancelled ? session.initialItems : previewRef.current;
    setPreviewItems(null);
    previewRef.current = finalItems;
    if (!cancelled && !arraysEqual(finalItems, session.initialItems)) {
      onChangeRef.current(finalItems);
    }
  }

  function evaluateDragTarget(session: DragSession) {
    const capsule = capsuleRef.current;
    const pool = poolRef.current;
    if (!capsule) return;

    const capsuleRect = capsule.getBoundingClientRect();
    const poolRect = pool?.getBoundingClientRect();
    const overCapsule = pointInside(capsuleRect, session.clientX, session.clientY, 24);
    const overPool = Boolean(poolRect && pointInside(poolRect, session.clientX, session.clientY, 16));

    if (overCapsule) {
      const tiles = [...capsule.querySelectorAll<HTMLElement>("[data-menu-item]")]
        .filter((el) => el.dataset.menuItem !== session.id);
      let insertIndex = 0;
      if (tiles.length > 0) {
        const rects = tiles.map((tile) => tile.getBoundingClientRect());
        const minTop = Math.min(...rects.map((r) => r.top));
        const maxBottom = Math.max(...rects.map((r) => r.bottom));
        const clampedY = Math.max(minTop, Math.min(session.clientY, maxBottom));
        for (const rect of rects) {
          if (rect.bottom < clampedY || (rect.top <= clampedY && rect.left + rect.width / 2 < session.clientX)) {
            insertIndex += 1;
          }
        }
      }
      const next = previewRef.current.includes(session.id)
        ? moveWristMenuItem(previewRef.current, session.id, insertIndex)
        : insertWristMenuItem(previewRef.current, session.id, insertIndex);
      updatePreview(next);
    } else if (overPool && session.initialItems.length > 1) {
      if (previewRef.current.includes(session.id) && previewRef.current.length > 1) {
        updatePreview(removeWristMenuItem(previewRef.current, session.id));
      }
    } else if (session.source === "pool" && previewRef.current.includes(session.id)) {
      updatePreview(removeWristMenuItem(previewRef.current, session.id));
    }

    setDragVisual({
      id: session.id,
      x: session.clientX,
      y: session.clientY,
      overPool: Boolean(overPool && session.source === "active" && session.initialItems.length > 1),
    });
  }

  useEffect(() => {
    const onMove = (event: PointerEvent) => {
      const session = dragRef.current;
      if (!session || session.pointerId !== event.pointerId) return;
      session.clientX = event.clientX;
      session.clientY = event.clientY;
      if (!session.started) {
        if (Math.hypot(event.clientX - session.startX, event.clientY - session.startY) < DRAG_THRESHOLD_PX) {
          return;
        }
        session.started = true;
        previewRef.current = session.initialItems;
        setPreviewItems(session.initialItems);
      }
      if (event.cancelable) event.preventDefault();
      evaluateDragTarget(session);
    };
    const onUp = (event: PointerEvent) => {
      if (dragRef.current?.pointerId === event.pointerId) {
        finishDrag(false);
      }
    };
    const onCancel = (event: PointerEvent) => {
      if (dragRef.current?.pointerId === event.pointerId) {
        finishDrag(true);
      }
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape" && dragRef.current?.started) {
        event.preventDefault();
        finishDrag(true);
      }
    };
    const onBlur = () => {
      if (dragRef.current?.started) finishDrag(true);
    };
    window.addEventListener("pointermove", onMove, { passive: false });
    window.addEventListener("pointerup", onUp);
    window.addEventListener("pointercancel", onCancel);
    window.addEventListener("blur", onBlur);
    window.addEventListener("keydown", onKeyDown, true);
    return () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
      window.removeEventListener("pointercancel", onCancel);
      window.removeEventListener("blur", onBlur);
      window.removeEventListener("keydown", onKeyDown, true);
      capsuleAnimRef.current?.cancel();
      for (const anim of animationsRef.current.values()) anim.cancel();
    };
  }, []);

  function startPointerTracking(
    id: VrOverlayWristMenuItemId,
    source: DragSource,
    event: ReactPointerEvent<HTMLElement>,
  ) {
    if (!event.isPrimary || event.button !== 0 || dragRef.current) return;
    if (source === "pool" && committedItems.length >= MAX_WRIST_MENU_ITEMS) return;
    dragRef.current = {
      id,
      source,
      pointerId: event.pointerId,
      startX: event.clientX,
      startY: event.clientY,
      clientX: event.clientX,
      clientY: event.clientY,
      started: false,
      initialItems: committedItems,
    };
  }

  function onTileKeyDown(id: VrOverlayWristMenuItemId, index: number, event: ReactKeyboardEvent<HTMLElement>) {
    if (event.key === "ArrowLeft" && index > 0) {
      event.preventDefault();
      commitItems(moveWristMenuItem(committedItems, id, index - 1));
    } else if (event.key === "ArrowRight" && index < committedItems.length - 1) {
      event.preventDefault();
      commitItems(moveWristMenuItem(committedItems, id, index + 1));
    } else if ((event.key === "Delete" || event.key === "Backspace") && !cannotRemove) {
      event.preventDefault();
      commitItems(removeWristMenuItem(committedItems, id));
    }
  }

  const ghostMeta = dragVisual ? resolveItem(dragVisual.id) : null;
  const ghostHint = dragVisual ? itemHint(dragVisual.id) : null;
  const ghostActive = Boolean(dragVisual && ghostMeta && !ghostMeta.primary && !ghostHint && itemActive(dragVisual.id));
  const capsuleBtnSize = 42;
  const capsuleIconSize = 21;
  const menuOpacity = previewOpacity ?? draft.vr_overlay.wrist_menu.opacity ?? 1;

  return (
    <div className="wrist-menu-customizer">
      <div className="wrist-menu-customizer-head">
        <div className="wrist-menu-customizer-title">
          <span>{t("settings.vrOverlay.wristMenuItems")}</span>
          <span className="vr-overlay-details-chip">
            {activeItems.length} / {MAX_WRIST_MENU_ITEMS}
          </span>
        </div>
        <div className="wrist-menu-customizer-actions">
          <button
            className="secondary-button wrist-menu-compact-btn"
            type="button"
            disabled={isDefault}
            onClick={(event) => confirmAction.confirm({
              anchor: event?.currentTarget,
              tone: "primary",
              title: t("settings.vrOverlay.restoreDefaults"),
              message: t("settings.vrOverlay.wristMenuRestoreDefaultsConfirm"),
              confirmLabel: t("settings.vrOverlay.restoreDefaults"),
              icon: <RotateCcw size={15} aria-hidden="true" />,
              onConfirm: () => commitItems([...defaultItems]),
            })}
          >
            <RotateCcw size={14} aria-hidden="true" />
            {t("settings.vrOverlay.restoreDefaults")}
          </button>
        </div>
      </div>

      <div className="wrist-menu-editor">
          <div
            ref={capsuleRef}
            role="list"
            className={`wrist-menu-capsule-zone ${dragVisual ? "is-drop-ready" : ""}`}
            style={{
              opacity: dragVisual ? Math.max(menuOpacity, 0.85) : menuOpacity,
              ["--wrist-capsule-btn" as string]: `${capsuleBtnSize}px`,
            }}
            aria-label={t("settings.vrOverlay.wristMenuItems")}
          >
            {activeItems.map((id, index) => {
              const meta = resolveItem(id);
              if (!meta) return null;
              const Icon = meta.icon;
              const label = meta.label;
              const isGhostSource = dragVisual?.id === id;
              const hint = itemHint(id);
              const isActive = !meta.primary && !hint && itemActive(id);
              return (
                <div
                  key={id}
                  data-menu-item={id}
                  tabIndex={0}
                  role="listitem"
                  aria-label={label}
                  data-tooltip={dragVisual ? undefined : (hint ? `${label} · ${hint}` : label)}
                  className={[
                    "wrist-menu-token",
                    meta.primary ? "is-primary" : "",
                    isActive ? "is-active" : "",
                    isGhostSource ? "is-dragging-placeholder" : "",
                    hint ? "is-muted" : "",
                  ].filter(Boolean).join(" ")}
                  onPointerDown={(e) => startPointerTracking(id, "active", e)}
                  onKeyDown={(e) => onTileKeyDown(id, index, e)}
                >
                  <span className="wrist-menu-circle">
                    <Icon size={capsuleIconSize} strokeWidth={1.8} aria-hidden="true" />
                  </span>
                </div>
              );
            })}
          </div>

          <div
            ref={poolRef}
            className={`wrist-menu-pool ${dragVisual?.overPool ? "is-remove-target" : ""}`}
            aria-label={t("settings.vrOverlay.wristMenuPoolTitle")}
          >
            <div className="wrist-menu-pool-header">
              <span>{t("settings.vrOverlay.wristMenuPoolTitle")}</span>
            </div>
            {availableItems.length === 0 ? (
              <div className="wrist-menu-pool-empty">{t("settings.vrOverlay.wristMenuPoolEmpty")}</div>
            ) : (
              <div className="wrist-menu-pool-row">
                {availableItems.map((id) => {
                  const meta = resolveItem(id);
                  if (!meta) return null;
                  const Icon = meta.icon;
                  const label = meta.label;
                  const hint = itemHint(id);
                  const isActive = !meta.primary && !hint && itemActive(id);
                  const isGhostSource = dragVisual?.id === id;
                  return (
                    <div
                      key={id}
                      role="button"
                      tabIndex={atMax ? -1 : 0}
                      aria-disabled={atMax || undefined}
                      className={[
                        "wrist-menu-token",
                        meta.primary ? "is-primary" : "",
                        isActive ? "is-active" : "",
                        isGhostSource ? "is-dragging-placeholder" : "",
                        hint ? "is-muted" : "",
                        atMax ? "is-pool-disabled" : "",
                      ].filter(Boolean).join(" ")}
                      onPointerDown={(e) => startPointerTracking(id, "pool", e)}
                      onKeyDown={(e) => {
                        if ((e.key === "Enter" || e.key === " ") && !atMax) {
                          e.preventDefault();
                          commitItems(insertWristMenuItem(committedItems, id));
                        }
                      }}
                    >
                      <span className="wrist-menu-circle">
                        <Icon size={20} strokeWidth={1.8} aria-hidden="true" />
                      </span>
                      <span className="wrist-menu-token-label">{label}</span>
                      {hint && <span className="wrist-menu-token-hint">{hint}</span>}
                    </div>
                  );
                })}
              </div>
            )}
          </div>
        </div>

      {dragVisual && ghostMeta && (
        <div
          className={[
            "wrist-menu-drag-ghost",
            ghostMeta.primary ? "is-primary" : "",
            ghostActive ? "is-active" : "",
          ].filter(Boolean).join(" ")}
          style={{
            left: `${dragVisual.x}px`,
            top: `${dragVisual.y}px`,
          }}
          aria-hidden="true"
        >
          <ghostMeta.icon size={22} strokeWidth={1.8} />
        </div>
      )}
      {confirmAction.dialog}
    </div>
  );
}
