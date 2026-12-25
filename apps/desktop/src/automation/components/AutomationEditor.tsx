import {
  ArrowDown,
  ArrowLeft,
  ArrowUp,
  Bell,
  BookOpenText,
  Clock,
  Copy,
  EyeOff,
  FlaskConical,
  GitBranch,
  Globe,
  GripVertical,
  History,
  Languages,
  Layers3,
  MessageSquarePlus,
  MessageSquareText,
  Mic,
  OctagonX,
  Play,
  Plus,
  Radio,
  RotateCcw,
  Save,
  Search,
  Sliders,
  Sparkles,
  Trash2,
  Workflow,
  X,
  Zap,
} from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { PointerEvent as ReactPointerEvent, ReactNode } from "react";
import { useTranslation } from "react-i18next";

import { useAnimatedList } from "../../shared/hooks/use-animated-list";
import { useAnimatedPresence } from "../../shared/hooks/use-animated-presence";
import { useDismissibleLayer } from "../../shared/hooks/use-dismissible-layer";
import { TRANSLATION_LANGUAGE_CODES } from "../../shared/lib/language-catalog";
import type { GlossarySource, LanguagePreset } from "../../shared/protocol/settings";
import { DropdownField, type DropdownOption } from "../../shared/ui/DropdownField";
import { EmptyState } from "../../shared/ui/EmptyState";
import { NumericStepperInput, PreferenceToggle } from "../../shared/ui/FormControls";
import { InlineAlert } from "../../shared/ui/InlineAlert";
import { LanguagePicker } from "../../shared/ui/LanguagePicker";
import { UniTextIcon } from "../../shared/ui/UniTextIcon";
import {
  createDefaultBlock,
  createDefaultCondition,
  duplicateBlock,
  hitTestBlockDrop,
  insertBlockAt,
  moveBlock,
  nudgeBlock,
  removeBlock,
  updateBlock,
  type DropTarget,
} from "../block-tree";
import type {
  AutomationBlock,
  AutomationBlockType,
  AutomationColor,
  AutomationContext,
  AutomationIcon,
  AutomationInput,
  AutomationRule,
  AutomationRunRecord,
  BlockTrace,
  Condition,
  ConditionField,
  ConditionOperator,
  OscValueType,
  TriggerType,
  UnitextAction,
  VrOverlayTarget,
} from "../types";

const COLORS: readonly AutomationColor[] = ["blue", "teal", "green", "amber", "purple", "rose"];
const ICONS: readonly AutomationIcon[] = ["workflow", "globe", "languages", "mic", "sparkles", "bell"];

const TRIGGER_TYPES: readonly TriggerType[] = [
  "vrchat.world_entered",
  "vrchat.world_left",
  "vrchat.mute_changed",
  "manual",
];

const CONDITION_FIELDS: readonly ConditionField[] = [
  "world_name",
  "previous_world_name",
  "muted",
  "member_count",
  "capture_running",
  "osc_enabled",
  "active_preset_id",
  "current_hour",
];

const TEXT_OPERATORS: readonly ConditionOperator[] = [
  "contains_any",
  "contains",
  "not_contains",
  "equals",
  "not_equals",
  "starts_with",
  "ends_with",
  "matches_regex",
  "is_empty",
];

const NUMBER_OPERATORS: readonly ConditionOperator[] = [
  "equals",
  "not_equals",
  "gt",
  "gte",
  "lt",
  "lte",
];

const BOOL_OPERATORS: readonly ConditionOperator[] = ["is_true", "is_false"];

function operatorsForField(field: ConditionField): readonly ConditionOperator[] {
  if (field === "muted" || field === "capture_running" || field === "osc_enabled") {
    return BOOL_OPERATORS;
  }
  if (field === "member_count" || field === "current_hour") {
    return NUMBER_OPERATORS;
  }
  return TEXT_OPERATORS;
}

export function renderAutomationIcon(icon: string, size = 16): ReactNode {
  switch (icon) {
    case "globe":
      return <Globe size={size} aria-hidden="true" />;
    case "languages":
      return <Languages size={size} aria-hidden="true" />;
    case "mic":
      return <Mic size={size} aria-hidden="true" />;
    case "sparkles":
      return <Sparkles size={size} aria-hidden="true" />;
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

type DragSession = {
  kind: "library" | "existing";
  blockType: AutomationBlockType;
  blockId?: string;
  label: string;
  startX: number;
  startY: number;
  x: number;
  y: number;
  active: boolean;
};

export function AutomationEditor({
  rule,
  presets,
  glossarySources = [],
  liveContext,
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
  onBack: () => void;
  onSave: (id: string, input: AutomationInput) => Promise<AutomationRule>;
  onRunNow: (id: string) => Promise<AutomationRunRecord>;
  onTest: (id: string, input: {
    world_name?: string;
    muted?: boolean;
    member_count?: number;
    draft?: AutomationInput;
  }) => Promise<AutomationRunRecord>;
  onLoadRuns: (id: string) => Promise<AutomationRunRecord[]>;
}) {
  const { t } = useTranslation();
  const [draft, setDraft] = useState<AutomationInput>(() => ({
    name: rule.name,
    icon: rule.icon,
    color: rule.color,
    enabled: rule.enabled,
    definition: structuredClone(rule.definition),
  }));
  const [dirty, setDirty] = useState(false);
  const [saving, setSaving] = useState(false);
  const [saveError, setSaveError] = useState<string | null>(null);
  const [appearanceOpen, setAppearanceOpen] = useState(false);
  const [libraryQuery, setLibraryQuery] = useState("");
  const [simOpen, setSimOpen] = useState(false);
  const [simWorld, setSimWorld] = useState(liveContext?.world_name ?? "JP Tutorial 雑談");
  const [simMuted, setSimMuted] = useState(liveContext?.muted ?? false);
  const [simMembers, setSimMembers] = useState(liveContext?.member_count ?? 4);
  const [simResult, setSimResult] = useState<AutomationRunRecord | null>(null);
  const [simRunning, setSimRunning] = useState(false);
  const [historyOpen, setHistoryOpen] = useState(false);
  const [runs, setRuns] = useState<AutomationRunRecord[]>([]);
  const [drag, setDrag] = useState<DragSession | null>(null);
  const [dropTarget, setDropTarget] = useState<DropTarget | null>(null);
  const appearancePresence = useAnimatedPresence(appearanceOpen, 140);
  const historyPresence = useAnimatedPresence(historyOpen, 180);
  const appearanceRef = useRef<HTMLDivElement | null>(null);
  const dropTargetRef = useRef<DropTarget | null>(null);
  const dragRef = useRef<DragSession | null>(null);
  const defaultPresetId = presets[0]?.id ?? "";
  const defaultGlossaryId = glossarySources[0]?.id ?? "";

  useDismissibleLayer(appearanceOpen, appearanceRef, () => setAppearanceOpen(false));

  useEffect(() => {
    dropTargetRef.current = dropTarget;
  }, [dropTarget]);

  useEffect(() => {
    dragRef.current = drag;
  }, [drag]);

  const mutateDraft = useCallback((updater: (prev: AutomationInput) => AutomationInput) => {
    setDraft((prev) => updater(prev));
    setDirty(true);
    setSaveError(null);
  }, []);

  const mutateBlocks = useCallback((updater: (blocks: AutomationBlock[]) => AutomationBlock[]) => {
    mutateDraft((prev) => ({
      ...prev,
      definition: {
        ...prev.definition,
        blocks: updater(prev.definition.blocks),
      },
    }));
  }, [mutateDraft]);

  const handleSave = useCallback(async () => {
    try {
      setSaving(true);
      setSaveError(null);
      await onSave(rule.id, draft);
      setDirty(false);
    } catch (reason) {
      setSaveError(reason instanceof Error ? reason.message : String(reason));
    } finally {
      setSaving(false);
    }
  }, [draft, onSave, rule.id]);

  const handleSimulate = useCallback(async () => {
    try {
      setSimRunning(true);
      setSaveError(null);
      const record = await onTest(rule.id, {
        world_name: simWorld,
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
  }, [draft, onTest, rule.id, simMembers, simMuted, simWorld]);

  const handleRunLive = useCallback(async () => {
    try {
      setSaving(true);
      setSaveError(null);
      if (dirty) {
        await onSave(rule.id, draft);
        setDirty(false);
      }
      const record = await onRunNow(rule.id);
      setSimResult(record);
    } catch (reason) {
      setSaveError(reason instanceof Error ? reason.message : String(reason));
    } finally {
      setSaving(false);
    }
  }, [dirty, draft, onRunNow, onSave, rule.id]);

  const openHistory = useCallback(async () => {
    setHistoryOpen((open) => !open);
    try {
      const list = await onLoadRuns(rule.id);
      setRuns(list);
    } catch {
      // Ignore transient load error in drawer
    }
  }, [onLoadRuns, rule.id]);

  useEffect(() => {
    if (!drag) return;
    const onMove = (event: PointerEvent) => {
      const current = dragRef.current;
      if (!current) return;
      const dx = event.clientX - current.startX;
      const dy = event.clientY - current.startY;
      const active = current.active || Math.hypot(dx, dy) > 5;
      setDrag({ ...current, x: event.clientX, y: event.clientY, active });
      if (active) {
        setDropTarget(hitTestBlockDrop(event.clientX, event.clientY, current.blockId));
      }
    };
    const onUp = () => {
      const current = dragRef.current;
      const target = dropTargetRef.current;
      if (current?.active && target) {
        if (current.kind === "library") {
          const created = createDefaultBlock(current.blockType, defaultPresetId, defaultGlossaryId);
          mutateBlocks((blocks) => insertBlockAt(blocks, target, created));
        } else if (current.blockId) {
          const movingId = current.blockId;
          mutateBlocks((blocks) => moveBlock(blocks, movingId, target));
        }
      }
      setDrag(null);
      setDropTarget(null);
    };
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
    window.addEventListener("pointercancel", onUp);
    return () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
      window.removeEventListener("pointercancel", onUp);
    };
  }, [defaultGlossaryId, defaultPresetId, drag !== null, mutateBlocks]);

  const startLibraryDrag = (item: LibraryItem, event: ReactPointerEvent) => {
    if (event.button !== 0) return;
    setDrag({
      kind: "library",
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
      kind: "existing",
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

  const triggerOptions = useMemo<DropdownOption[]>(
    () =>
      TRIGGER_TYPES.map((triggerType) => ({
        value: triggerType,
        label: t(`automation.triggers.${triggerType}`),
      })),
    [t],
  );

  const traceByBlockId = useMemo(() => {
    const map = new Map<string, BlockTrace>();
    for (const item of simResult?.trace ?? []) {
      map.set(item.block_id, item);
    }
    return map;
  }, [simResult]);

  const filteredLibrary = useMemo(() => {
    const q = libraryQuery.trim().toLowerCase();
    if (!q) return LIBRARY_ITEMS;
    return LIBRARY_ITEMS.filter((item) => {
      const title = t(`automation.blocks.${item.type}.title`).toLowerCase();
      const desc = t(`automation.blocks.${item.type}.description`).toLowerCase();
      return title.includes(q) || desc.includes(q);
    });
  }, [libraryQuery, t]);

  return (
    <div className={`automation-editor-shell automation-view-enter ${drag?.active ? "is-dragging" : ""}`}>
      <header className="automation-editor-header">
        <div className="automation-editor-header-left">
          <button
            type="button"
            className="secondary-button automation-icon-button"
            aria-label={t("automation.actions.back")}
            onClick={onBack}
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

          <input
            type="text"
            className="automation-title-input"
            value={draft.name}
            maxLength={80}
            aria-label={t("automation.editor.namePlaceholder")}
            placeholder={t("automation.editor.namePlaceholder")}
            onChange={(e) => mutateDraft((prev) => ({ ...prev, name: e.target.value }))}
          />
        </div>

        <div className="automation-editor-header-actions">
          <div className="automation-card-toggle">
            <PreferenceToggle
              title={t("automation.editor.enabled")}
              hideLabel
              checked={draft.enabled}
              disabled={false}
              onChange={(checked) => mutateDraft((prev) => ({ ...prev, enabled: checked }))}
            />
          </div>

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
            className={`secondary-button automation-compact-button ${historyOpen ? "is-active" : ""}`}
            onClick={() => void openHistory()}
          >
            <History size={14} aria-hidden="true" />
            <span>{t("automation.actions.history")}</span>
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

      <div className={`motion-reveal ${simOpen ? "open" : ""}`} aria-hidden={!simOpen}>
        <div className="motion-reveal-clip">
          <section className="automation-sim-bar" aria-label={t("automation.simulator.title")}>
            <div className="automation-sim-fields">
              <label className="field automation-sim-field-wide">
                <span>{t("automation.fields.world_name")}</span>
                <input
                  type="text"
                  className="automation-text-input"
                  value={simWorld}
                  placeholder="JP Tutorial 雑談"
                  onChange={(e) => setSimWorld(e.target.value)}
                />
              </label>
              <div className="field">
                <span>{t("automation.fields.muted")}</span>
                <div className="theme-toggle-group automation-segmented-compact" role="group">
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
                </div>
              </div>
              <div className="field">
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
            <div className="automation-sim-actions">
              <button
                type="button"
                className="primary-button automation-compact-button"
                disabled={simRunning}
                onClick={() => void handleSimulate()}
              >
                <Play size={14} aria-hidden="true" />
                <span>{t("automation.simulator.run")}</span>
              </button>
              {simResult && (
                <button
                  type="button"
                  className="secondary-button automation-compact-button"
                  onClick={() => setSimResult(null)}
                >
                  {t("automation.simulator.clear")}
                </button>
              )}
            </div>
          </section>
        </div>
      </div>

      <div className="automation-editor-split">
        <div className="automation-canvas-pane">
          <div className="automation-canvas">
            <section className="automation-trigger-card">
              <div className="automation-trigger-row">
                <span className="automation-block-icon automation-accent-blue">
                  <Zap size={15} aria-hidden="true" />
                </span>
                <span className="automation-sentence-text">{t("automation.editor.when")}</span>
                <div className="automation-dropdown-inline automation-dropdown-trigger-select">
                  <DropdownField
                    label={t("automation.editor.when")}
                    value={draft.definition.trigger.type}
                    options={triggerOptions}
                    compact
                    floating
                    floatingWidth={240}
                    onChange={(value) =>
                      mutateDraft((prev) => ({
                        ...prev,
                        definition: {
                          ...prev.definition,
                          trigger: {
                            ...prev.definition.trigger,
                            type: value as TriggerType,
                          },
                        },
                      }))
                    }
                  />
                </div>
              </div>
              <div className="automation-trigger-meta">
                <div className="automation-meta-pill">
                  <span>{t("automation.editor.cooldownMs")}</span>
                  <NumericStepperInput
                    label={t("automation.editor.cooldownMs")}
                    value={draft.definition.trigger.cooldown_ms}
                    min={0}
                    max={300000}
                    step={500}
                    unit="ms"
                    onChange={(cooldown_ms) =>
                      mutateDraft((prev) => ({
                        ...prev,
                        definition: {
                          ...prev.definition,
                          trigger: {
                            ...prev.definition.trigger,
                            cooldown_ms,
                          },
                        },
                      }))
                    }
                  />
                </div>
                <div className="automation-meta-pill">
                  <PreferenceToggle
                    title={t("automation.editor.stopPropagation")}
                    hideLabel
                    checked={draft.definition.trigger.stop_propagation_on_match}
                    disabled={false}
                    onChange={(checked) =>
                      mutateDraft((prev) => ({
                        ...prev,
                        definition: {
                          ...prev.definition,
                          trigger: {
                            ...prev.definition.trigger,
                            stop_propagation_on_match: checked,
                          },
                        },
                      }))
                    }
                  />
                  <span>{t("automation.editor.stopPropagation")}</span>
                </div>
              </div>
            </section>

            <div className="automation-connector" aria-hidden="true" />

            <BlockStack
              containerId="root"
              blocks={draft.definition.blocks}
              presets={presets}
              glossarySources={glossarySources}
              dropTarget={dropTarget}
              draggedBlockId={drag?.active ? drag.blockId : undefined}
              traceByBlockId={traceByBlockId}
              onStartDrag={startExistingDrag}
              onUpdateBlock={(id, updater) => mutateBlocks((blocks) => updateBlock(blocks, id, updater))}
              onDeleteBlock={(id) => mutateBlocks((blocks) => removeBlock(blocks, id).blocks)}
              onDuplicateBlock={(id) => mutateBlocks((blocks) => duplicateBlock(blocks, id))}
              onNudgeBlock={(id, dir) => mutateBlocks((blocks) => nudgeBlock(blocks, id, dir))}
              onQuickAdd={(containerId, blockType) =>
                mutateBlocks((blocks) =>
                  insertBlockAt(
                    blocks,
                    { containerId, index: 999 },
                    createDefaultBlock(blockType, defaultPresetId, defaultGlossaryId),
                  ),
                )
              }
            />
          </div>
        </div>

        <aside className="automation-library" aria-label={t("automation.library.title")}>
          <div className="automation-library-search">
            <Search size={14} aria-hidden="true" />
            <input
              type="text"
              value={libraryQuery}
              placeholder={t("automation.library.searchPlaceholder")}
              onChange={(e) => setLibraryQuery(e.target.value)}
            />
          </div>
          <p className="automation-library-hint">{t("automation.library.dragHint")}</p>

          {(["logic", "language", "output"] as const).map((group) => {
            const items = filteredLibrary.filter((item) => item.group === group);
            if (items.length === 0) return null;
            return (
              <div key={group} className="automation-library-group">
                <h4>{t(`automation.library.groups.${group}`)}</h4>
                <div className="automation-library-list">
                  {items.map((item) => (
                    <div
                      key={item.type}
                      className="automation-library-item"
                      onPointerDown={(event) => startLibraryDrag(item, event)}
                    >
                      <span className={`automation-block-icon automation-accent-${item.accent}`}>
                        {item.icon}
                      </span>
                      <div className="automation-library-item-text">
                        <strong>{t(`automation.blocks.${item.type}.title`)}</strong>
                        <span>{t(`automation.blocks.${item.type}.description`)}</span>
                      </div>
                      <button
                        type="button"
                        className="automation-library-add-btn"
                        aria-label={t("automation.actions.addBlock")}
                        onPointerDown={(e) => e.stopPropagation()}
                        onClick={() =>
                          mutateBlocks((blocks) => [
                            ...blocks,
                            createDefaultBlock(item.type, defaultPresetId, defaultGlossaryId),
                          ])
                        }
                      >
                        <Plus size={14} aria-hidden="true" />
                      </button>
                    </div>
                  ))}
                </div>
              </div>
            );
          })}
        </aside>

        {historyPresence.mounted && (
          <>
            <button
              type="button"
              className={`automation-drawer-scrim ${historyPresence.closing ? "closing" : ""}`}
              aria-label={t("common.close")}
              onClick={() => setHistoryOpen(false)}
            />
            <aside
              className={`automation-history-drawer ${historyPresence.closing ? "closing" : ""}`}
              aria-label={t("automation.actions.history")}
            >
              <div className="automation-history-header">
                <h4>{t("automation.actions.history")}</h4>
                <button
                  type="button"
                  className="secondary-button automation-icon-button"
                  aria-label={t("common.close")}
                  onClick={() => setHistoryOpen(false)}
                >
                  <X size={15} />
                </button>
              </div>
              {runs.length === 0 ? (
                <EmptyState message={t("automation.history.empty")} />
              ) : (
                <ul className="automation-history-list">
                  {runs.map((run) => (
                    <li key={run.id} className="automation-history-item">
                      <div className="automation-history-item-head">
                        <span className={`automation-status-pill status-${run.status}`}>
                          {t(`automation.status.${run.status}`)}
                        </span>
                        <time>{new Date(run.started_at).toLocaleTimeString()}</time>
                      </div>
                      <div className="automation-history-item-meta">
                        <span>{t(`automation.triggers.${run.trigger_type}`)}</span>
                        {run.context.world_name && <span>· {run.context.world_name}</span>}
                      </div>
                      {run.error && <p className="automation-history-error">{run.error}</p>}
                    </li>
                  ))}
                </ul>
              )}
            </aside>
          </>
        )}
      </div>

      {drag?.active && (
        <div
          className="automation-drag-ghost"
          style={{ left: drag.x + 12, top: drag.y + 12 }}
          aria-hidden="true"
        >
          <GripVertical size={14} />
          <span>{drag.label}</span>
        </div>
      )}
    </div>
  );
}

function BlockStack({
  containerId,
  blocks,
  presets,
  glossarySources,
  dropTarget,
  draggedBlockId,
  traceByBlockId,
  onStartDrag,
  onUpdateBlock,
  onDeleteBlock,
  onDuplicateBlock,
  onNudgeBlock,
  onQuickAdd,
}: {
  containerId: string;
  blocks: AutomationBlock[];
  presets: LanguagePreset[];
  glossarySources: GlossarySource[];
  dropTarget: DropTarget | null;
  draggedBlockId?: string;
  traceByBlockId: Map<string, BlockTrace>;
  onStartDrag: (block: AutomationBlock, event: ReactPointerEvent) => void;
  onUpdateBlock: (id: string, updater: (block: AutomationBlock) => AutomationBlock) => void;
  onDeleteBlock: (id: string) => void;
  onDuplicateBlock: (id: string) => void;
  onNudgeBlock: (id: string, dir: -1 | 1) => void;
  onQuickAdd: (containerId: string, type: AutomationBlockType) => void;
}) {
  const { t } = useTranslation();
  const isTargetContainer = dropTarget?.containerId === containerId;
  const visibleBlocks = blocks.filter((b) => b.id !== draggedBlockId);
  const blockIds = useMemo(() => blocks.map((b) => b.id), [blocks]);
  const listMotion = useAnimatedList(blockIds, true);

  return (
    <div
      ref={listMotion.bindContainerRef}
      className={`automation-block-stack ${containerId !== "root" ? "nested" : ""} ${isTargetContainer ? "is-drop-active" : ""}`}
      data-drop-container={containerId}
    >
      {visibleBlocks.length === 0 && (
        <div className="automation-drop-empty">
          <span>{t(containerId === "root" ? "automation.editor.emptyCanvas" : "automation.editor.emptyBranch")}</span>
          {containerId !== "root" && (
            <button
              type="button"
              className="automation-inline-add-btn"
              onClick={() => onQuickAdd(containerId, "set_language_override")}
            >
              <Plus size={12} />
              <span>{t("automation.blocks.set_language_override.title")}</span>
            </button>
          )}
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
              draggedBlockId={draggedBlockId}
              trace={trace}
              traceByBlockId={traceByBlockId}
              onStartDrag={onStartDrag}
              onUpdateBlock={onUpdateBlock}
              onDeleteBlock={(id) => listMotion.scheduleRemove(id, () => onDeleteBlock(id))}
              onDuplicateBlock={onDuplicateBlock}
              onNudgeBlock={onNudgeBlock}
              onQuickAdd={onQuickAdd}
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
  draggedBlockId,
  trace,
  traceByBlockId,
  onStartDrag,
  onUpdateBlock,
  onDeleteBlock,
  onDuplicateBlock,
  onNudgeBlock,
  onQuickAdd,
}: {
  block: AutomationBlock;
  presets: LanguagePreset[];
  glossarySources: GlossarySource[];
  dropTarget: DropTarget | null;
  draggedBlockId?: string;
  trace?: BlockTrace;
  traceByBlockId: Map<string, BlockTrace>;
  onStartDrag: (block: AutomationBlock, event: ReactPointerEvent) => void;
  onUpdateBlock: (id: string, updater: (block: AutomationBlock) => AutomationBlock) => void;
  onDeleteBlock: (id: string) => void;
  onDuplicateBlock: (id: string) => void;
  onNudgeBlock: (id: string, dir: -1 | 1) => void;
  onQuickAdd: (containerId: string, type: AutomationBlockType) => void;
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
            <span className={`automation-trace-badge trace-${trace.status}`} title={trace.detail}>
              {t(`automation.trace.${trace.status}`)}
            </span>
          )}
          <div className="automation-block-hover-tools">
            <button
              type="button"
              className="automation-block-tool"
              title={t("automation.actions.moveUp")}
              onClick={() => onNudgeBlock(block.id, -1)}
            >
              <ArrowUp size={13} />
            </button>
            <button
              type="button"
              className="automation-block-tool"
              title={t("automation.actions.moveDown")}
              onClick={() => onNudgeBlock(block.id, 1)}
            >
              <ArrowDown size={13} />
            </button>
            <button
              type="button"
              className={`automation-block-tool ${block.disabled ? "active" : ""}`}
              title={t("automation.actions.toggleBlock")}
              onClick={() => onUpdateBlock(block.id, (b) => ({ ...b, disabled: !b.disabled }))}
            >
              <EyeOff size={13} />
            </button>
            <button
              type="button"
              className="automation-block-tool"
              title={t("automation.actions.duplicate")}
              onClick={() => onDuplicateBlock(block.id)}
            >
              <Copy size={13} />
            </button>
            <button
              type="button"
              className="automation-block-tool danger"
              title={t("common.delete")}
              onClick={() => onDeleteBlock(block.id)}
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
            draggedBlockId={draggedBlockId}
            traceByBlockId={traceByBlockId}
            onStartDrag={onStartDrag}
            onUpdateBlock={onUpdateBlock}
            onDeleteBlock={onDeleteBlock}
            onDuplicateBlock={onDuplicateBlock}
            onNudgeBlock={onNudgeBlock}
            onQuickAdd={onQuickAdd}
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
          <div className="automation-pill-sentence">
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
            {presets.length === 0 && (
              <span className="automation-inline-note">{t("automation.blocks.apply_language_preset.noPresets")}</span>
            )}
          </div>
        )}

        {block.type === "set_language_override" && (
          <div className="automation-override-grid">
            <div className="field">
              <span>{t("automation.override.translationMode")}</span>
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
              <span>{t("automation.override.speakerTarget")}</span>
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
              <span>{t("automation.override.micTarget")}</span>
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
              <span>{t("automation.override.speakerAsr")}</span>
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
            <div className="theme-toggle-group automation-segmented-compact" role="group">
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
            </div>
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
            <div className="theme-toggle-group automation-segmented-compact" role="group">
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
            </div>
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
            <div className="theme-toggle-group automation-segmented-compact" role="group">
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
            </div>
          </div>
        )}

        {block.type === "set_glossary_source_enabled" && (
          <div className="automation-pill-sentence">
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
            <div className="theme-toggle-group automation-segmented-compact" role="group">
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
            </div>
            {glossarySources.length === 0 && (
              <span className="automation-inline-note">
                {t("automation.blocks.set_glossary_source_enabled.noSources")}
              </span>
            )}
          </div>
        )}

        {block.type === "send_osc_parameter" && (
          <div className="automation-pill-sentence">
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
              <div className="theme-toggle-group automation-segmented-compact" role="group">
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
              </div>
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
            <div className="theme-toggle-group automation-segmented-compact" role="group">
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
            </div>
          </div>
        )}

        {block.type === "notify" && (
          <div className="automation-pill-sentence">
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
            <input
              type="text"
              className="automation-text-input wide"
              maxLength={280}
              value={block.message}
              placeholder={t("automation.blocks.notify.placeholder")}
              onChange={(e) =>
                onUpdateBlock(block.id, (b) =>
                  b.type === "notify" ? { ...b, message: e.target.value } : b,
                )
              }
            />
          </div>
        )}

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
  draggedBlockId,
  traceByBlockId,
  onStartDrag,
  onUpdateBlock,
  onDeleteBlock,
  onDuplicateBlock,
  onNudgeBlock,
  onQuickAdd,
}: {
  block: Extract<AutomationBlock, { type: "if_else" }>;
  presets: LanguagePreset[];
  glossarySources: GlossarySource[];
  dropTarget: DropTarget | null;
  draggedBlockId?: string;
  traceByBlockId: Map<string, BlockTrace>;
  onStartDrag: (block: AutomationBlock, event: ReactPointerEvent) => void;
  onUpdateBlock: (id: string, updater: (block: AutomationBlock) => AutomationBlock) => void;
  onDeleteBlock: (id: string) => void;
  onDuplicateBlock: (id: string) => void;
  onNudgeBlock: (id: string, dir: -1 | 1) => void;
  onQuickAdd: (containerId: string, type: AutomationBlockType) => void;
}) {
  const { t } = useTranslation();

  const combinatorOptions = useMemo<DropdownOption[]>(
    () => [
      { value: "any", label: t("automation.conditions.any") },
      { value: "all", label: t("automation.conditions.all") },
    ],
    [t],
  );

  const fieldOptions = useMemo<DropdownOption[]>(
    () => CONDITION_FIELDS.map((field) => ({ value: field, label: t(`automation.fields.${field}`) })),
    [t],
  );

  const presetOptions = useMemo<DropdownOption[]>(
    () => presets.map((preset) => ({ value: preset.id, label: preset.name })),
    [presets],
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
        <button
          type="button"
          className="automation-inline-add-btn"
          onClick={() =>
            onUpdateBlock(block.id, (b) =>
              b.type === "if_else"
                ? { ...b, conditions: [...b.conditions, createDefaultCondition()] }
                : b,
            )
          }
        >
          <Plus size={12} aria-hidden="true" />
          <span>{t("automation.conditions.add")}</span>
        </button>
      </div>

      <div className="automation-condition-list">
        {block.conditions.map((cond, index) => {
          const ops = operatorsForField(cond.field);
          const opOptions: DropdownOption[] = ops.map((op) => ({
            value: op,
            label: t(`automation.operators.${op}`),
          }));
          const needsValue = cond.operator !== "is_empty"
            && cond.operator !== "is_true"
            && cond.operator !== "is_false";
          const isNumeric = cond.field === "member_count" || cond.field === "current_hour";
          const isPreset = cond.field === "active_preset_id";
          const rawText = Array.isArray(cond.value)
            ? cond.value.join(", ")
            : cond.value === null || cond.value === undefined
              ? ""
              : String(cond.value);

          return (
            <div key={index} className="automation-condition-row">
              <div className="automation-dropdown-inline">
                <DropdownField
                  label={t("automation.fields.world_name")}
                  value={cond.field}
                  options={fieldOptions}
                  compact
                  floating
                  floatingWidth={180}
                  onChange={(value) => {
                    const field = value as ConditionField;
                    const nextOps = operatorsForField(field);
                    const operator = nextOps.includes(cond.operator) ? cond.operator : nextOps[0];
                    updateCondition(index, { ...cond, field, operator });
                  }}
                />
              </div>

              <div className="automation-dropdown-inline">
                <DropdownField
                  label={t("automation.conditions.matchPrefix")}
                  value={cond.operator}
                  options={opOptions}
                  compact
                  floating
                  floatingWidth={170}
                  onChange={(value) =>
                    updateCondition(index, { ...cond, operator: value as ConditionOperator })
                  }
                />
              </div>

              {needsValue && (
                isPreset ? (
                  <div className="automation-dropdown-inline">
                    <DropdownField
                      label={t("automation.fields.active_preset_id")}
                      value={rawText}
                      placeholder={t("automation.blocks.apply_language_preset.selectPlaceholder")}
                      options={presetOptions}
                      compact
                      floating
                      floatingWidth={200}
                      onChange={(value) => updateCondition(index, { ...cond, value })}
                    />
                  </div>
                ) : isNumeric ? (
                  <NumericStepperInput
                    label={t(`automation.fields.${cond.field}`)}
                    value={Number(rawText) || 0}
                    min={0}
                    max={cond.field === "current_hour" ? 23 : 200}
                    step={1}
                    onChange={(value) => updateCondition(index, { ...cond, value })}
                  />
                ) : (
                  <input
                    type="text"
                    className="automation-text-input wide"
                    placeholder={
                      cond.operator === "contains_any"
                        ? t("automation.conditions.listPlaceholder")
                        : t("automation.conditions.valuePlaceholder")
                    }
                    value={rawText}
                    onChange={(e) => {
                      const val = e.target.value;
                      updateCondition(index, {
                        ...cond,
                        value: cond.operator === "contains_any"
                          ? val.split(/[,，]/).map((part) => part.trim()).filter(Boolean)
                          : val,
                      });
                    }}
                  />
                )
              )}

              {needsValue && !isNumeric && !isPreset && (
                <button
                  type="button"
                  className={`automation-case-btn ${cond.case_sensitive ? "active" : ""}`}
                  title={t("automation.conditions.caseSensitive")}
                  onClick={() => updateCondition(index, { ...cond, case_sensitive: !cond.case_sensitive })}
                >
                  Aa
                </button>
              )}

              {block.conditions.length > 1 && (
                <button
                  type="button"
                  className="automation-block-tool danger"
                  aria-label={t("common.delete")}
                  onClick={() => removeCondition(index)}
                >
                  <X size={13} />
                </button>
              )}
            </div>
          );
        })}
      </div>

      <div className="automation-branch-section">
        <div className="automation-branch-label">{t("automation.conditions.thenLabel")}</div>
        <BlockStack
          containerId={`${block.id}:then`}
          blocks={block.then_blocks}
          presets={presets}
          glossarySources={glossarySources}
          dropTarget={dropTarget}
          draggedBlockId={draggedBlockId}
          traceByBlockId={traceByBlockId}
          onStartDrag={onStartDrag}
          onUpdateBlock={onUpdateBlock}
          onDeleteBlock={onDeleteBlock}
          onDuplicateBlock={onDuplicateBlock}
          onNudgeBlock={onNudgeBlock}
          onQuickAdd={onQuickAdd}
        />
      </div>

      <div className="automation-branch-section else-branch">
        <div className="automation-branch-label">{t("automation.conditions.elseLabel")}</div>
        <BlockStack
          containerId={`${block.id}:else`}
          blocks={block.else_blocks}
          presets={presets}
          glossarySources={glossarySources}
          dropTarget={dropTarget}
          draggedBlockId={draggedBlockId}
          traceByBlockId={traceByBlockId}
          onStartDrag={onStartDrag}
          onUpdateBlock={onUpdateBlock}
          onDeleteBlock={onDeleteBlock}
          onDuplicateBlock={onDuplicateBlock}
          onNudgeBlock={onNudgeBlock}
          onQuickAdd={onQuickAdd}
        />
      </div>
    </div>
  );
}
