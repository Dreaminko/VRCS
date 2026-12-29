import {
  ArrowLeft,
  Bell,
  BellRing,
  Blocks,
  BookOpenText,
  Bot,
  Clock,
  Copy,
  EyeOff,
  FlaskConical,
  GitBranch,
  Globe,
  GripVertical,
  Hand,
  History,
  Languages,
  Layers3,
  LayoutGrid,
  ListFilter,
  LoaderCircle,
  LogOut,
  MessageSquarePlus,
  MessageSquareText,
  Mic,
  MicOff,
  Minus,
  OctagonX,
  PanelRightClose,
  PanelRightOpen,
  Play,
  Plus,
  Radio,
  Redo2,
  RefreshCw,
  RotateCcw,
  Save,
  Sliders,
  SlidersHorizontal,
  Trash2,
  Undo2,
  Workflow,
  X,
  Zap,
} from "lucide-react";
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import type { PointerEvent as ReactPointerEvent, ReactNode } from "react";
import { useTranslation } from "react-i18next";

import { useAnimatedList } from "../../shared/hooks/use-animated-list";
import { useAnimatedPresence } from "../../shared/hooks/use-animated-presence";
import { useConfirmAction } from "../../shared/hooks/use-confirm-action";
import { useDismissibleLayer } from "../../shared/hooks/use-dismissible-layer";
import { useScrollEdges } from "../../shared/hooks/use-scroll-edges";
import { isImeComposingEvent } from "../../shared/lib/ime";
import { useUndoToast } from "../../shared/ui/UndoToast";
import { TRANSLATION_LANGUAGE_CODES } from "../../shared/lib/language-catalog";
import type { GlossarySource, LanguagePreset } from "../../shared/protocol/settings";
import { DropdownField, type DropdownOption } from "../../shared/ui/DropdownField";
import { NumericStepperInput, PreferenceToggle } from "../../shared/ui/FormControls";
import { InlineAlert } from "../../shared/ui/InlineAlert";
import { LanguagePicker } from "../../shared/ui/LanguagePicker";
import { SegmentedToggleGroup } from "../../shared/ui/SegmentedToggleGroup";
import { UniTextIcon } from "../../shared/ui/UniTextIcon";
import {
  autoArrangeFlows,
  cloneFlowWithFreshIds,
  createDefaultBlock,
  createFlow,
  duplicateBlockInFlows,
  findBlockInFlows,
  hitTestBlockDrop,
  insertBlockInFlows,
  moveBlockInFlows,
  nextFlowPosition,
  normalizeFlows,
  removeBlockInFlows,
  syncDefinitionWithFlows,
  updateBlockInFlows,
  type DropTarget,
} from "../block-tree";
import {
  CONDITION_CATALOG,
  createConditionForField,
  findDefaultConditionTargetInFlows,
  hitTestConditionDrop,
  hitTestFlowHeader,
  insertConditionInFlows,
  INSTANCE_ACCESS_VALUES,
  moveConditionInFlows,
  TRIGGER_CONDITION_PREFIX,
  triggerConditionContainerId,
  WORLD_REGION_VALUES,
  wrapConditionInIfBlock,
  type ConditionFieldMeta,
} from "../condition-catalog";
import type {
  AutomationBlock,
  AutomationBlockType,
  AutomationColor,
  AutomationContext,
  AutomationFlow,
  AutomationIcon,
  AutomationInput,
  AutomationRule,
  AutomationRunRecord,
  AutomationTestInput,
  BlockTrace,
  Condition,
  ConditionField,
  NotifyChannel,
  OscValueType,
  TriggerType,
  UnitextAction,
  VrOverlayTarget,
} from "../types";
import {
  commitDraftHistoryBoundary,
  createDraftHistory,
  isEditableKeyboardTarget,
  pushDraftHistory,
  redoDraftHistory,
  undoDraftHistory,
  type PushDraftHistoryOptions,
} from "../draft-history";
import { AutomationAiChat } from "./AutomationAiChat";
import { ConditionBlockList, renderConditionFieldIcon } from "./ConditionBlockList";

const COLORS: readonly AutomationColor[] = ["blue", "teal", "green", "amber", "purple", "rose"];
const ICONS: readonly AutomationIcon[] = ["workflow", "globe", "languages", "mic", "zap", "layers", "bell"];

const TRIGGER_TYPES: readonly TriggerType[] = [
  "condition.matched",
  "vrchat.world_entered",
  "vrchat.world_left",
  "vrchat.mute_changed",
  "manual",
];

const EVENT_TRIGGER_TYPES: readonly Exclude<TriggerType, "condition.matched">[] = [
  "vrchat.world_entered",
  "vrchat.world_left",
  "vrchat.mute_changed",
  "manual",
];

const TRIGGER_ACCENT: Record<TriggerType, AutomationColor> = {
  "condition.matched": "teal",
  "vrchat.world_entered": "blue",
  "vrchat.world_left": "teal",
  "vrchat.mute_changed": "amber",
  manual: "purple",
};

function renderTriggerIcon(triggerType: TriggerType, size = 15): ReactNode {
  switch (triggerType) {
    case "condition.matched":
      return <ListFilter size={size} aria-hidden="true" />;
    case "vrchat.world_entered":
      return <Globe size={size} aria-hidden="true" />;
    case "vrchat.world_left":
      return <LogOut size={size} aria-hidden="true" />;
    case "vrchat.mute_changed":
      return <MicOff size={size} aria-hidden="true" />;
    case "manual":
      return <Zap size={size} aria-hidden="true" />;
  }
}

const MIN_ZOOM = 0.55;
const MAX_ZOOM = 1.4;
const DEFAULT_CANVAS_PAN = { x: 0, y: 92 };
const clampZoom = (z: number) => Math.max(MIN_ZOOM, Math.min(MAX_ZOOM, Math.round(z * 100) / 100));

export function renderAutomationIcon(icon: string, size = 16): ReactNode {
  switch (icon) {
    case "globe":
      return <Globe size={size} aria-hidden="true" />;
    case "languages":
      return <Languages size={size} aria-hidden="true" />;
    case "mic":
      return <Mic size={size} aria-hidden="true" />;
    case "layers":
      return <Layers3 size={size} aria-hidden="true" />;
    case "zap":
    case "sparkles":
      return <Zap size={size} aria-hidden="true" />;
    case "bell":
      return <Bell size={size} aria-hidden="true" />;
    default:
      return <Workflow size={size} aria-hidden="true" />;
  }
}

interface LibraryItem {
  type: AutomationBlockType;
  group: "logic" | "language" | "output";
  accent: string;
  icon: ReactNode;
}

const LIBRARY_ITEMS: readonly LibraryItem[] = [
  { type: "if_else", group: "logic", accent: "purple", icon: <GitBranch size={15} aria-hidden="true" /> },
  { type: "wait", group: "logic", accent: "amber", icon: <Clock size={15} aria-hidden="true" /> },
  { type: "stop", group: "logic", accent: "rose", icon: <OctagonX size={15} aria-hidden="true" /> },
  { type: "apply_language_preset", group: "language", accent: "blue", icon: <Languages size={15} aria-hidden="true" /> },
  { type: "set_language_override", group: "language", accent: "blue", icon: <Globe size={15} aria-hidden="true" /> },
  { type: "reset_language_global", group: "language", accent: "teal", icon: <RotateCcw size={15} aria-hidden="true" /> },
  { type: "set_glossary_source_enabled", group: "language", accent: "purple", icon: <BookOpenText size={15} aria-hidden="true" /> },
  { type: "set_osc_enabled", group: "output", accent: "green", icon: <Radio size={15} aria-hidden="true" /> },
  { type: "send_chatbox", group: "output", accent: "blue", icon: <MessageSquareText size={15} aria-hidden="true" /> },
  { type: "send_osc_parameter", group: "output", accent: "purple", icon: <Sliders size={15} aria-hidden="true" /> },
  { type: "set_unitext", group: "output", accent: "teal", icon: <UniTextIcon size={15} aria-hidden="true" /> },
  { type: "set_vr_overlay_visible", group: "output", accent: "blue", icon: <Layers3 size={15} aria-hidden="true" /> },
  { type: "set_capture_running", group: "output", accent: "green", icon: <Mic size={15} aria-hidden="true" /> },
  { type: "create_conversation", group: "output", accent: "teal", icon: <MessageSquarePlus size={15} aria-hidden="true" /> },
  { type: "notify", group: "output", accent: "amber", icon: <Bell size={15} aria-hidden="true" /> },
];

type ConditionDropSlot = {
  blockId: string;
  index: number;
};

type DragSession =
  | {
      kind: "library_trigger";
      triggerType: TriggerType;
      label: string;
      startX: number;
      startY: number;
      x: number;
      y: number;
      active: boolean;
    }
  | {
      kind: "library_block";
      blockType: AutomationBlockType;
      label: string;
      startX: number;
      startY: number;
      x: number;
      y: number;
      active: boolean;
    }
  | {
      kind: "existing_block";
      blockType: AutomationBlockType;
      blockId: string;
      label: string;
      startX: number;
      startY: number;
      x: number;
      y: number;
      active: boolean;
    }
  | {
      kind: "library_condition";
      field: ConditionField;
      label: string;
      startX: number;
      startY: number;
      x: number;
      y: number;
      active: boolean;
    }
  | {
      kind: "existing_condition";
      field: ConditionField;
      sourceBlockId: string;
      sourceIndex: number;
      label: string;
      startX: number;
      startY: number;
      x: number;
      y: number;
      active: boolean;
    };

type CanvasPanSession = {
  startX: number;
  startY: number;
  originX: number;
  originY: number;
};

type FlowMoveSession = {
  flowId: string;
  startX: number;
  startY: number;
  originX: number;
  originY: number;
  moved: boolean;
};

export function AutomationEditor({
  rule,
  presets,
  glossarySources = [],
  liveContext,
  vrOverlayEnabled = false,
  pinnedToWristMenu = false,
  wristMenuFull = false,
  wristMenuBusy = false,
  canUnpinWristMenu = true,
  onToggleWristMenu,
  onDirtyChange,
  onBack,
  onSave,
  onRunNow,
  onTest,
  onLoadRuns,
}: {
  rule: AutomationRule;
  presets: LanguagePreset[];
  glossarySources?: GlossarySource[];
  liveContext: AutomationContext | null;
  vrOverlayEnabled?: boolean;
  pinnedToWristMenu?: boolean;
  wristMenuFull?: boolean;
  wristMenuBusy?: boolean;
  canUnpinWristMenu?: boolean;
  onToggleWristMenu?: () => void;
  onDirtyChange?: (dirty: boolean) => void;
  onBack: () => void;
  onSave: (id: string, input: AutomationInput) => Promise<AutomationRule>;
  onRunNow: (id: string) => Promise<AutomationRunRecord>;
  onTest: (id: string, input: AutomationTestInput) => Promise<AutomationRunRecord>;
  onLoadRuns: (id: string) => Promise<AutomationRunRecord[]>;
}) {
  const { t } = useTranslation();
  const [history, setHistory] = useState(() => {
    const cloned = structuredClone(rule.definition);
    const initialFlows = normalizeFlows(cloned);
    return createDraftHistory<AutomationInput>({
      name: rule.name,
      icon: rule.icon,
      color: rule.color,
      enabled: rule.enabled,
      definition: syncDefinitionWithFlows(cloned, initialFlows),
    });
  });
  const draft = history.present;
  const [savedSnapshot, setSavedSnapshot] = useState(() => JSON.stringify(history.present));
  const dirty = useMemo(() => JSON.stringify(draft) !== savedSnapshot, [draft, savedSnapshot]);
  const canUndo = history.past.length > 0;
  const canRedo = history.future.length > 0;
  const confirmAction = useConfirmAction();
  const { showUndoToast, dismissUndoToast } = useUndoToast();
  const mountedRef = useRef(true);
  const flowDeleteToastActiveRef = useRef(false);
  const [saving, setSaving] = useState(false);
  const [saveError, setSaveError] = useState<string | null>(null);
  const [appearanceOpen, setAppearanceOpen] = useState(false);
  const [libraryOpen, setLibraryOpen] = useState(true);
  const flows = useMemo(() => normalizeFlows(draft.definition), [draft.definition]);
  const [libraryTab, setLibraryTab] = useState<"actions" | "conditions">(() =>
    normalizeFlows(rule.definition).length === 0 ? "conditions" : "actions",
  );
  const [libraryTabSlide, setLibraryTabSlide] = useState<"none" | "from-left" | "from-right">("none");
  const [activeFlowId, setActiveFlowId] = useState<string | null>(() => flows[0]?.id ?? null);
  const [openHatSettingsId, setOpenHatSettingsId] = useState<string | null>(null);
  const [activeConditionTargetId, setActiveConditionTargetId] = useState<string | null>(() =>
    findDefaultConditionTargetInFlows(normalizeFlows(rule.definition)),
  );
  const [pan, setPan] = useState(DEFAULT_CANVAS_PAN);
  const [zoom, setZoom] = useState(1);
  const [isPanning, setIsPanning] = useState(false);
  const [isSettling, setIsSettling] = useState(false);
  const [movingFlowId, setMovingFlowId] = useState<string | null>(null);
  const [removingFlowIds, setRemovingFlowIds] = useState<string[]>([]);
  const [canvasDropHover, setCanvasDropHover] = useState(false);
  const [eventDropFlowId, setEventDropFlowId] = useState<string | null>(null);

  const [simOpen, setSimOpen] = useState(false);
  const [simMoreOpen, setSimMoreOpen] = useState(false);
  const [simTrigger, setSimTrigger] = useState<string>("all");
  const [simWorld, setSimWorld] = useState(liveContext?.world_name ?? "JP Tutorial 雑談");
  const [simRegion, setSimRegion] = useState(liveContext?.world_region ?? "jp");
  const [simAccess, setSimAccess] = useState(liveContext?.instance_access ?? "public");
  const [simMemberNames, setSimMemberNames] = useState((liveContext?.member_names ?? []).join(", "));
  const [simMuted, setSimMuted] = useState(liveContext?.muted ?? false);
  const [simMembers, setSimMembers] = useState(liveContext?.member_count ?? 4);
  const [simResult, setSimResult] = useState<AutomationRunRecord | null>(null);
  const [simRunning, setSimRunning] = useState(false);
  const [historyOpen, setHistoryOpen] = useState(false);
  const [aiOpen, setAiOpen] = useState(false);
  const [aiInitialized, setAiInitialized] = useState(false);
  const [runsLoading, setRunsLoading] = useState(false);
  const [runsError, setRunsError] = useState<string | null>(null);
  const [runs, setRuns] = useState<AutomationRunRecord[]>([]);
  const runsRequestIdRef = useRef(0);
  const [drag, setDrag] = useState<DragSession | null>(null);
  const [dropTarget, setDropTarget] = useState<DropTarget | null>(null);
  const [conditionDropTarget, setConditionDropTarget] = useState<ConditionDropSlot | null>(null);
  const appearancePresence = useAnimatedPresence(appearanceOpen, 140);
  const historyPresence = useAnimatedPresence(historyOpen, 180);
  const aiPresence = useAnimatedPresence(aiOpen, 180);
  const appearanceRef = useRef<HTMLDivElement | null>(null);
  const viewportRef = useRef<HTMLDivElement | null>(null);
  const hudRef = useRef<HTMLDivElement | null>(null);
  const libraryRef = useRef<HTMLElement | null>(null);
  const [hudAboveDock, setHudAboveDock] = useState(false);
  const [rightClearsDock, setRightClearsDock] = useState(false);
  const libraryScrollRef = useRef<HTMLDivElement | null>(null);
  const libraryFadesRef = useRef<HTMLDivElement | null>(null);
  const libraryScrollEdges = useScrollEdges(
    libraryScrollRef,
    `${libraryOpen ? 1 : 0}:${libraryTab}`,
    { targetRef: libraryFadesRef },
  );
  const historyScrollRef = useRef<HTMLDivElement | null>(null);
  const historyFadesRef = useRef<HTMLDivElement | null>(null);
  const historyScrollEdges = useScrollEdges(
    historyScrollRef,
    `${historyPresence.mounted ? 1 : 0}:${runs.length}:${runsLoading ? 1 : 0}:${runsError ? 1 : 0}`,
    { targetRef: historyFadesRef },
  );
  const settleTimerRef = useRef<number | null>(null);
  const panRef = useRef(pan);
  const zoomRef = useRef(zoom);
  const panSessionRef = useRef<CanvasPanSession | null>(null);
  const flowMoveRef = useRef<FlowMoveSession | null>(null);
  const dropTargetRef = useRef<DropTarget | null>(null);
  const conditionDropTargetRef = useRef<ConditionDropSlot | null>(null);
  const eventDropFlowIdRef = useRef<string | null>(null);
  const dragRef = useRef<DragSession | null>(null);
  const suppressLibraryClickRef = useRef(false);
  const defaultPresetId = presets[0]?.id ?? "";
  const defaultGlossaryId = glossarySources[0]?.id ?? "";

  useDismissibleLayer(appearanceOpen, appearanceRef, () => setAppearanceOpen(false));

  useEffect(() => {
    panRef.current = pan;
  }, [pan]);

  useEffect(() => {
    zoomRef.current = zoom;
  }, [zoom]);

  useEffect(() => {
    dropTargetRef.current = dropTarget;
  }, [dropTarget]);

  useEffect(() => {
    conditionDropTargetRef.current = conditionDropTarget;
  }, [conditionDropTarget]);

  useEffect(() => {
    eventDropFlowIdRef.current = eventDropFlowId;
  }, [eventDropFlowId]);

  useEffect(() => {
    dragRef.current = drag;
  }, [drag]);

  useEffect(() => {
    if (aiOpen) setAiInitialized(true);
  }, [aiOpen]);

  useEffect(() => {
    onDirtyChange?.(dirty);
  }, [dirty, onDirtyChange]);

  const clearFlowDeleteToast = useCallback(() => {
    if (!flowDeleteToastActiveRef.current) return;
    flowDeleteToastActiveRef.current = false;
    dismissUndoToast();
  }, [dismissUndoToast]);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
      clearFlowDeleteToast();
      onDirtyChange?.(false);
    };
  }, [clearFlowDeleteToast, onDirtyChange]);

  useEffect(() => {
    if (activeFlowId && !flows.some((f) => f.id === activeFlowId)) {
      setActiveFlowId(flows[0]?.id ?? null);
    }
  }, [activeFlowId, flows]);

  const mutateDraft = useCallback(
    (updater: (prev: AutomationInput) => AutomationInput, options?: PushDraftHistoryOptions) => {
      clearFlowDeleteToast();
      setHistory((prev) => pushDraftHistory(prev, updater(prev.present), options));
      setSaveError(null);
    },
    [clearFlowDeleteToast],
  );

  const commitHistoryBoundary = useCallback(() => {
    setHistory((prev) => commitDraftHistoryBoundary(prev));
  }, []);

  const handleUndo = useCallback(() => {
    clearFlowDeleteToast();
    setHistory((prev) => undoDraftHistory(prev));
    setSaveError(null);
  }, [clearFlowDeleteToast]);

  const handleRedo = useCallback(() => {
    clearFlowDeleteToast();
    setHistory((prev) => redoDraftHistory(prev));
    setSaveError(null);
  }, [clearFlowDeleteToast]);

  const mutateFlows = useCallback(
    (
      updater: (currentFlows: AutomationFlow[]) => AutomationFlow[],
      options?: PushDraftHistoryOptions,
    ) => {
      mutateDraft((prev) => {
        const nextFlows = updater(normalizeFlows(prev.definition));
        return {
          ...prev,
          definition: syncDefinitionWithFlows(prev.definition, nextFlows),
        };
      }, options);
    },
    [mutateDraft],
  );

  const screenToCanvas = useCallback((clientX: number, clientY: number) => {
    const rect = viewportRef.current?.getBoundingClientRect();
    if (!rect) return { x: 40, y: 40 };
    return {
      x: Math.round((clientX - rect.left - panRef.current.x) / zoomRef.current),
      y: Math.round((clientY - rect.top - panRef.current.y) / zoomRef.current),
    };
  }, []);

  const isOverFloatingChrome = useCallback((clientX: number, clientY: number) => {
    const libRect = libraryRef.current?.getBoundingClientRect();
    if (
      libRect
      && clientX >= libRect.left
      && clientX <= libRect.right
      && clientY >= libRect.top
      && clientY <= libRect.bottom
    ) {
      return true;
    }
    const hitEl = document.elementFromPoint(clientX, clientY) as HTMLElement | null;
    return Boolean(hitEl?.closest("[data-automation-chrome]"));
  }, []);

  const isInsideViewport = useCallback(
    (clientX: number, clientY: number) => {
      if (isOverFloatingChrome(clientX, clientY)) return false;
      const rect = viewportRef.current?.getBoundingClientRect();
      if (!rect) return false;
      return (
        clientX >= rect.left
        && clientX <= rect.right
        && clientY >= rect.top
        && clientY <= rect.bottom
      );
    },
    [isOverFloatingChrome],
  );

  const cancelCanvasSettle = useCallback(() => {
    if (settleTimerRef.current !== null) {
      window.clearTimeout(settleTimerRef.current);
      settleTimerRef.current = null;
    }
    setIsSettling(false);
  }, []);

  const triggerCanvasSettle = useCallback((durationMs = 360) => {
    if (settleTimerRef.current !== null) {
      window.clearTimeout(settleTimerRef.current);
    }
    setIsSettling(true);
    settleTimerRef.current = window.setTimeout(() => {
      settleTimerRef.current = null;
      setIsSettling(false);
    }, durationMs);
  }, []);

  useEffect(() => () => {
    if (settleTimerRef.current !== null) {
      window.clearTimeout(settleTimerRef.current);
    }
  }, []);

  // Wheel pan & Ctrl/Cmd/pinch zoom around pointer
  useEffect(() => {
    const el = viewportRef.current;
    if (!el) return;
    const onWheel = (event: WheelEvent) => {
      if ((event.target as HTMLElement | null)?.closest(".dropdown-menu, [role='listbox']")) {
        return;
      }
      event.preventDefault();
      cancelCanvasSettle();
      if (event.ctrlKey || event.metaKey) {
        const rect = el.getBoundingClientRect();
        const cursorX = event.clientX - rect.left;
        const cursorY = event.clientY - rect.top;
        const prevZoom = zoomRef.current;
        const nextZoom = clampZoom(prevZoom * (1 - event.deltaY * 0.0025));
        if (nextZoom === prevZoom) return;
        const ratio = nextZoom / prevZoom;
        setPan((prev) => ({
          x: Math.round(cursorX - (cursorX - prev.x) * ratio),
          y: Math.round(cursorY - (cursorY - prev.y) * ratio),
        }));
        setZoom(nextZoom);
      } else {
        setPan((prev) => ({
          x: Math.round(prev.x - event.deltaX),
          y: Math.round(prev.y - event.deltaY),
        }));
      }
    };
    el.addEventListener("wheel", onWheel, { passive: false });
    return () => el.removeEventListener("wheel", onWheel);
  }, [cancelCanvasSettle]);

  // Canvas background panning
  useEffect(() => {
    if (!isPanning) return;
    const onMove = (event: PointerEvent) => {
      const session = panSessionRef.current;
      if (!session) return;
      setPan({
        x: Math.round(session.originX + (event.clientX - session.startX)),
        y: Math.round(session.originY + (event.clientY - session.startY)),
      });
    };
    const onUp = () => {
      panSessionRef.current = null;
      setIsPanning(false);
    };
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
    window.addEventListener("pointercancel", onUp);
    return () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
      window.removeEventListener("pointercancel", onUp);
    };
  }, [isPanning]);

  // Freeform flow dragging by its Hat block
  useEffect(() => {
    if (!movingFlowId) return;
    const onMove = (event: PointerEvent) => {
      const session = flowMoveRef.current;
      if (!session) return;
      const dx = (event.clientX - session.startX) / zoomRef.current;
      const dy = (event.clientY - session.startY) / zoomRef.current;
      if (!session.moved && Math.hypot(dx, dy) < 3) return;
      session.moved = true;
      const nextX = Math.round(session.originX + dx);
      const nextY = Math.round(session.originY + dy);
      mutateFlows(
        (current) =>
          current.map((flow) =>
            flow.id === session.flowId ? { ...flow, x: nextX, y: nextY } : flow,
          ),
        {
          coalesceKey: `flow:move:${session.flowId}`,
          coalesceWindowMs: Number.POSITIVE_INFINITY,
        },
      );
    };
    const onUp = () => {
      if (flowMoveRef.current?.moved) {
        commitHistoryBoundary();
      }
      flowMoveRef.current = null;
      setMovingFlowId(null);
    };
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
    window.addEventListener("pointercancel", onUp);
    return () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
      window.removeEventListener("pointercancel", onUp);
    };
  }, [commitHistoryBoundary, movingFlowId, mutateFlows]);

  const startCanvasPan = (event: ReactPointerEvent<HTMLDivElement>) => {
    if (event.button !== 0 && event.button !== 1) return;
    const target = event.target as HTMLElement | null;
    if (target?.closest(".automation-flow-stack, .automation-canvas-hud")) return;
    event.preventDefault();
    cancelCanvasSettle();
    panSessionRef.current = {
      startX: event.clientX,
      startY: event.clientY,
      originX: panRef.current.x,
      originY: panRef.current.y,
    };
    setIsPanning(true);
  };

  const startFlowMove = (flow: AutomationFlow, event: ReactPointerEvent<HTMLDivElement>) => {
    if (event.button !== 0) return;
    const target = event.target as HTMLElement | null;
    if (target?.closest("button, input, [role='listbox'], .dropdown-field")) return;
    event.preventDefault();
    cancelCanvasSettle();
    setActiveFlowId(flow.id);
    flowMoveRef.current = {
      flowId: flow.id,
      startX: event.clientX,
      startY: event.clientY,
      originX: flow.x,
      originY: flow.y,
      moved: false,
    };
    setMovingFlowId(flow.id);
  };

  const scheduleRemoveFlow = useCallback(
    (flowId: string) => {
      setRemovingFlowIds((prev) => (prev.includes(flowId) ? prev : [...prev, flowId]));
      window.setTimeout(() => {
        if (!mountedRef.current) return;
        mutateFlows((current) => current.filter((f) => f.id !== flowId));
        setRemovingFlowIds((prev) => prev.filter((id) => id !== flowId));
        flowDeleteToastActiveRef.current = true;
        showUndoToast({
          message: t("automation.toast.flowDeleted"),
          onUndo: () => {
            flowDeleteToastActiveRef.current = false;
            handleUndo();
          },
        });
      }, 140);
    },
    [handleUndo, mutateFlows, showUndoToast, t],
  );

  const requestRemoveFlow = useCallback(
    (flow: AutomationFlow) => {
      scheduleRemoveFlow(flow.id);
    },
    [scheduleRemoveFlow],
  );

  const handleRequestBack = useCallback(() => {
    if (saving) return;
    if (dirty) {
      confirmAction.confirm({
        mode: "dialog",
        title: t("common.discardChanges"),
        message: t("common.confirmDiscardChanges"),
        confirmLabel: t("common.discardChanges"),
        onConfirm: () => {
          onBack();
        },
      });
      return;
    }
    onBack();
  }, [confirmAction, dirty, onBack, saving, t]);

  const handleAddFlow = useCallback(
    (
      triggerType: TriggerType = "condition.matched",
      pos?: { x: number; y: number },
      initialBlocks: AutomationBlock[] = [],
      triggerConditions: Condition[] = [],
    ) => {
      mutateFlows((current) => {
        const coords = pos ?? nextFlowPosition(current);
        const created = createFlow(triggerType, coords.x, coords.y, initialBlocks, triggerConditions);
        setActiveFlowId(created.id);
        if (triggerType === "condition.matched" || triggerConditions.length > 0) {
          setActiveConditionTargetId(triggerConditionContainerId(created.id));
        }
        return [...current, created];
      });
    },
    [mutateFlows],
  );

  const handleAutoArrange = useCallback(() => {
    triggerCanvasSettle(380);
    mutateFlows((current) => autoArrangeFlows(current));
    setPan(DEFAULT_CANVAS_PAN);
    setZoom(1);
  }, [mutateFlows, triggerCanvasSettle]);

  const handleStepZoom = useCallback(
    (delta: number) => {
      triggerCanvasSettle(240);
      setZoom((z) => clampZoom(z + delta));
    },
    [triggerCanvasSettle],
  );

  const handleResetView = useCallback(() => {
    triggerCanvasSettle(320);
    setPan(DEFAULT_CANVAS_PAN);
    setZoom(1);
  }, [triggerCanvasSettle]);

  const handleSave = useCallback(async () => {
    try {
      setSaving(true);
      setSaveError(null);
      await onSave(rule.id, draft);
      setSavedSnapshot(JSON.stringify(draft));
    } catch (reason) {
      setSaveError(reason instanceof Error ? reason.message : String(reason));
    } finally {
      setSaving(false);
    }
  }, [draft, onSave, rule.id]);

  // Dynamically detect real horizontal overlap with the centered bottom dock
  // so floating canvas HUD and right sidebars never collide at any window width,
  // locale length, font size, or dock button count.
  useLayoutEffect(() => {
    const viewport = viewportRef.current;
    const hud = hudRef.current;
    if (!viewport || !hud) return;

    const DOCK_GAP_ENTER = 16;
    const DOCK_GAP_EXIT = 24;

    const measure = () => {
      const dock = document.querySelector<HTMLElement>(".bottom-dock");
      if (!dock) {
        setHudAboveDock(false);
        setRightClearsDock(false);
        return;
      }
      const dockRect = dock.getBoundingClientRect();
      if (dockRect.width <= 0 || dockRect.height <= 0) {
        setHudAboveDock(false);
        setRightClearsDock(false);
        return;
      }

      const hudRect = hud.getBoundingClientRect();
      setHudAboveDock((prev) => {
        const gap = prev ? DOCK_GAP_EXIT : DOCK_GAP_ENTER;
        return hudRect.right + gap > dockRect.left;
      });

      const viewportRect = viewport.getBoundingClientRect();
      const rightPanelWidth = aiPresence.mounted
        ? 340
        : historyPresence.mounted
          ? 312
          : libraryOpen
            ? 288
            : 0;
      if (rightPanelWidth <= 0) {
        setRightClearsDock(false);
      } else {
        const rightPanelLeft =
          viewportRect.right - 16 - Math.min(rightPanelWidth, Math.max(0, viewportRect.width - 32));
        setRightClearsDock((prev) => {
          const gap = prev ? DOCK_GAP_EXIT : DOCK_GAP_ENTER;
          return dockRect.right + gap > rightPanelLeft;
        });
      }
    };

    measure();

    const ro = typeof ResizeObserver !== "undefined" ? new ResizeObserver(measure) : null;
    ro?.observe(viewport);
    ro?.observe(hud);
    const dock = document.querySelector<HTMLElement>(".bottom-dock");
    if (dock) ro?.observe(dock);

    window.addEventListener("resize", measure);
    let cancelled = false;
    void document.fonts?.ready.then(() => {
      if (!cancelled) measure();
    });

    return () => {
      cancelled = true;
      ro?.disconnect();
      window.removeEventListener("resize", measure);
    };
  }, [aiPresence.mounted, flows.length, historyPresence.mounted, libraryOpen]);

  // Keyboard shortcuts: Cmd/Ctrl+S saves, Cmd/Ctrl+Z & Cmd/Ctrl+Shift+Z (or Ctrl+Y on Win/Linux) undo/redo, Escape dismisses open overlays.
  useEffect(() => {
    const isMac = typeof navigator !== "undefined"
      && /mac/i.test(navigator.platform || navigator.userAgent);
    const onKeyDown = (event: KeyboardEvent) => {
      if (isImeComposingEvent(event) || confirmAction.open) return;
      const mod = event.metaKey || event.ctrlKey;
      const key = event.key.toLowerCase();
      if (mod && key === "s") {
        event.preventDefault();
        if (dirty && !saving) void handleSave();
      } else if (!isEditableKeyboardTarget(event.target) && !event.altKey && mod && key === "z") {
        event.preventDefault();
        if (event.shiftKey) handleRedo();
        else handleUndo();
      } else if (
        !isMac
        && !isEditableKeyboardTarget(event.target)
        && !event.altKey
        && event.ctrlKey
        && !event.metaKey
        && !event.shiftKey
        && key === "y"
      ) {
        event.preventDefault();
        handleRedo();
      } else if (event.key === "Escape") {
        if (appearanceOpen) setAppearanceOpen(false);
        else if (openHatSettingsId) setOpenHatSettingsId(null);
        else if (aiOpen) setAiOpen(false);
        else if (historyOpen) setHistoryOpen(false);
        else if (simOpen) setSimOpen(false);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [
    aiOpen,
    appearanceOpen,
    confirmAction.open,
    dirty,
    handleRedo,
    handleSave,
    handleUndo,
    historyOpen,
    openHatSettingsId,
    saving,
    simOpen,
  ]);

  const handleSimulate = useCallback(async () => {
    try {
      setSimRunning(true);
      setSaveError(null);
      const memberNames = simMemberNames
        .split(/[,，]/)
        .map((s) => s.trim())
        .filter(Boolean);
      const record = await onTest(rule.id, {
        trigger_type: simTrigger === "all" ? undefined : (simTrigger as TriggerType),
        all_flows: simTrigger === "all",
        world_name: simWorld,
        world_region: simRegion || undefined,
        instance_access: simAccess || undefined,
        member_names: memberNames,
        muted: simMuted,
        member_count: simMembers,
        draft,
      });
      setSimResult(record);
    } catch (reason) {
      setSaveError(reason instanceof Error ? reason.message : String(reason));
    } finally {
      setSimRunning(false);
    }
  }, [draft, onTest, rule.id, simAccess, simMemberNames, simMembers, simMuted, simRegion, simTrigger, simWorld]);

  const handleRunLive = useCallback(async () => {
    try {
      setSaving(true);
      setSaveError(null);
      if (dirty) {
        await onSave(rule.id, draft);
        setSavedSnapshot(JSON.stringify(draft));
      }
      const record = await onRunNow(rule.id);
      setSimResult(record);
    } catch (reason) {
      setSaveError(reason instanceof Error ? reason.message : String(reason));
    } finally {
      setSaving(false);
    }
  }, [dirty, draft, onRunNow, onSave, rule.id]);

  const refreshHistory = useCallback(async () => {
    const requestId = ++runsRequestIdRef.current;
    try {
      setRunsLoading(true);
      setRunsError(null);
      const list = await onLoadRuns(rule.id);
      if (!mountedRef.current || runsRequestIdRef.current !== requestId) return;
      setRuns(list);
    } catch (reason) {
      if (!mountedRef.current || runsRequestIdRef.current !== requestId) return;
      setRunsError(reason instanceof Error ? reason.message : String(reason));
    } finally {
      if (mountedRef.current && runsRequestIdRef.current === requestId) {
        setRunsLoading(false);
      }
    }
  }, [onLoadRuns, rule.id]);

  const openHistory = useCallback(async () => {
    const nextOpen = !historyOpen;
    if (nextOpen) setAiOpen(false);
    setHistoryOpen(nextOpen);
    if (nextOpen) {
      await refreshHistory();
    }
  }, [historyOpen, refreshHistory]);

  const toggleAiChat = useCallback(() => {
    setAiOpen((prev) => {
      const next = !prev;
      if (next) setHistoryOpen(false);
      return next;
    });
  }, []);

  const handleApplyAiDraft = useCallback(
    (nextDraft: AutomationInput) => {
      triggerCanvasSettle(340);
      const nextFlows = normalizeFlows(nextDraft.definition);
      mutateDraft(() => ({
        ...nextDraft,
        definition: syncDefinitionWithFlows(nextDraft.definition, nextFlows),
      }));
      setActiveFlowId(nextFlows[0]?.id ?? null);
      setActiveConditionTargetId(findDefaultConditionTargetInFlows(nextFlows));
    },
    [mutateDraft, triggerCanvasSettle],
  );

  useEffect(() => {
    if (!drag) return;
    const onMove = (event: PointerEvent) => {
      const current = dragRef.current;
      if (!current) return;
      const dx = event.clientX - current.startX;
      const dy = event.clientY - current.startY;
      const active = current.active || Math.hypot(dx, dy) > 5;
      setDrag({ ...current, x: event.clientX, y: event.clientY, active });
      if (!active) return;

      const overChrome = isOverFloatingChrome(event.clientX, event.clientY);
      if (overChrome) {
        setEventDropFlowId(null);
        setConditionDropTarget(null);
        setDropTarget(null);
        setCanvasDropHover(false);
        return;
      }

      const overCanvas = isInsideViewport(event.clientX, event.clientY);

      if (current.kind === "library_trigger") {
        setConditionDropTarget(null);
        setDropTarget(null);
        const headerFlowId = hitTestFlowHeader(event.clientX, event.clientY);
        setEventDropFlowId(headerFlowId);
        setCanvasDropHover(!headerFlowId && overCanvas);
      } else if (current.kind === "library_condition" || current.kind === "existing_condition") {
        setEventDropFlowId(null);
        const hit = hitTestConditionDrop(
          event.clientX,
          event.clientY,
          current.kind === "library_condition",
        );
        if (hit?.kind === "condition") {
          setConditionDropTarget({ blockId: hit.blockId, index: hit.index });
          setDropTarget(null);
          setCanvasDropHover(false);
        } else if (hit?.kind === "block") {
          setDropTarget(hit.target);
          setConditionDropTarget(null);
          setCanvasDropHover(false);
        } else {
          setConditionDropTarget(null);
          setDropTarget(null);
          setCanvasDropHover(current.kind === "library_condition" && overCanvas);
        }
      } else {
        setEventDropFlowId(null);
        setConditionDropTarget(null);
        const hit = hitTestBlockDrop(
          event.clientX,
          event.clientY,
          current.kind === "existing_block" ? current.blockId : undefined,
        );
        setDropTarget(hit);
        setCanvasDropHover(current.kind === "library_block" && !hit && overCanvas);
      }
    };
    const onUp = (event: PointerEvent) => {
      const current = dragRef.current;
      const target = dropTargetRef.current;
      const condTarget = conditionDropTargetRef.current;
      const headerFlowId = eventDropFlowIdRef.current;
      const overChrome = isOverFloatingChrome(event.clientX, event.clientY);
      const overCanvas = !overChrome && isInsideViewport(event.clientX, event.clientY);

      if (current?.active) {
        suppressLibraryClickRef.current = true;
        window.setTimeout(() => {
          suppressLibraryClickRef.current = false;
        }, 0);
        if (!overChrome) {
          if (current.kind === "library_trigger") {
            if (headerFlowId) {
              setActiveFlowId(headerFlowId);
              mutateFlows((currentFlows) =>
                currentFlows.map((f) =>
                  f.id === headerFlowId
                    ? { ...f, trigger: { ...f.trigger, type: current.triggerType } }
                    : f,
                ),
              );
            } else if (overCanvas) {
              const pos = screenToCanvas(event.clientX, event.clientY);
              handleAddFlow(current.triggerType, { x: pos.x - 120, y: pos.y - 24 });
            }
          } else if (current.kind === "library_block") {
            const created = createDefaultBlock(current.blockType, defaultPresetId, defaultGlossaryId);
            if (created.type === "if_else") setActiveConditionTargetId(created.id);
            if (target) {
              mutateFlows((currentFlows) => insertBlockInFlows(currentFlows, target, created));
            } else if (overCanvas) {
              const pos = screenToCanvas(event.clientX, event.clientY);
              handleAddFlow("condition.matched", { x: pos.x - 160, y: pos.y - 24 }, [created]);
            }
          } else if (current.kind === "existing_block" && target) {
            const movingId = current.blockId;
            mutateFlows((currentFlows) => moveBlockInFlows(currentFlows, movingId, target));
          } else if (current.kind === "library_condition") {
            const createdCond = createConditionForField(current.field, defaultPresetId);
            if (condTarget) {
              setActiveConditionTargetId(condTarget.blockId);
              mutateFlows((currentFlows) =>
                insertConditionInFlows(currentFlows, condTarget.blockId, condTarget.index, createdCond),
              );
            } else if (target) {
              const wrapped = wrapConditionInIfBlock(createdCond);
              setActiveConditionTargetId(wrapped.id);
              mutateFlows((currentFlows) => insertBlockInFlows(currentFlows, target, wrapped));
            } else if (overCanvas) {
              const pos = screenToCanvas(event.clientX, event.clientY);
              handleAddFlow("condition.matched", { x: pos.x - 160, y: pos.y - 24 }, [], [createdCond]);
            }
          } else if (current.kind === "existing_condition" && condTarget) {
            setActiveConditionTargetId(condTarget.blockId);
            mutateFlows((currentFlows) =>
              moveConditionInFlows(
                currentFlows,
                current.sourceBlockId,
                current.sourceIndex,
                condTarget.blockId,
                condTarget.index,
              ),
            );
          }
        }
      }
      setDrag(null);
      setDropTarget(null);
      setConditionDropTarget(null);
      setEventDropFlowId(null);
      setCanvasDropHover(false);
    };
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
    window.addEventListener("pointercancel", onUp);
    return () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
      window.removeEventListener("pointercancel", onUp);
    };
  }, [defaultGlossaryId, defaultPresetId, drag !== null, handleAddFlow, isInsideViewport, isOverFloatingChrome, mutateFlows, screenToCanvas]);

  const startLibraryTriggerDrag = (triggerType: TriggerType, event: ReactPointerEvent) => {
    if (event.button !== 0) return;
    setDrag({
      kind: "library_trigger",
      triggerType,
      label: t(`automation.triggers.${triggerType}`),
      startX: event.clientX,
      startY: event.clientY,
      x: event.clientX,
      y: event.clientY,
      active: false,
    });
  };

  const startLibraryDrag = (item: LibraryItem, event: ReactPointerEvent) => {
    if (event.button !== 0) return;
    setDrag({
      kind: "library_block",
      blockType: item.type,
      label: t(`automation.blocks.${item.type}.title`),
      startX: event.clientX,
      startY: event.clientY,
      x: event.clientX,
      y: event.clientY,
      active: false,
    });
  };

  const startExistingDrag = (block: AutomationBlock, event: ReactPointerEvent) => {
    if (event.button !== 0) return;
    event.preventDefault();
    setDrag({
      kind: "existing_block",
      blockType: block.type,
      blockId: block.id,
      label: t(`automation.blocks.${block.type}.title`),
      startX: event.clientX,
      startY: event.clientY,
      x: event.clientX,
      y: event.clientY,
      active: false,
    });
  };

  const startLibraryConditionDrag = (meta: ConditionFieldMeta, event: ReactPointerEvent) => {
    if (event.button !== 0) return;
    setDrag({
      kind: "library_condition",
      field: meta.field,
      label: t(`automation.fields.${meta.field}`),
      startX: event.clientX,
      startY: event.clientY,
      x: event.clientX,
      y: event.clientY,
      active: false,
    });
  };

  const startExistingConditionDrag = (
    blockId: string,
    index: number,
    cond: Condition,
    event: ReactPointerEvent,
  ) => {
    if (event.button !== 0) return;
    event.preventDefault();
    setDrag({
      kind: "existing_condition",
      field: cond.field,
      sourceBlockId: blockId,
      sourceIndex: index,
      label: t(`automation.fields.${cond.field}`),
      startX: event.clientX,
      startY: event.clientY,
      x: event.clientX,
      y: event.clientY,
      active: false,
    });
  };

  const quickAddActionBlock = useCallback(
    (blockType: AutomationBlockType) => {
      const created = createDefaultBlock(blockType, defaultPresetId, defaultGlossaryId);
      if (created.type === "if_else") setActiveConditionTargetId(created.id);
      mutateFlows((currentFlows) => {
        const targetFlow =
          currentFlows.find((f) => f.id === activeFlowId) ?? currentFlows[0];
        if (!targetFlow) {
          const fresh = createFlow("vrchat.world_entered", 40, 40, [created]);
          setActiveFlowId(fresh.id);
          return [fresh];
        }
        return currentFlows.map((f) =>
          f.id === targetFlow.id ? { ...f, blocks: [...f.blocks, created] } : f,
        );
      });
    },
    [activeFlowId, defaultGlossaryId, defaultPresetId, mutateFlows],
  );

  const quickAddConditionBlock = useCallback(
    (field: ConditionField) => {
      const created = createConditionForField(field, defaultPresetId);
      mutateFlows((currentFlows) => {
        if (activeConditionTargetId?.startsWith(TRIGGER_CONDITION_PREFIX)) {
          const targetFlowId = activeConditionTargetId.slice(TRIGGER_CONDITION_PREFIX.length);
          const flow = currentFlows.find((f) => f.id === targetFlowId);
          if (flow) {
            return insertConditionInFlows(
              currentFlows,
              activeConditionTargetId,
              flow.trigger.conditions?.length ?? 0,
              created,
            );
          }
        } else if (activeConditionTargetId) {
          const preferred = findBlockInFlows(currentFlows, activeConditionTargetId);
          if (preferred && preferred.type === "if_else") {
            return insertConditionInFlows(currentFlows, preferred.id, preferred.conditions.length, created);
          }
        }

        const fallbackTarget = findDefaultConditionTargetInFlows(currentFlows, activeFlowId);
        if (fallbackTarget) {
          setActiveConditionTargetId(fallbackTarget);
          if (fallbackTarget.startsWith(TRIGGER_CONDITION_PREFIX)) {
            const fid = fallbackTarget.slice(TRIGGER_CONDITION_PREFIX.length);
            const flow = currentFlows.find((f) => f.id === fid);
            return insertConditionInFlows(
              currentFlows,
              fallbackTarget,
              flow?.trigger.conditions?.length ?? 0,
              created,
            );
          }
          const found = findBlockInFlows(currentFlows, fallbackTarget);
          if (found && found.type === "if_else") {
            return insertConditionInFlows(currentFlows, found.id, found.conditions.length, created);
          }
        }

        const fresh = createFlow("condition.matched", 40, 40, [], [created]);
        setActiveFlowId(fresh.id);
        setActiveConditionTargetId(triggerConditionContainerId(fresh.id));
        return [...currentFlows, fresh];
      });
    },
    [activeConditionTargetId, activeFlowId, defaultPresetId, mutateFlows],
  );

  const quickAddEventBlock = useCallback(
    (triggerType: TriggerType) => {
      mutateFlows((currentFlows) => {
        const active = activeFlowId ? currentFlows.find((f) => f.id === activeFlowId) : undefined;
        if (active && active.trigger.type === "condition.matched") {
          return currentFlows.map((f) =>
            f.id === active.id ? { ...f, trigger: { ...f.trigger, type: triggerType } } : f,
          );
        }
        const coords = nextFlowPosition(currentFlows);
        const created = createFlow(triggerType, coords.x, coords.y);
        setActiveFlowId(created.id);
        return [...currentFlows, created];
      });
    },
    [activeFlowId, mutateFlows],
  );

  const switchLibraryTab = useCallback(
    (next: "actions" | "conditions", animate = true) => {
      if (next === libraryTab) return;
      setLibraryTabSlide(animate ? (next === "conditions" ? "from-right" : "from-left") : "none");
      setLibraryTab(next);
      libraryScrollRef.current?.scrollTo({ top: 0 });
    },
    [libraryTab],
  );

  const openConditionPickerForBlock = useCallback(
    (blockId: string) => {
      setActiveConditionTargetId(blockId);
      switchLibraryTab("conditions", libraryOpen);
      setLibraryOpen(true);
    },
    [libraryOpen, switchLibraryTab],
  );

  const triggerOptions = useMemo<DropdownOption[]>(
    () =>
      TRIGGER_TYPES.map((triggerType) => ({
        value: triggerType,
        label: t(`automation.triggers.${triggerType}`),
      })),
    [t],
  );

  const simTriggerOptions = useMemo<DropdownOption[]>(
    () => [
      { value: "all", label: t("automation.simulator.allFlows") },
      ...triggerOptions,
    ],
    [t, triggerOptions],
  );

  const simRegionOptions = useMemo<DropdownOption[]>(
    () => [
      { value: "", label: t("automation.simulator.anyValue") },
      ...WORLD_REGION_VALUES.map((val) => ({
        value: val,
        label: t(`automation.fieldValues.world_region.${val}`),
      })),
    ],
    [t],
  );

  const simAccessOptions = useMemo<DropdownOption[]>(
    () => [
      { value: "", label: t("automation.simulator.anyValue") },
      ...INSTANCE_ACCESS_VALUES.map((val) => ({
        value: val,
        label: t(`automation.fieldValues.instance_access.${val}`),
      })),
    ],
    [t],
  );

  const traceByBlockId = useMemo(() => {
    const map = new Map<string, BlockTrace>();
    for (const item of simResult?.trace ?? []) {
      map.set(item.block_id, item);
    }
    return map;
  }, [simResult]);

  const isDraggingCondition = Boolean(
    drag?.active && (drag.kind === "library_condition" || drag.kind === "existing_condition"),
  );
  const isDraggingBlock = Boolean(
    drag?.active && (drag.kind === "library_block" || drag.kind === "existing_block"),
  );
  const conditionDragOrigin = drag?.active && drag.kind === "existing_condition"
    ? { blockId: drag.sourceBlockId, index: drag.sourceIndex }
    : null;
  const draggedBlockId = drag?.active && drag.kind === "existing_block" ? drag.blockId : undefined;

  return (
    <div
      className={[
        "automation-editor-shell",
        "automation-view-enter",
        drag?.active ? "is-dragging" : "",
        libraryOpen ? "" : "is-library-collapsed",
        historyOpen ? "is-history-open" : "",
        aiOpen ? "is-ai-open" : "",
      ].filter(Boolean).join(" ")}
    >
      <header className="automation-editor-header">
        <div className="automation-editor-header-left" data-automation-chrome="true">
          <button
            type="button"
            className="secondary-button automation-icon-button"
            aria-label={t("automation.actions.back")}
            onClick={handleRequestBack}
          >
            <ArrowLeft size={16} aria-hidden="true" />
          </button>

          <div className="automation-appearance-anchor" ref={appearanceRef}>
            <button
              type="button"
              className={`automation-badge automation-badge-button automation-accent-${draft.color}`}
              aria-label={t("automation.editor.appearance")}
              aria-expanded={appearanceOpen}
              onClick={() => setAppearanceOpen((open) => !open)}
            >
              {renderAutomationIcon(draft.icon, 16)}
            </button>
            {appearancePresence.mounted && (
              <div className={`automation-appearance-popover ${appearancePresence.closing ? "closing" : ""}`}>
                <div className="automation-appearance-row">
                  {COLORS.map((color) => (
                    <button
                      key={color}
                      type="button"
                      className={`automation-color-dot automation-accent-${color} ${draft.color === color ? "selected" : ""}`}
                      aria-label={color}
                      onClick={() => mutateDraft((prev) => ({ ...prev, color }))}
                    />
                  ))}
                </div>
                <div className="automation-appearance-row">
                  {ICONS.map((icon) => (
                    <button
                      key={icon}
                      type="button"
                      className={`automation-icon-choice ${draft.icon === icon ? "selected" : ""}`}
                      aria-label={t(`automation.icons.${icon}`)}
                      onClick={() => mutateDraft((prev) => ({ ...prev, icon }))}
                    >
                      {renderAutomationIcon(icon, 15)}
                    </button>
                  ))}
                </div>
              </div>
            )}
          </div>

          <div className="automation-title-wrap">
            <div
              className="automation-title-sizer"
              data-value={draft.name || t("automation.editor.namePlaceholder")}
            >
              <input
                type="text"
                className="automation-title-input"
                value={draft.name}
                title={draft.name || undefined}
                maxLength={80}
                aria-label={t("automation.editor.namePlaceholder")}
                placeholder={t("automation.editor.namePlaceholder")}
                onChange={(e) =>
                  mutateDraft((prev) => ({ ...prev, name: e.target.value }), {
                    coalesceKey: "draft:name",
                  })
                }
                onBlur={commitHistoryBoundary}
              />
            </div>
            {dirty && (
              <span
                className="automation-dirty-dot"
                data-tooltip={t("common.save")}
                aria-hidden="true"
              />
            )}
          </div>

          <div className="automation-card-toggle">
            <PreferenceToggle
              title={t("automation.editor.enabled")}
              hideLabel
              checked={draft.enabled}
              disabled={false}
              onChange={(checked) => mutateDraft((prev) => ({ ...prev, enabled: checked }))}
            />
          </div>
        </div>

        <div className="automation-editor-header-actions" data-automation-chrome="true">
          <button
            type="button"
            className={`secondary-button automation-compact-button ${aiOpen ? "is-active" : ""}`}
            onClick={toggleAiChat}
          >
            <Bot size={14} aria-hidden="true" />
            <span>{t("automation.ai.button")}</span>
          </button>

          <button
            type="button"
            className={`secondary-button automation-compact-button ${simOpen ? "is-active" : ""}`}
            onClick={() => setSimOpen((open) => !open)}
          >
            <FlaskConical size={14} aria-hidden="true" />
            <span>{t("automation.actions.simulate")}</span>
          </button>

          <button
            type="button"
            className="secondary-button automation-compact-button"
            disabled={saving}
            onClick={() => void handleRunLive()}
          >
            <Play size={14} aria-hidden="true" />
            <span>{t("automation.actions.runNow")}</span>
          </button>

          <button
            type="button"
            className={`secondary-button automation-icon-button ${draft.definition.notify_on_success ? "is-active" : ""}`}
            data-tooltip={t(
              draft.definition.notify_on_success
                ? "automation.editor.notifyOnSuccessEnabled"
                : "automation.editor.notifyOnSuccessDisabled",
            )}
            aria-label={t(
              draft.definition.notify_on_success
                ? "automation.editor.notifyOnSuccessEnabled"
                : "automation.editor.notifyOnSuccessDisabled",
            )}
            aria-pressed={Boolean(draft.definition.notify_on_success)}
            onClick={() =>
              mutateDraft((prev) => ({
                ...prev,
                definition: {
                  ...prev.definition,
                  notify_on_success: !prev.definition.notify_on_success,
                },
              }))
            }
          >
            {draft.definition.notify_on_success ? (
              <BellRing size={15} aria-hidden="true" />
            ) : (
              <Bell size={15} aria-hidden="true" />
            )}
          </button>

          {vrOverlayEnabled && onToggleWristMenu && (() => {
            const disabled = wristMenuBusy || (pinnedToWristMenu ? !canUnpinWristMenu : wristMenuFull);
            const tooltip = pinnedToWristMenu
              ? t("automation.vrMenu.removeTooltip")
              : wristMenuFull
                ? t("automation.vrMenu.fullTooltip", { max: 10 })
                : t("automation.vrMenu.addTooltip");
            return (
              <button
                type="button"
                className={`secondary-button automation-icon-button ${pinnedToWristMenu ? "is-active" : ""}`}
                disabled={disabled}
                data-tooltip={tooltip}
                aria-label={tooltip}
                aria-pressed={pinnedToWristMenu}
                onClick={onToggleWristMenu}
              >
                <Hand size={15} aria-hidden="true" />
              </button>
            );
          })()}

          <button
            type="button"
            className="secondary-button automation-icon-button"
            disabled={!canUndo}
            data-tooltip={t("automation.actions.undo")}
            aria-label={t("automation.actions.undo")}
            onClick={handleUndo}
          >
            <Undo2 size={15} aria-hidden="true" />
          </button>

          <button
            type="button"
            className="secondary-button automation-icon-button"
            disabled={!canRedo}
            data-tooltip={t("automation.actions.redo")}
            aria-label={t("automation.actions.redo")}
            onClick={handleRedo}
          >
            <Redo2 size={15} aria-hidden="true" />
          </button>

          <button
            type="button"
            className={`secondary-button automation-icon-button ${historyOpen ? "is-active" : ""}`}
            data-tooltip={t("automation.actions.history")}
            aria-label={t("automation.actions.history")}
            onClick={() => void openHistory()}
          >
            <History size={15} aria-hidden="true" />
          </button>

          <button
            type="button"
            className="primary-button automation-compact-button"
            disabled={saving || !dirty}
            onClick={() => void handleSave()}
          >
            <Save size={14} aria-hidden="true" />
            <span>{saving ? t("automation.editor.saving") : dirty ? t("common.save") : t("automation.editor.saved")}</span>
          </button>
        </div>
      </header>

      <div className="automation-floating-top-stack">
      {saveError && (
        <InlineAlert
          tone="error"
          compact
          className="automation-inline-alert"
          onClose={() => setSaveError(null)}
        >
          {saveError}
        </InlineAlert>
      )}

      <div className={`motion-reveal automation-sim-reveal ${simOpen ? "open" : ""}`} aria-hidden={!simOpen}>
        <div className="motion-reveal-clip">
          <section className="automation-sim-bar" data-automation-chrome="true" aria-label={t("automation.simulator.title")}>
            <div className="automation-sim-header">
              <div className="automation-sim-title">
                <span className="automation-sim-icon" aria-hidden="true">
                  <FlaskConical size={13} />
                </span>
                <strong>{t("automation.simulator.title")}</strong>
                {simResult && (
                  <span className={`automation-status-pill status-${simResult.status}`}>
                    <i className="automation-status-pill-dot" aria-hidden="true" />
                    {t(`automation.status.${simResult.status}`)}
                  </span>
                )}
              </div>
              <div className="automation-sim-actions">
                <button
                  type="button"
                  className={`automation-sim-btn ${simMoreOpen ? "is-active" : ""}`}
                  onClick={() => setSimMoreOpen((open) => !open)}
                >
                  <span>{t(simMoreOpen ? "automation.simulator.lessFields" : "automation.simulator.moreFields")}</span>
                </button>
                {simResult && (
                  <button
                    type="button"
                    className="automation-sim-btn"
                    onClick={() => setSimResult(null)}
                  >
                    {t("automation.simulator.clear")}
                  </button>
                )}
                <button
                  type="button"
                  className="automation-sim-btn is-primary"
                  disabled={simRunning}
                  onClick={() => void handleSimulate()}
                >
                  <Play size={12} aria-hidden="true" />
                  <span>{t("automation.simulator.run")}</span>
                </button>
                <button
                  type="button"
                  className="automation-sim-close"
                  data-tooltip={t("common.close")}
                  aria-label={t("common.close")}
                  onClick={() => setSimOpen(false)}
                >
                  <X size={14} aria-hidden="true" />
                </button>
              </div>
            </div>

            <div className="automation-sim-fields">
              <div className="automation-sim-field">
                <span>{t("automation.simulator.triggerScope")}</span>
                <div className="automation-dropdown-inline">
                  <DropdownField
                    label={t("automation.simulator.triggerScope")}
                    value={simTrigger}
                    options={simTriggerOptions}
                    compact
                    floating
                    floatingWidth={170}
                    onChange={setSimTrigger}
                  />
                </div>
              </div>
              <label className="automation-sim-field automation-sim-field-wide">
                <span>{t("automation.fields.world_name")}</span>
                <input
                  type="text"
                  className="automation-text-input"
                  value={simWorld}
                  placeholder="JP Tutorial 雑談"
                  onChange={(e) => setSimWorld(e.target.value)}
                />
              </label>
              <div className="automation-sim-field">
                <span>{t("automation.fields.world_region")}</span>
                <div className="automation-dropdown-inline">
                  <DropdownField
                    label={t("automation.fields.world_region")}
                    value={simRegion}
                    options={simRegionOptions}
                    compact
                    floating
                    floatingWidth={136}
                    onChange={setSimRegion}
                  />
                </div>
              </div>
              <div className="automation-sim-field">
                <span>{t("automation.fields.muted")}</span>
                <SegmentedToggleGroup className="automation-segmented-compact">
                  <button
                    type="button"
                    className={!simMuted ? "active" : ""}
                    onClick={() => setSimMuted(false)}
                  >
                    {t("automation.values.false")}
                  </button>
                  <button
                    type="button"
                    className={simMuted ? "active" : ""}
                    onClick={() => setSimMuted(true)}
                  >
                    {t("automation.values.true")}
                  </button>
                </SegmentedToggleGroup>
              </div>
            </div>

            <div className={`motion-reveal automation-sim-extra-reveal ${simMoreOpen ? "open" : ""}`} aria-hidden={!simMoreOpen}>
              <div className="motion-reveal-clip">
                <div className="automation-sim-extra">
                  <div className="automation-sim-field">
                    <span>{t("automation.fields.instance_access")}</span>
                    <div className="automation-dropdown-inline">
                      <DropdownField
                        label={t("automation.fields.instance_access")}
                        value={simAccess}
                        options={simAccessOptions}
                        compact
                        floating
                        floatingWidth={150}
                        onChange={setSimAccess}
                      />
                    </div>
                  </div>
                  <label className="automation-sim-field automation-sim-field-wide">
                    <span>{t("automation.fields.member_names")}</span>
                    <input
                      type="text"
                      className="automation-text-input"
                      value={simMemberNames}
                      placeholder="Sakura, Alex"
                      onChange={(e) => setSimMemberNames(e.target.value)}
                    />
                  </label>
                  <div className="automation-sim-field">
                    <span>{t("automation.fields.member_count")}</span>
                    <NumericStepperInput
                      label={t("automation.fields.member_count")}
                      value={simMembers}
                      min={0}
                      max={200}
                      step={1}
                      onChange={setSimMembers}
                    />
                  </div>
                </div>
              </div>
            </div>
          </section>
        </div>
      </div>
      </div>

      <div
        className={`automation-editor-split ${libraryOpen ? "" : "is-library-collapsed"}`}
        data-right-clears-dock={rightClearsDock ? "true" : undefined}
      >
        <div
          ref={viewportRef}
          className={[
            "automation-canvas-viewport",
            isPanning ? "is-panning" : "",
            isSettling ? "is-settling" : "",
            canvasDropHover ? "is-canvas-drop" : "",
          ].filter(Boolean).join(" ")}
          style={{
            backgroundPosition: `${pan.x}px ${pan.y}px`,
            backgroundSize: `${Math.round(22 * zoom)}px ${Math.round(22 * zoom)}px`,
          }}
          onPointerDown={startCanvasPan}
          onDoubleClick={(event) => {
            const target = event.target as HTMLElement | null;
            if (target?.closest(".automation-flow-stack, .automation-canvas-hud")) {
              return;
            }
            const pos = screenToCanvas(event.clientX, event.clientY);
            handleAddFlow("condition.matched", { x: pos.x - 180, y: pos.y - 24 });
          }}
        >
          {flows.length === 0 && (
            <div className="automation-canvas-empty-state">
              <Workflow size={22} aria-hidden="true" />
              <p>{t("automation.canvas.emptyHint")}</p>
            </div>
          )}
          <div
            className="automation-canvas-stage"
            style={{
              transform: `translate3d(${pan.x}px, ${pan.y}px, 0) scale(${zoom})`,
            }}
          >
            {flows.map((flow) => {
              const hasEventTrigger = flow.trigger.type !== "condition.matched";
              const hatAccent = TRIGGER_ACCENT[flow.trigger.type] ?? "blue";
              const settingsOpen = openHatSettingsId === flow.id;
              const removing = removingFlowIds.includes(flow.id);
              const triggerCondId = triggerConditionContainerId(flow.id);
              const triggerConds = flow.trigger.conditions ?? [];
              const triggerCombinator = flow.trigger.combinator ?? "all";
              const triggerTrace = traceByBlockId.get(triggerCondId);
              const isEventDropTarget = eventDropFlowId === flow.id;
              const isConditionDropOnHat = conditionDropTarget?.blockId === triggerCondId;
              const showHatConditions =
                triggerConds.length > 0
                || isDraggingCondition
                || isConditionDropOnHat;
              return (
                <section
                  key={flow.id}
                  className={[
                    "automation-flow-stack",
                    flow.disabled ? "is-disabled" : "",
                    activeFlowId === flow.id ? "is-active" : "",
                    movingFlowId === flow.id ? "is-moving" : "",
                    removing ? "is-removing" : "",
                  ].filter(Boolean).join(" ")}
                  style={{ transform: `translate3d(${flow.x}px, ${flow.y}px, 0)` }}
                  onPointerDown={() => setActiveFlowId(flow.id)}
                >
                  <div className="automation-flow-card-inner">
                  <div
                    className={[
                      "automation-flow-hat",
                      isEventDropTarget || isConditionDropOnHat ? "is-hat-drop-active" : "",
                    ].filter(Boolean).join(" ")}
                    data-flow-header={flow.id}
                    onPointerDown={(event) => startFlowMove(flow, event)}
                  >
                    <div className="automation-flow-hat-main">
                      <span className="automation-flow-hat-grip" aria-hidden="true">
                        <GripVertical size={14} />
                      </span>
                      <span className="automation-sentence-text">{t("automation.editor.when")}</span>

                      {hasEventTrigger ? (
                        <span
                          className={`automation-trigger-event-pill automation-accent-${hatAccent}`}
                          data-tooltip={t(`automation.triggers.${flow.trigger.type}`)}
                        >
                          {renderTriggerIcon(flow.trigger.type, 13)}
                          <span>{t(`automation.triggers.${flow.trigger.type}`)}</span>
                          <button
                            type="button"
                            className="automation-trigger-event-remove"
                            aria-label={t("common.delete")}
                            onClick={() =>
                              mutateFlows((current) =>
                                current.map((f) =>
                                  f.id === flow.id
                                    ? { ...f, trigger: { ...f.trigger, type: "condition.matched" } }
                                    : f,
                                ),
                              )
                            }
                          >
                            <X size={11} aria-hidden="true" />
                          </button>
                        </span>
                      ) : triggerConds.length === 0 ? (
                        <button
                          type="button"
                          className={`automation-trigger-slot-empty ${activeConditionTargetId === triggerCondId ? "is-active" : ""}`}
                          data-tooltip={t("automation.conditions.triggerSlotHint")}
                          onClick={() => openConditionPickerForBlock(triggerCondId)}
                        >
                          <span>{t("automation.conditions.triggerSlotHint")}</span>
                        </button>
                      ) : null}

                      {triggerTrace && (
                        <span className={`automation-trace-badge trace-${triggerTrace.status}`}>
                          {t(`automation.trace.${triggerTrace.status}`)}
                        </span>
                      )}
                    </div>

                    <div className="automation-flow-hat-tools">
                      <button
                        type="button"
                        className={`automation-block-tool ${activeConditionTargetId === triggerCondId ? "active" : ""}`}
                        data-tooltip={t("automation.conditions.addTriggerCondition")}
                        aria-label={t("automation.conditions.addTriggerCondition")}
                        onClick={() => openConditionPickerForBlock(triggerCondId)}
                      >
                        <Plus size={13} />
                      </button>
                      <button
                        type="button"
                        className={`automation-block-tool ${settingsOpen ? "active" : ""}`}
                        data-tooltip={t("automation.canvas.flowSettings")}
                        aria-label={t("automation.canvas.flowSettings")}
                        onClick={() =>
                          setOpenHatSettingsId((prev) => (prev === flow.id ? null : flow.id))
                        }
                      >
                        <SlidersHorizontal size={13} />
                      </button>
                      <button
                        type="button"
                        className={`automation-block-tool ${flow.disabled ? "active" : ""}`}
                        data-tooltip={t("automation.actions.toggleBlock")}
                        aria-label={t("automation.actions.toggleBlock")}
                        onClick={() =>
                          mutateFlows((current) =>
                            current.map((f) =>
                              f.id === flow.id ? { ...f, disabled: !f.disabled } : f,
                            ),
                          )
                        }
                      >
                        <EyeOff size={13} />
                      </button>
                      <button
                        type="button"
                        className="automation-block-tool"
                        data-tooltip={t("automation.actions.duplicate")}
                        aria-label={t("automation.actions.duplicate")}
                        onClick={() =>
                          mutateFlows((current) => {
                            const cloned = cloneFlowWithFreshIds(flow);
                            setActiveFlowId(cloned.id);
                            return [...current, cloned];
                          })
                        }
                      >
                        <Copy size={13} />
                      </button>
                      <button
                        type="button"
                        className="automation-block-tool danger"
                        data-tooltip={t("common.delete")}
                        aria-label={t("common.delete")}
                        disabled={removing}
                        onClick={() => requestRemoveFlow(flow)}
                      >
                        <Trash2 size={13} />
                      </button>
                    </div>
                  </div>

                  <div className={`motion-reveal ${settingsOpen ? "open" : ""}`} aria-hidden={!settingsOpen}>
                    <div className="motion-reveal-clip">
                      <div className="automation-flow-hat-settings">
                        <div className="automation-meta-pill">
                          <span>{t("automation.editor.cooldownMs")}</span>
                          <NumericStepperInput
                            label={t("automation.editor.cooldownMs")}
                            value={flow.trigger.cooldown_ms}
                            min={0}
                            max={300000}
                            step={500}
                            unit="ms"
                            onChange={(cooldown_ms) =>
                              mutateFlows(
                                (current) =>
                                  current.map((f) =>
                                    f.id === flow.id
                                      ? { ...f, trigger: { ...f.trigger, cooldown_ms } }
                                      : f,
                                  ),
                                { coalesceKey: `flow:cooldown:${flow.id}` },
                              )
                            }
                          />
                        </div>
                        <div className="automation-meta-pill">
                          <PreferenceToggle
                            title={t("automation.editor.stopPropagation")}
                            hideLabel
                            checked={flow.trigger.stop_propagation_on_match}
                            disabled={false}
                            onChange={(checked) =>
                              mutateFlows((current) =>
                                current.map((f) =>
                                  f.id === flow.id
                                    ? {
                                        ...f,
                                        trigger: { ...f.trigger, stop_propagation_on_match: checked },
                                      }
                                    : f,
                                ),
                              )
                            }
                          />
                          <span>{t("automation.editor.stopPropagation")}</span>
                        </div>
                      </div>
                    </div>
                  </div>

                  {showHatConditions && (
                    <div className="automation-flow-hat-conditions">
                      {triggerConds.length > 1 && (
                        <div className="automation-hat-combinator">
                          <SegmentedToggleGroup className="automation-segmented-compact">
                            <button
                              type="button"
                              className={triggerCombinator === "all" ? "active" : ""}
                              onClick={() =>
                                mutateFlows((current) =>
                                  current.map((f) =>
                                    f.id === flow.id
                                      ? { ...f, trigger: { ...f.trigger, combinator: "all" } }
                                      : f,
                                  ),
                                )
                              }
                            >
                              {t("automation.conditions.all")}
                            </button>
                            <button
                              type="button"
                              className={triggerCombinator === "any" ? "active" : ""}
                              onClick={() =>
                                mutateFlows((current) =>
                                  current.map((f) =>
                                    f.id === flow.id
                                      ? { ...f, trigger: { ...f.trigger, combinator: "any" } }
                                      : f,
                                  ),
                                )
                              }
                            >
                              {t("automation.conditions.any")}
                            </button>
                          </SegmentedToggleGroup>
                        </div>
                      )}
                      <ConditionBlockList
                        blockId={triggerCondId}
                        conditions={triggerConds}
                        presets={presets}
                        conditionDropTarget={conditionDropTarget}
                        isDraggingCondition={isDraggingCondition}
                        dragOrigin={conditionDragOrigin}
                        isActiveTarget={activeConditionTargetId === triggerCondId}
                        onFocusTarget={() => openConditionPickerForBlock(triggerCondId)}
                        onStartConditionDrag={startExistingConditionDrag}
                        onUpdateCondition={(index, nextCond) =>
                          mutateFlows(
                            (current) =>
                              current.map((f) => {
                                if (f.id !== flow.id) return f;
                                const nextList = [...(f.trigger.conditions ?? [])];
                                nextList[index] = nextCond;
                                return { ...f, trigger: { ...f.trigger, conditions: nextList } };
                              }),
                            { coalesceKey: `cond:${flow.id}:${index}` },
                          )
                        }
                        onRemoveCondition={(index) =>
                          mutateFlows((current) =>
                            current.map((f) => {
                              if (f.id !== flow.id) return f;
                              return {
                                ...f,
                                trigger: {
                                  ...f.trigger,
                                  conditions: (f.trigger.conditions ?? []).filter((_, i) => i !== index),
                                },
                              };
                            }),
                          )
                        }
                      />
                    </div>
                  )}

                  <div className="automation-flow-body">
                    <BlockStack
                      containerId={`flow:${flow.id}`}
                      blocks={flow.blocks}
                      presets={presets}
                      glossarySources={glossarySources}
                      dropTarget={dropTarget}
                      conditionDropTarget={conditionDropTarget}
                      isDraggingBlock={isDraggingBlock}
                      isDraggingCondition={isDraggingCondition}
                      conditionDragOrigin={conditionDragOrigin}
                      activeConditionTargetId={activeConditionTargetId}
                      draggedBlockId={draggedBlockId}
                      traceByBlockId={traceByBlockId}
                      onStartDrag={startExistingDrag}
                      onStartConditionDrag={startExistingConditionDrag}
                      onFocusConditionTarget={openConditionPickerForBlock}
                      onUpdateBlock={(id, updater) =>
                        mutateFlows(
                          (current) => updateBlockInFlows(current, id, updater),
                          { coalesceKey: `block:${id}` },
                        )
                      }
                      onDeleteBlock={(id) =>
                        mutateFlows((current) => removeBlockInFlows(current, id).flows)
                      }
                      onDuplicateBlock={(id) =>
                        mutateFlows((current) => duplicateBlockInFlows(current, id))
                      }
                    />
                  </div>
                  </div>
                </section>
              );
            })}
          </div>

          <div
            ref={hudRef}
            className="automation-canvas-hud"
            data-above-dock={hudAboveDock ? "true" : undefined}
            data-automation-chrome="true"
            role="toolbar"
            aria-label={t("automation.canvas.controls")}
          >
            <button
              type="button"
              className="secondary-button automation-hud-btn is-accent"
              onClick={() => handleAddFlow("condition.matched")}
            >
              <Plus size={13} aria-hidden="true" />
              <span>{t("automation.canvas.addFlow")}</span>
            </button>
            <button
              type="button"
              className={`secondary-button automation-hud-btn ${isSettling ? "is-settling-btn" : ""}`}
              data-tooltip={t("automation.canvas.cleanUp")}
              onClick={handleAutoArrange}
            >
              <LayoutGrid size={13} aria-hidden="true" />
              <span>{t("automation.canvas.cleanUp")}</span>
            </button>
            <div className="automation-hud-zoom">
              <button
                type="button"
                className="automation-hud-icon"
                data-tooltip={t("automation.canvas.zoomOut")}
                aria-label={t("automation.canvas.zoomOut")}
                onClick={() => handleStepZoom(-0.1)}
              >
                <Minus size={13} aria-hidden="true" />
              </button>
              <button
                type="button"
                className="automation-hud-zoom-label"
                data-tooltip={t("automation.canvas.resetView")}
                onClick={handleResetView}
              >
                {Math.round(zoom * 100)}%
              </button>
              <button
                type="button"
                className="automation-hud-icon"
                data-tooltip={t("automation.canvas.zoomIn")}
                aria-label={t("automation.canvas.zoomIn")}
                onClick={() => handleStepZoom(0.1)}
              >
                <Plus size={13} aria-hidden="true" />
              </button>
            </div>
            <span className="status-chip automation-hud-count">
              {t("automation.gallery.flowCount", { count: flows.length })}
            </span>
          </div>
        </div>

        <aside
          ref={libraryRef}
          className={[
            "automation-library",
            libraryOpen ? "" : "is-collapsed",
            aiOpen || historyOpen ? "is-covered" : "",
          ].filter(Boolean).join(" ")}
          data-automation-chrome="true"
          aria-label={t("automation.library.title")}
          aria-hidden={aiOpen || historyOpen ? "true" : undefined}
          inert={aiOpen || historyOpen ? true : undefined}
        >
          {!libraryOpen ? (
            <div className="automation-library-collapsed-content">
              <button
                type="button"
                className="automation-library-icon-btn"
                data-tooltip={t("automation.canvas.showLibrary")}
                aria-label={t("automation.canvas.showLibrary")}
                aria-expanded="false"
                onClick={() => setLibraryOpen(true)}
              >
                <PanelRightOpen size={19} aria-hidden="true" />
              </button>
              <span className="automation-library-rail-divider" aria-hidden="true" />
              <div className="automation-library-rail-actions">
                <button
                  type="button"
                  className={`automation-library-icon-btn ${libraryTab === "actions" ? "is-active" : ""}`}
                  data-tooltip={t("automation.library.tabs.actions")}
                  aria-label={t("automation.library.tabs.actions")}
                  onClick={() => {
                    switchLibraryTab("actions", false);
                    setLibraryOpen(true);
                  }}
                >
                  <Blocks size={18} aria-hidden="true" />
                </button>
                <button
                  type="button"
                  className={`automation-library-icon-btn ${libraryTab === "conditions" ? "is-active" : ""}`}
                  data-tooltip={t("automation.library.tabs.conditions")}
                  aria-label={t("automation.library.tabs.conditions")}
                  onClick={() => {
                    switchLibraryTab("conditions", false);
                    setLibraryOpen(true);
                  }}
                >
                  <ListFilter size={18} aria-hidden="true" />
                </button>
              </div>
            </div>
          ) : (
            <>
              <div className="automation-library-header">
                <span>{t("automation.library.title")}</span>
                <button
                  type="button"
                  className="automation-library-icon-btn"
                  data-tooltip={t("automation.canvas.hideLibrary")}
                  aria-label={t("automation.canvas.hideLibrary")}
                  aria-expanded="true"
                  onClick={() => setLibraryOpen(false)}
                >
                  <PanelRightClose size={19} aria-hidden="true" />
                </button>
              </div>

              <SegmentedToggleGroup className="automation-library-tabs" role="tablist">
                <button
                  type="button"
                  role="tab"
                  aria-selected={libraryTab === "actions"}
                  className={libraryTab === "actions" ? "active" : ""}
                  onClick={() => switchLibraryTab("actions")}
                >
                  {t("automation.library.tabs.actions")}
                </button>
                <button
                  type="button"
                  role="tab"
                  aria-selected={libraryTab === "conditions"}
                  className={libraryTab === "conditions" ? "active" : ""}
                  onClick={() => switchLibraryTab("conditions")}
                >
                  {t("automation.library.tabs.conditions")}
                </button>
              </SegmentedToggleGroup>

              <div className="automation-library-scroll-viewport">
                <div
                  ref={libraryScrollRef}
                  className="automation-library-scroll"
                  onScroll={libraryScrollEdges.update}
                >
                  <div
                    key={libraryTab}
                    className="automation-library-tab-pane"
                    data-slide={libraryTabSlide}
                  >
                    {libraryTab === "actions" && (["logic", "language", "output"] as const).map((group) => {
                      const items = LIBRARY_ITEMS.filter((item) => item.group === group);
                      if (items.length === 0) return null;
                      return (
                        <div key={group} className="automation-library-group">
                          <h4>{t(`automation.library.groups.${group}`)}</h4>
                          <div className="automation-library-chip-grid">
                            {items.map((item) => {
                              const desc = t(`automation.blocks.${item.type}.description`);
                              return (
                                <button
                                  key={item.type}
                                  type="button"
                                  className="automation-library-cond-chip"
                                  data-tooltip={desc}
                                  data-tooltip-prose=""
                                  onPointerDown={(event) => startLibraryDrag(item, event)}
                                  onClick={() => {
                                    if (suppressLibraryClickRef.current) {
                                      suppressLibraryClickRef.current = false;
                                      return;
                                    }
                                    quickAddActionBlock(item.type);
                                  }}
                                >
                                  <span className={`automation-library-cond-icon automation-accent-${item.accent}`}>
                                    {item.icon}
                                  </span>
                                  <span className="automation-library-cond-label">
                                    {t(`automation.blocks.${item.type}.title`)}
                                  </span>
                                </button>
                              );
                            })}
                          </div>
                        </div>
                      );
                    })}

                    {libraryTab === "conditions" && (
                      <div className="automation-library-group">
                        <h4>{t("automation.library.groups.triggers")}</h4>
                        <div className="automation-library-chip-grid">
                          {EVENT_TRIGGER_TYPES.map((triggerType) => {
                            const accent = TRIGGER_ACCENT[triggerType];
                            return (
                              <button
                                key={triggerType}
                                type="button"
                                className="automation-library-cond-chip"
                                data-tooltip={t("automation.library.triggerHatHint")}
                                data-tooltip-prose=""
                                onPointerDown={(event) => startLibraryTriggerDrag(triggerType, event)}
                                onClick={() => {
                                  if (suppressLibraryClickRef.current) {
                                    suppressLibraryClickRef.current = false;
                                    return;
                                  }
                                  quickAddEventBlock(triggerType);
                                }}
                              >
                                <span className={`automation-library-cond-icon automation-accent-${accent}`}>
                                  {renderTriggerIcon(triggerType, 13)}
                                </span>
                                <span className="automation-library-cond-label">
                                  {t(`automation.triggers.${triggerType}`)}
                                </span>
                              </button>
                            );
                          })}
                        </div>
                      </div>
                    )}

                    {libraryTab === "conditions" && (["world", "language", "system"] as const).map((group) => {
                      const items = CONDITION_CATALOG.filter((item) => item.group === group);
                      if (items.length === 0) return null;
                      return (
                        <div key={`cond-${group}`} className="automation-library-group">
                          <h4>{t(`automation.library.conditionGroups.${group}`)}</h4>
                          <div className="automation-library-chip-grid">
                            {items.map((item) => {
                              const desc = t(`automation.fieldDescriptions.${item.field}`);
                              return (
                                <button
                                  key={item.field}
                                  type="button"
                                  className="automation-library-cond-chip"
                                  data-tooltip={desc}
                                  data-tooltip-prose=""
                                  onPointerDown={(event) => startLibraryConditionDrag(item, event)}
                                  onClick={() => {
                                    if (suppressLibraryClickRef.current) {
                                      suppressLibraryClickRef.current = false;
                                      return;
                                    }
                                    quickAddConditionBlock(item.field);
                                  }}
                                >
                                  <span className={`automation-library-cond-icon automation-accent-${item.accent}`}>
                                    {renderConditionFieldIcon(item.field, 13)}
                                  </span>
                                  <span className="automation-library-cond-label">
                                    {t(`automation.fields.${item.field}`)}
                                  </span>
                                </button>
                              );
                            })}
                          </div>
                        </div>
                      );
                    })}
                  </div>
                </div>
                <div ref={libraryFadesRef} className="automation-library-scroll-fades" aria-hidden="true">
                  <div className="automation-library-scroll-fade automation-library-scroll-fade-top" data-visible={libraryScrollEdges.top} />
                  <div className="automation-library-scroll-fade automation-library-scroll-fade-bottom" data-visible={libraryScrollEdges.bottom} />
                </div>
              </div>
            </>
          )}
        </aside>

        {aiInitialized && (
          <AutomationAiChat
            open={aiOpen}
            hidden={!aiPresence.mounted}
            inert={!aiOpen || aiPresence.closing}
            closing={aiPresence.closing}
            currentDraft={draft}
            onApplyDraft={handleApplyAiDraft}
            onClose={() => setAiOpen(false)}
          />
        )}

        {historyPresence.mounted && (
          <aside
            className={`automation-history-drawer ${historyPresence.closing ? "closing" : ""}`}
            data-automation-chrome="true"
            aria-label={t("automation.actions.history")}
          >
            <div className="automation-history-header">
              <div className="automation-history-title">
                <span className="automation-drawer-title-text">{t("automation.actions.history")}</span>
                {runs.length > 0 && (
                  <span className="automation-history-count">{runs.length}</span>
                )}
              </div>
              <div className="automation-history-header-tools">
                <button
                  type="button"
                  className="automation-library-icon-btn automation-history-tool-btn"
                  data-tooltip={t("common.refresh")}
                  aria-label={t("common.refresh")}
                  disabled={runsLoading}
                  onClick={() => void refreshHistory()}
                >
                  <RefreshCw size={15} className={runsLoading ? "spinning" : ""} aria-hidden="true" />
                </button>
                <button
                  type="button"
                  className="automation-library-icon-btn automation-history-tool-btn"
                  data-tooltip={t("common.close")}
                  aria-label={t("common.close")}
                  onClick={() => setHistoryOpen(false)}
                >
                  <X size={17} aria-hidden="true" />
                </button>
              </div>
            </div>

            <div className="automation-library-scroll-viewport">
              <div
                ref={historyScrollRef}
                className="automation-library-scroll"
                onScroll={historyScrollEdges.update}
              >
                {runsError && (
                  <InlineAlert
                    tone="error"
                    compact
                    className="automation-history-alert"
                    actionLabel={t("common.retry")}
                    onAction={() => void refreshHistory()}
                  >
                    {runsError}
                  </InlineAlert>
                )}
                {runsLoading && runs.length === 0 ? (
                  <div className="automation-history-loading" role="status">
                    <LoaderCircle size={20} className="spinning" aria-hidden="true" />
                    <p>{t("common.loading")}</p>
                  </div>
                ) : runs.length === 0 ? (
                  runsError ? null : (
                    <div className="automation-history-empty">
                      <History size={20} aria-hidden="true" />
                      <p>{t("automation.history.empty")}</p>
                    </div>
                  )
                ) : (
                  <ul className="automation-history-list">
                    {runs.map((run) => {
                      const durationMs = Math.max(
                        0,
                        Date.parse(run.finished_at) - Date.parse(run.started_at),
                      );
                      return (
                        <li key={run.id} className="automation-history-item">
                          <div className="automation-history-item-head">
                            <div className="automation-history-badges">
                              <span className={`automation-status-pill status-${run.status}`}>
                                <i className="automation-status-pill-dot" aria-hidden="true" />
                                {t(`automation.status.${run.status}`)}
                              </span>
                              {run.dry_run && (
                                <span className="automation-dryrun-pill">
                                  <FlaskConical size={10} aria-hidden="true" />
                                  {t("automation.actions.simulate")}
                                </span>
                              )}
                            </div>
                            <div className="automation-history-time">
                              <time>{new Date(run.started_at).toLocaleTimeString()}</time>
                              {Number.isFinite(durationMs) && durationMs > 0 && (
                                <span>{durationMs}ms</span>
                              )}
                            </div>
                          </div>
                          <div className="automation-history-item-meta">
                            <span className="automation-history-chip">
                              {renderTriggerIcon(run.trigger_type, 11)}
                              <span>{t(`automation.triggers.${run.trigger_type}`)}</span>
                            </span>
                            {run.context.world_name && (
                              <span className="automation-history-chip">
                                <Globe size={11} aria-hidden="true" />
                                <span className="automation-history-chip-text">{run.context.world_name}</span>
                                {run.context.world_region && (
                                  <em className="automation-history-region">
                                    {run.context.world_region.toUpperCase()}
                                  </em>
                                )}
                              </span>
                            )}
                          </div>
                          {run.error && <p className="automation-history-error">{run.error}</p>}
                        </li>
                      );
                    })}
                  </ul>
                )}
              </div>
              <div ref={historyFadesRef} className="automation-library-scroll-fades" aria-hidden="true">
                <div className="automation-library-scroll-fade automation-library-scroll-fade-top" data-visible={historyScrollEdges.top} />
                <div className="automation-library-scroll-fade automation-library-scroll-fade-bottom" data-visible={historyScrollEdges.bottom} />
              </div>
            </div>
          </aside>
        )}
      </div>

      {drag?.active && (
        <div
          className={`automation-drag-ghost ${canvasDropHover ? "is-new-flow" : ""}`}
          style={{ left: drag.x + 12, top: drag.y + 12 }}
          aria-hidden="true"
        >
          <GripVertical size={14} />
          <span>{drag.label}</span>
          {canvasDropHover && (
            <em className="automation-drag-ghost-hint">{t("automation.canvas.dropNewFlow")}</em>
          )}
        </div>
      )}

      {confirmAction.dialog}
    </div>
  );
}

function BlockStack({
  containerId,
  blocks,
  presets,
  glossarySources,
  dropTarget,
  conditionDropTarget,
  isDraggingBlock,
  isDraggingCondition,
  conditionDragOrigin,
  activeConditionTargetId,
  draggedBlockId,
  traceByBlockId,
  onStartDrag,
  onStartConditionDrag,
  onFocusConditionTarget,
  onUpdateBlock,
  onDeleteBlock,
  onDuplicateBlock,
}: {
  containerId: string;
  blocks: AutomationBlock[];
  presets: LanguagePreset[];
  glossarySources: GlossarySource[];
  dropTarget: DropTarget | null;
  conditionDropTarget: ConditionDropSlot | null;
  isDraggingBlock: boolean;
  isDraggingCondition: boolean;
  conditionDragOrigin: { blockId: string; index: number } | null;
  activeConditionTargetId: string | null;
  draggedBlockId?: string;
  traceByBlockId: Map<string, BlockTrace>;
  onStartDrag: (block: AutomationBlock, event: ReactPointerEvent) => void;
  onStartConditionDrag: (
    blockId: string,
    index: number,
    cond: Condition,
    event: ReactPointerEvent,
  ) => void;
  onFocusConditionTarget: (blockId: string) => void;
  onUpdateBlock: (id: string, updater: (block: AutomationBlock) => AutomationBlock) => void;
  onDeleteBlock: (id: string) => void;
  onDuplicateBlock: (id: string) => void;
}) {
  const { t } = useTranslation();
  const isTargetContainer = dropTarget?.containerId === containerId;
  const visibleBlocks = blocks.filter((b) => b.id !== draggedBlockId);
  const blockIds = useMemo(() => blocks.map((b) => b.id), [blocks]);
  const listMotion = useAnimatedList(blockIds, true, {
    exitMs: 130,
    motionMs: 260,
    easing: "cubic-bezier(0.22, 1, 0.36, 1)",
  });

  const isFlowRoot = containerId === "root" || containerId.startsWith("flow:");

  return (
    <div
      ref={listMotion.bindContainerRef}
      className={`automation-block-stack ${!isFlowRoot ? "nested" : ""} ${isTargetContainer ? "is-drop-active" : ""}`}
      data-drop-container={containerId}
    >
      {visibleBlocks.length === 0 && (
        <div className="automation-drop-empty">
          <span>{t(isFlowRoot ? "automation.editor.emptyCanvas" : "automation.editor.emptyBranch")}</span>
        </div>
      )}
      {blocks.map((block) => {
        const visibleIdx = visibleBlocks.findIndex((b) => b.id === block.id);
        const showBefore = isTargetContainer && dropTarget?.index === visibleIdx && block.id !== draggedBlockId;
        const trace = traceByBlockId.get(block.id);
        const removing = listMotion.isRemoving(block.id);
        return (
          <div
            key={block.id}
            ref={listMotion.bindItemRef(block.id)}
            data-block-id={block.id}
            className={[
              "automation-block-wrapper",
              block.id === draggedBlockId ? "is-drag-origin" : "",
              removing ? "is-removing" : "",
            ].filter(Boolean).join(" ")}
          >
            {showBefore && <div className="automation-drop-indicator" />}
            <BlockCard
              block={block}
              presets={presets}
              glossarySources={glossarySources}
              dropTarget={dropTarget}
              conditionDropTarget={conditionDropTarget}
              isDraggingBlock={isDraggingBlock}
              isDraggingCondition={isDraggingCondition}
              conditionDragOrigin={conditionDragOrigin}
              activeConditionTargetId={activeConditionTargetId}
              draggedBlockId={draggedBlockId}
              trace={trace}
              traceByBlockId={traceByBlockId}
              onStartDrag={onStartDrag}
              onStartConditionDrag={onStartConditionDrag}
              onFocusConditionTarget={onFocusConditionTarget}
              onUpdateBlock={onUpdateBlock}
              onRemoveSelf={() => listMotion.scheduleRemove(block.id, () => onDeleteBlock(block.id))}
              onDeleteBlock={onDeleteBlock}
              onDuplicateBlock={onDuplicateBlock}
            />
          </div>
        );
      })}
      {isTargetContainer && dropTarget && dropTarget.index >= visibleBlocks.length && (
        <div className="automation-drop-indicator" />
      )}
    </div>
  );
}

function BlockCard({
  block,
  presets,
  glossarySources,
  dropTarget,
  conditionDropTarget,
  isDraggingBlock,
  isDraggingCondition,
  conditionDragOrigin,
  activeConditionTargetId,
  draggedBlockId,
  trace,
  traceByBlockId,
  onStartDrag,
  onStartConditionDrag,
  onFocusConditionTarget,
  onUpdateBlock,
  onRemoveSelf,
  onDeleteBlock,
  onDuplicateBlock,
}: {
  block: AutomationBlock;
  presets: LanguagePreset[];
  glossarySources: GlossarySource[];
  dropTarget: DropTarget | null;
  conditionDropTarget: ConditionDropSlot | null;
  isDraggingBlock: boolean;
  isDraggingCondition: boolean;
  conditionDragOrigin: { blockId: string; index: number } | null;
  activeConditionTargetId: string | null;
  draggedBlockId?: string;
  trace?: BlockTrace;
  traceByBlockId: Map<string, BlockTrace>;
  onStartDrag: (block: AutomationBlock, event: ReactPointerEvent) => void;
  onStartConditionDrag: (
    blockId: string,
    index: number,
    cond: Condition,
    event: ReactPointerEvent,
  ) => void;
  onFocusConditionTarget: (blockId: string) => void;
  onUpdateBlock: (id: string, updater: (block: AutomationBlock) => AutomationBlock) => void;
  onRemoveSelf: () => void;
  onDeleteBlock: (id: string) => void;
  onDuplicateBlock: (id: string) => void;
}) {
  const { t } = useTranslation();
  const meta = LIBRARY_ITEMS.find((item) => item.type === block.type);

  const presetOptions = useMemo<DropdownOption[]>(
    () => presets.map((preset) => ({ value: preset.id, label: preset.name })),
    [presets],
  );

  const glossaryOptions = useMemo<DropdownOption[]>(
    () =>
      glossarySources.map((source) => ({
        value: source.id,
        label: source.type === "local" ? source.name : (source.display_name || source.url),
      })),
    [glossarySources],
  );

  const oscTypeOptions = useMemo<DropdownOption[]>(
    () => [
      { value: "bool", label: t("automation.oscTypes.bool") },
      { value: "int", label: t("automation.oscTypes.int") },
      { value: "float", label: t("automation.oscTypes.float") },
    ],
    [t],
  );

  const vrOverlayTargetOptions = useMemo<DropdownOption[]>(
    () => [
      { value: "headset", label: t("automation.vrOverlayTargets.headset") },
      { value: "wrist", label: t("automation.vrOverlayTargets.wrist") },
      { value: "both", label: t("automation.vrOverlayTargets.both") },
    ],
    [t],
  );

  const translationModeOptions = useMemo<DropdownOption[]>(
    () => [
      { value: "", label: t("automation.override.keepUnchanged") },
      { value: "automatic", label: t("automation.override.modes.automatic") },
      { value: "manual", label: t("automation.override.modes.manual") },
      { value: "disabled", label: t("automation.override.modes.disabled") },
    ],
    [t],
  );

  const keepUnchangedLeading = useMemo<DropdownOption[]>(
    () => [{ value: "", label: t("automation.override.keepUnchanged") }],
    [t],
  );

  const toneOptions = useMemo<DropdownOption[]>(
    () => [
      { value: "info", label: t("automation.tones.info") },
      { value: "success", label: t("automation.tones.success") },
      { value: "warning", label: t("automation.tones.warning") },
    ],
    [t],
  );

  const notifyChannelOptions = useMemo<DropdownOption[]>(
    () => [
      { value: "both", label: t("automation.notifyChannels.both") },
      { value: "system", label: t("automation.notifyChannels.system") },
      { value: "in_app", label: t("automation.notifyChannels.in_app") },
    ],
    [t],
  );

  return (
    <div
      className={[
        "automation-block-card",
        block.type === "if_else" ? "is-container" : "",
        block.disabled ? "is-disabled" : "",
        trace ? `trace-ring-${trace.status}` : "",
      ].filter(Boolean).join(" ")}
    >
      <div className="automation-block-header">
        <button
          type="button"
          className="automation-drag-handle"
          aria-label={t("automation.actions.dragBlock")}
          onPointerDown={(event) => onStartDrag(block, event)}
        >
          <GripVertical size={15} aria-hidden="true" />
        </button>
        <span className={`automation-block-icon automation-accent-${meta?.accent ?? "blue"}`}>
          {meta?.icon}
        </span>
        <strong className="automation-block-title">
          {t(`automation.blocks.${block.type}.title`)}
        </strong>
        <div className="automation-block-actions">
          {trace && (
            <span
              className={`automation-trace-badge trace-${trace.status}`}
              data-tooltip={trace.detail || undefined}
            >
              {t(`automation.trace.${trace.status}`)}
            </span>
          )}
          <div className="automation-block-hover-tools">
            <button
              type="button"
              className={`automation-block-tool ${block.disabled ? "active" : ""}`}
              data-tooltip={t("automation.actions.toggleBlock")}
              aria-label={t("automation.actions.toggleBlock")}
              onClick={() => onUpdateBlock(block.id, (b) => ({ ...b, disabled: !b.disabled }))}
            >
              <EyeOff size={13} />
            </button>
            <button
              type="button"
              className="automation-block-tool"
              data-tooltip={t("automation.actions.duplicate")}
              aria-label={t("automation.actions.duplicate")}
              onClick={() => onDuplicateBlock(block.id)}
            >
              <Copy size={13} />
            </button>
            <button
              type="button"
              className="automation-block-tool danger"
              data-tooltip={t("common.delete")}
              aria-label={t("common.delete")}
              onClick={onRemoveSelf}
            >
              <Trash2 size={13} />
            </button>
          </div>
        </div>
      </div>

      <div className="automation-block-body">
        {block.type === "if_else" && (
          <IfElseBlockBody
            block={block}
            presets={presets}
            glossarySources={glossarySources}
            dropTarget={dropTarget}
            conditionDropTarget={conditionDropTarget}
            isDraggingBlock={isDraggingBlock}
            isDraggingCondition={isDraggingCondition}
            conditionDragOrigin={conditionDragOrigin}
            activeConditionTargetId={activeConditionTargetId}
            draggedBlockId={draggedBlockId}
            traceByBlockId={traceByBlockId}
            onStartDrag={onStartDrag}
            onStartConditionDrag={onStartConditionDrag}
            onFocusConditionTarget={onFocusConditionTarget}
            onUpdateBlock={onUpdateBlock}
            onDeleteBlock={onDeleteBlock}
            onDuplicateBlock={onDuplicateBlock}
          />
        )}

        {block.type === "wait" && (
          <div className="automation-pill-sentence">
            <span>{t("automation.blocks.wait.prefix")}</span>
            <NumericStepperInput
              label={t("automation.blocks.wait.title")}
              value={Math.max(1, Math.round(block.seconds))}
              min={1}
              max={60}
              step={1}
              unit="s"
              onChange={(seconds) =>
                onUpdateBlock(block.id, (b) => (b.type === "wait" ? { ...b, seconds } : b))
              }
            />
          </div>
        )}

        {block.type === "stop" && (
          <div className="automation-pill-sentence">
            <PreferenceToggle
              title={t("automation.blocks.stop.stopMatching")}
              hideLabel
              checked={Boolean(block.stop_matching)}
              disabled={false}
              onChange={(checked) =>
                onUpdateBlock(block.id, (b) =>
                  b.type === "stop" ? { ...b, stop_matching: checked } : b,
                )
              }
            />
            <span>{t("automation.blocks.stop.stopMatching")}</span>
          </div>
        )}

        {block.type === "apply_language_preset" && (
          <div className="automation-stack-body">
            <div className="automation-pill-sentence automation-pill-sentence-nowrap">
              <span>{t("automation.blocks.apply_language_preset.prefix")}</span>
              <div className="automation-dropdown-inline">
                <DropdownField
                  label={t("automation.blocks.apply_language_preset.title")}
                  value={block.preset_id}
                  placeholder={t("automation.blocks.apply_language_preset.selectPlaceholder")}
                  options={presetOptions}
                  compact
                  floating
                  floatingWidth={220}
                  onChange={(preset_id) =>
                    onUpdateBlock(block.id, (b) =>
                      b.type === "apply_language_preset" ? { ...b, preset_id } : b,
                    )
                  }
                />
              </div>
            </div>
            {presets.length === 0 && (
              <p className="automation-inline-note">{t("automation.blocks.apply_language_preset.noPresets")}</p>
            )}
          </div>
        )}

        {block.type === "set_language_override" && (
          <div className="automation-override-grid">
            <div className="field">
              <span title={t("automation.override.translationMode")}>
                {t("automation.override.translationMode")}
              </span>
              <DropdownField
                label={t("automation.override.translationMode")}
                value={block.translation_mode ?? ""}
                options={translationModeOptions}
                compact
                floating
                onChange={(value) =>
                  onUpdateBlock(block.id, (b) =>
                    b.type === "set_language_override"
                      ? {
                          ...b,
                          translation_mode: (value || null) as "disabled" | "manual" | "automatic" | null,
                        }
                      : b,
                  )
                }
              />
            </div>

            <div className="field">
              <span title={t("automation.override.speakerTarget")}>
                {t("automation.override.speakerTarget")}
              </span>
              <LanguagePicker
                label={t("automation.override.speakerTarget")}
                value={block.speaker_target_language ?? ""}
                languageCodes={TRANSLATION_LANGUAGE_CODES}
                leadingOptions={keepUnchangedLeading}
                compact
                floating
                onChange={(value) =>
                  onUpdateBlock(block.id, (b) =>
                    b.type === "set_language_override"
                      ? { ...b, speaker_target_language: value || null }
                      : b,
                  )
                }
              />
            </div>

            <div className="field">
              <span title={t("automation.override.micTarget")}>
                {t("automation.override.micTarget")}
              </span>
              <LanguagePicker
                label={t("automation.override.micTarget")}
                value={block.microphone_target_language ?? ""}
                languageCodes={TRANSLATION_LANGUAGE_CODES}
                leadingOptions={keepUnchangedLeading}
                compact
                floating
                onChange={(value) =>
                  onUpdateBlock(block.id, (b) =>
                    b.type === "set_language_override"
                      ? { ...b, microphone_target_language: value || null }
                      : b,
                  )
                }
              />
            </div>

            <label className="field">
              <span title={t("automation.override.speakerAsr")}>
                {t("automation.override.speakerAsr")}
              </span>
              <input
                type="text"
                className="automation-text-input"
                placeholder={t("automation.override.asrPlaceholder")}
                value={(block.speaker_recognition_languages ?? []).join(", ")}
                onChange={(e) => {
                  const parts = e.target.value
                    .split(",")
                    .map((s) => s.trim())
                    .filter(Boolean);
                  onUpdateBlock(block.id, (b) =>
                    b.type === "set_language_override"
                      ? { ...b, speaker_recognition_languages: parts.length > 0 ? parts : null }
                      : b,
                  );
                }}
              />
            </label>
          </div>
        )}

        {block.type === "reset_language_global" && (
          <p className="automation-inline-note">{t("automation.blocks.reset_language_global.hint")}</p>
        )}

        {block.type === "set_osc_enabled" && (
          <div className="automation-pill-sentence">
            <span>{t("automation.blocks.set_osc_enabled.prefix")}</span>
            <SegmentedToggleGroup className="automation-segmented-compact">
              <button
                type="button"
                className={block.enabled ? "active" : ""}
                onClick={() =>
                  onUpdateBlock(block.id, (b) =>
                    b.type === "set_osc_enabled" ? { ...b, enabled: true } : b,
                  )
                }
              >
                {t("automation.values.enable")}
              </button>
              <button
                type="button"
                className={!block.enabled ? "active" : ""}
                onClick={() =>
                  onUpdateBlock(block.id, (b) =>
                    b.type === "set_osc_enabled" ? { ...b, enabled: false } : b,
                  )
                }
              >
                {t("automation.values.disable")}
              </button>
            </SegmentedToggleGroup>
          </div>
        )}

        {block.type === "send_chatbox" && (
          <div className="automation-pill-sentence">
            <input
              type="text"
              className="automation-text-input wide"
              maxLength={280}
              value={block.text}
              placeholder={t("automation.blocks.send_chatbox.placeholder")}
              onChange={(e) =>
                onUpdateBlock(block.id, (b) =>
                  b.type === "send_chatbox" ? { ...b, text: e.target.value } : b,
                )
              }
            />
          </div>
        )}

        {block.type === "set_capture_running" && (
          <div className="automation-pill-sentence">
            <span>{t("automation.blocks.set_capture_running.prefix")}</span>
            <SegmentedToggleGroup className="automation-segmented-compact">
              <button
                type="button"
                className={block.running ? "active" : ""}
                onClick={() =>
                  onUpdateBlock(block.id, (b) =>
                    b.type === "set_capture_running" ? { ...b, running: true } : b,
                  )
                }
              >
                {t("automation.blocks.set_capture_running.start")}
              </button>
              <button
                type="button"
                className={!block.running ? "active" : ""}
                onClick={() =>
                  onUpdateBlock(block.id, (b) =>
                    b.type === "set_capture_running" ? { ...b, running: false } : b,
                  )
                }
              >
                {t("automation.blocks.set_capture_running.stop")}
              </button>
            </SegmentedToggleGroup>
          </div>
        )}

        {block.type === "create_conversation" && (
          <div className="automation-pill-sentence">
            <span>{t("automation.blocks.create_conversation.prefix")}</span>
            <input
              type="text"
              className="automation-text-input wide"
              maxLength={120}
              value={block.title_template}
              placeholder={t("automation.blocks.create_conversation.placeholder")}
              onChange={(e) =>
                onUpdateBlock(block.id, (b) =>
                  b.type === "create_conversation" ? { ...b, title_template: e.target.value } : b,
                )
              }
            />
          </div>
        )}

        {block.type === "set_unitext" && (
          <div className="automation-pill-sentence">
            <span>{t("automation.blocks.set_unitext.prefix")}</span>
            <SegmentedToggleGroup className="automation-segmented-compact">
              {(["enable", "disable", "clear"] as const).map((action) => (
                <button
                  key={action}
                  type="button"
                  className={block.action === action ? "active" : ""}
                  onClick={() =>
                    onUpdateBlock(block.id, (b) =>
                      b.type === "set_unitext" ? { ...b, action: action as UnitextAction } : b,
                    )
                  }
                >
                  {t(`automation.blocks.set_unitext.actions.${action}`)}
                </button>
              ))}
            </SegmentedToggleGroup>
          </div>
        )}

        {block.type === "set_glossary_source_enabled" && (
          <div className="automation-stack-body">
            <div className="automation-pill-sentence automation-pill-sentence-nowrap">
              <div className="automation-dropdown-inline">
                <DropdownField
                  label={t("automation.blocks.set_glossary_source_enabled.title")}
                  value={block.source_id}
                  placeholder={t("automation.blocks.set_glossary_source_enabled.selectPlaceholder")}
                  options={glossaryOptions}
                  compact
                  floating
                  floatingWidth={220}
                  onChange={(source_id) =>
                    onUpdateBlock(block.id, (b) =>
                      b.type === "set_glossary_source_enabled" ? { ...b, source_id } : b,
                    )
                  }
                />
              </div>
              <SegmentedToggleGroup className="automation-segmented-compact">
                <button
                  type="button"
                  className={block.enabled ? "active" : ""}
                  onClick={() =>
                    onUpdateBlock(block.id, (b) =>
                      b.type === "set_glossary_source_enabled" ? { ...b, enabled: true } : b,
                    )
                  }
                >
                  {t("automation.values.enable")}
                </button>
                <button
                  type="button"
                  className={!block.enabled ? "active" : ""}
                  onClick={() =>
                    onUpdateBlock(block.id, (b) =>
                      b.type === "set_glossary_source_enabled" ? { ...b, enabled: false } : b,
                    )
                  }
                >
                  {t("automation.values.disable")}
                </button>
              </SegmentedToggleGroup>
            </div>
            {glossarySources.length === 0 && (
              <p className="automation-inline-note">
                {t("automation.blocks.set_glossary_source_enabled.noSources")}
              </p>
            )}
          </div>
        )}

        {block.type === "send_osc_parameter" && (
          <div className="automation-osc-param-body">
            <input
              type="text"
              className="automation-text-input wide"
              maxLength={128}
              value={block.parameter}
              placeholder={t("automation.blocks.send_osc_parameter.paramPlaceholder")}
              onChange={(e) =>
                onUpdateBlock(block.id, (b) =>
                  b.type === "send_osc_parameter" ? { ...b, parameter: e.target.value } : b,
                )
              }
            />
            <div className="automation-pill-sentence">
              <span>{t("automation.blocks.send_osc_parameter.typeLabel")}</span>
              <div className="automation-dropdown-inline">
                <DropdownField
                  label={t("automation.blocks.send_osc_parameter.typeLabel")}
                  value={block.value_type}
                  options={oscTypeOptions}
                  compact
                  floating
                  floatingWidth={110}
                  onChange={(value) => {
                    const value_type = value as OscValueType;
                    const fallback = value_type === "bool" ? "true" : value_type === "int" ? "1" : "1.0";
                    onUpdateBlock(block.id, (b) =>
                      b.type === "send_osc_parameter" ? { ...b, value_type, value: fallback } : b,
                    );
                  }}
                />
              </div>
              {block.value_type === "bool" ? (
                <SegmentedToggleGroup className="automation-segmented-compact">
                  <button
                    type="button"
                    className={block.value === "true" ? "active" : ""}
                    onClick={() =>
                      onUpdateBlock(block.id, (b) =>
                        b.type === "send_osc_parameter" ? { ...b, value: "true" } : b,
                      )
                    }
                  >
                    {t("automation.values.true")}
                  </button>
                  <button
                    type="button"
                    className={block.value !== "true" ? "active" : ""}
                    onClick={() =>
                      onUpdateBlock(block.id, (b) =>
                        b.type === "send_osc_parameter" ? { ...b, value: "false" } : b,
                      )
                    }
                  >
                    {t("automation.values.false")}
                  </button>
                </SegmentedToggleGroup>
              ) : (
                <input
                  type="text"
                  className="automation-text-input automation-osc-val-input"
                  value={block.value}
                  placeholder={block.value_type === "int" ? "1" : "0.5"}
                  onChange={(e) =>
                    onUpdateBlock(block.id, (b) =>
                      b.type === "send_osc_parameter" ? { ...b, value: e.target.value } : b,
                    )
                  }
                />
              )}
            </div>
          </div>
        )}

        {block.type === "set_vr_overlay_visible" && (
          <div className="automation-pill-sentence">
            <div className="automation-dropdown-inline">
              <DropdownField
                label={t("automation.blocks.set_vr_overlay_visible.title")}
                value={block.target}
                options={vrOverlayTargetOptions}
                compact
                floating
                floatingWidth={160}
                onChange={(value) =>
                  onUpdateBlock(block.id, (b) =>
                    b.type === "set_vr_overlay_visible"
                      ? { ...b, target: value as VrOverlayTarget }
                      : b,
                  )
                }
              />
            </div>
            <SegmentedToggleGroup className="automation-segmented-compact">
              <button
                type="button"
                className={block.visible ? "active" : ""}
                onClick={() =>
                  onUpdateBlock(block.id, (b) =>
                    b.type === "set_vr_overlay_visible" ? { ...b, visible: true } : b,
                  )
                }
              >
                {t("automation.values.show")}
              </button>
              <button
                type="button"
                className={!block.visible ? "active" : ""}
                onClick={() =>
                  onUpdateBlock(block.id, (b) =>
                    b.type === "set_vr_overlay_visible" ? { ...b, visible: false } : b,
                  )
                }
              >
                {t("automation.values.hide")}
              </button>
            </SegmentedToggleGroup>
          </div>
        )}

        {block.type === "notify" && (() => {
          const channel: NotifyChannel = block.channel ?? "in_app";
          const showsSystemTitle = channel === "system" || channel === "both";
          return (
            <div className="automation-notify-body">
              <div className="automation-pill-sentence">
                <div className="automation-dropdown-inline">
                  <DropdownField
                    label={t("automation.blocks.notify.channelLabel")}
                    value={channel}
                    options={notifyChannelOptions}
                    compact
                    floating
                    floatingWidth={172}
                    onChange={(value) =>
                      onUpdateBlock(block.id, (b) =>
                        b.type === "notify"
                          ? { ...b, channel: value as NotifyChannel }
                          : b,
                      )
                    }
                  />
                </div>
                <div className="automation-dropdown-inline">
                  <DropdownField
                    label={t("automation.blocks.notify.title")}
                    value={block.tone}
                    options={toneOptions}
                    compact
                    floating
                    floatingWidth={130}
                    onChange={(value) =>
                      onUpdateBlock(block.id, (b) =>
                        b.type === "notify"
                          ? { ...b, tone: value as "info" | "success" | "warning" }
                          : b,
                      )
                    }
                  />
                </div>
              </div>
              {showsSystemTitle && (
                <input
                  type="text"
                  className="automation-text-input wide"
                  maxLength={120}
                  value={block.title ?? ""}
                  aria-label={t("automation.blocks.notify.titleLabel")}
                  placeholder={t("automation.blocks.notify.titlePlaceholder")}
                  onChange={(e) =>
                    onUpdateBlock(block.id, (b) =>
                      b.type === "notify" ? { ...b, title: e.target.value } : b,
                    )
                  }
                />
              )}
              <input
                type="text"
                className="automation-text-input wide"
                maxLength={280}
                value={block.message}
                aria-label={t("automation.blocks.notify.messageLabel")}
                placeholder={t("automation.blocks.notify.placeholder")}
                onChange={(e) =>
                  onUpdateBlock(block.id, (b) =>
                    b.type === "notify" ? { ...b, message: e.target.value } : b,
                  )
                }
              />
            </div>
          );
        })()}

        {trace?.detail && (
          <p className="automation-trace-detail">{trace.detail}</p>
        )}
      </div>
    </div>
  );
}

function IfElseBlockBody({
  block,
  presets,
  glossarySources,
  dropTarget,
  conditionDropTarget,
  isDraggingBlock,
  isDraggingCondition,
  conditionDragOrigin,
  activeConditionTargetId,
  draggedBlockId,
  traceByBlockId,
  onStartDrag,
  onStartConditionDrag,
  onFocusConditionTarget,
  onUpdateBlock,
  onDeleteBlock,
  onDuplicateBlock,
}: {
  block: Extract<AutomationBlock, { type: "if_else" }>;
  presets: LanguagePreset[];
  glossarySources: GlossarySource[];
  dropTarget: DropTarget | null;
  conditionDropTarget: ConditionDropSlot | null;
  isDraggingBlock: boolean;
  isDraggingCondition: boolean;
  conditionDragOrigin: { blockId: string; index: number } | null;
  activeConditionTargetId: string | null;
  draggedBlockId?: string;
  traceByBlockId: Map<string, BlockTrace>;
  onStartDrag: (block: AutomationBlock, event: ReactPointerEvent) => void;
  onStartConditionDrag: (
    blockId: string,
    index: number,
    cond: Condition,
    event: ReactPointerEvent,
  ) => void;
  onFocusConditionTarget: (blockId: string) => void;
  onUpdateBlock: (id: string, updater: (block: AutomationBlock) => AutomationBlock) => void;
  onDeleteBlock: (id: string) => void;
  onDuplicateBlock: (id: string) => void;
}) {
  const { t } = useTranslation();
  const [elseExpanded, setElseExpanded] = useState(false);
  const showElseBranch = block.else_blocks.length > 0 || elseExpanded || isDraggingBlock;

  const combinatorOptions = useMemo<DropdownOption[]>(
    () => [
      { value: "any", label: t("automation.conditions.any") },
      { value: "all", label: t("automation.conditions.all") },
    ],
    [t],
  );

  const updateCondition = (index: number, next: Condition) => {
    onUpdateBlock(block.id, (b) => {
      if (b.type !== "if_else") return b;
      const conditions = [...b.conditions];
      conditions[index] = next;
      return { ...b, conditions };
    });
  };

  const removeCondition = (index: number) => {
    onUpdateBlock(block.id, (b) => {
      if (b.type !== "if_else") return b;
      return { ...b, conditions: b.conditions.filter((_, i) => i !== index) };
    });
  };

  return (
    <div className="automation-if-body">
      <div className="automation-if-combinator">
        <span>{t("automation.conditions.matchPrefix")}</span>
        <div className="automation-dropdown-inline">
          <DropdownField
            label={t("automation.conditions.matchPrefix")}
            value={block.combinator}
            options={combinatorOptions}
            compact
            floating
            floatingWidth={180}
            onChange={(value) =>
              onUpdateBlock(block.id, (b) =>
                b.type === "if_else"
                  ? { ...b, combinator: value as "all" | "any" }
                  : b,
              )
            }
          />
        </div>
      </div>

      <ConditionBlockList
        blockId={block.id}
        conditions={block.conditions}
        presets={presets}
        conditionDropTarget={conditionDropTarget}
        isDraggingCondition={isDraggingCondition}
        dragOrigin={conditionDragOrigin}
        isActiveTarget={activeConditionTargetId === block.id}
        onFocusTarget={() => onFocusConditionTarget(block.id)}
        onStartConditionDrag={onStartConditionDrag}
        onUpdateCondition={updateCondition}
        onRemoveCondition={removeCondition}
      />

      <div className="automation-branch-section">
        <div className="automation-branch-label">{t("automation.conditions.thenLabel")}</div>
        <BlockStack
          containerId={`${block.id}:then`}
          blocks={block.then_blocks}
          presets={presets}
          glossarySources={glossarySources}
          dropTarget={dropTarget}
          conditionDropTarget={conditionDropTarget}
          isDraggingBlock={isDraggingBlock}
          isDraggingCondition={isDraggingCondition}
          conditionDragOrigin={conditionDragOrigin}
          activeConditionTargetId={activeConditionTargetId}
          draggedBlockId={draggedBlockId}
          traceByBlockId={traceByBlockId}
          onStartDrag={onStartDrag}
          onStartConditionDrag={onStartConditionDrag}
          onFocusConditionTarget={onFocusConditionTarget}
          onUpdateBlock={onUpdateBlock}
          onDeleteBlock={onDeleteBlock}
          onDuplicateBlock={onDuplicateBlock}
        />
      </div>

      {showElseBranch ? (
        <div className="automation-branch-section else-branch">
          <div className="automation-branch-label">{t("automation.conditions.elseLabel")}</div>
          <BlockStack
            containerId={`${block.id}:else`}
            blocks={block.else_blocks}
            presets={presets}
            glossarySources={glossarySources}
            dropTarget={dropTarget}
            conditionDropTarget={conditionDropTarget}
            isDraggingBlock={isDraggingBlock}
            isDraggingCondition={isDraggingCondition}
            conditionDragOrigin={conditionDragOrigin}
            activeConditionTargetId={activeConditionTargetId}
            draggedBlockId={draggedBlockId}
            traceByBlockId={traceByBlockId}
            onStartDrag={onStartDrag}
            onStartConditionDrag={onStartConditionDrag}
            onFocusConditionTarget={onFocusConditionTarget}
            onUpdateBlock={onUpdateBlock}
            onDeleteBlock={onDeleteBlock}
            onDuplicateBlock={onDuplicateBlock}
          />
        </div>
      ) : (
        <button
          type="button"
          className="automation-add-else-btn"
          onClick={() => setElseExpanded(true)}
        >
          <Plus size={12} aria-hidden="true" />
          <span>{t("automation.conditions.addElseBranch")}</span>
        </button>
      )}
    </div>
  );
}
