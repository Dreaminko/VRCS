import {
  ArrowDown,
  ArrowUp,
  BellRing,
  Copy,
  Globe,
  Hand,
  Languages,
  LoaderCircle,
  Mic,
  Pause,
  Play,
  Plus,
  RefreshCw,
  Trash2,
  Undo2,
  Workflow,
} from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { sameLanguageSession, useHealthSelector } from "../../core-client/health-store";
import type { Health } from "../../core-client/types";
import { useAnimatedList } from "../../shared/hooks/use-animated-list";
import {
  makeAutomationWristMenuItemId,
  type GlossarySource,
  type LanguagePreset,
  type VrOverlayWristMenuItemId,
} from "../../shared/protocol/settings";
import { EmptyState } from "../../shared/ui/EmptyState";
import { PreferenceToggle } from "../../shared/ui/FormControls";
import { InlineAlert } from "../../shared/ui/InlineAlert";
import { restoreListItemAtIndex } from "../../shared/ui/undo-list";
import { useUndoToast } from "../../shared/ui/UndoToast";
import {
  normalizeFlows,
} from "../block-tree";
import { AUTOMATION_TEMPLATES, type AutomationTemplate } from "../templates";
import type { AutomationRule } from "../types";
import { useAutomationWorkspace } from "../useAutomationWorkspace";
import { AutomationEditor, renderAutomationIcon } from "./AutomationEditor";

const MAX_WRIST_MENU_ITEMS = 10;
const FALLBACK_WRIST_MENU_ITEMS: readonly VrOverlayWristMenuItemId[] = [
  "wrist",
  "headset",
  "osc",
  "ocr_gesture",
  "players",
  "network_capture",
  "capture",
  "settings",
];

export function AutomationWorkspace({
  active,
  presets,
  glossarySources = [],
  health,
  vrOverlayEnabled = false,
  wristMenuItems,
  onUpdateWristMenuItems,
  onDirtyChange,
}: {
  active: boolean;
  presets: LanguagePreset[];
  glossarySources?: GlossarySource[];
  health?: Health | null;
  vrOverlayEnabled?: boolean;
  wristMenuItems?: readonly VrOverlayWristMenuItemId[];
  onUpdateWristMenuItems?: (items: VrOverlayWristMenuItemId[]) => Promise<void>;
  onDirtyChange?: (dirty: boolean) => void;
}) {
  const { t } = useTranslation();
  const ws = useAutomationWorkspace(active);
  const liveHealth = useHealthSelector(
    (current) => (health === undefined ? {
      worldName: current?.room_context?.world_name,
      muted: current?.vrchat_mute_sync?.muted,
      languageSession: current?.language_session,
    } : null),
    (previous, next) => {
      if (previous === next) return true;
      if (!previous || !next) return false;
      return (
        previous.worldName === next.worldName
        && previous.muted === next.muted
        && sameLanguageSession(previous.languageSession, next.languageSession)
      );
    },
  );
  const { showUndoToast } = useUndoToast();
  const [editingId, setEditingId] = useState<string | null>(null);
  const [busyId, setBusyId] = useState<string | null>(null);
  const [wristBusyId, setWristBusyId] = useState<string | null>(null);
  const [creating, setCreating] = useState(false);
  const [reordering, setReordering] = useState(false);
  const [togglingPaused, setTogglingPaused] = useState(false);
  const [undoingLast, setUndoingLast] = useState(false);
  const [duplicatingIds, setDuplicatingIds] = useState<Set<string>>(() => new Set());
  const [deletingIds, setDeletingIds] = useState<Set<string>>(() => new Set());
  const [togglingIds, setTogglingIds] = useState<Set<string>>(() => new Set());
  const busyIdRef = useRef<string | null>(null);
  const wristBusyIdRef = useRef<string | null>(null);
  const creatingRef = useRef(false);
  const reorderingRef = useRef(false);
  const togglingPausedRef = useRef(false);
  const undoingLastRef = useRef(false);
  const duplicatingIdsRef = useRef<Set<string>>(new Set());
  const deletingIdsRef = useRef<Set<string>>(new Set());
  const togglingIdsRef = useRef<Set<string>>(new Set());

  const effectiveWristItems = useMemo<VrOverlayWristMenuItemId[]>(
    () => (wristMenuItems && wristMenuItems.length > 0 ? [...wristMenuItems] : [...FALLBACK_WRIST_MENU_ITEMS]),
    [wristMenuItems],
  );
  const rulesRef = useRef(ws.rules);
  rulesRef.current = ws.rules;
  const effectiveWristItemsRef = useRef(effectiveWristItems);
  effectiveWristItemsRef.current = effectiveWristItems;
  const onUpdateWristMenuItemsRef = useRef(onUpdateWristMenuItems);
  onUpdateWristMenuItemsRef.current = onUpdateWristMenuItems;
  const wristMenuFull = effectiveWristItems.length >= MAX_WRIST_MENU_ITEMS;

  const isPinnedToWristMenu = (ruleId: string) =>
    effectiveWristItems.includes(makeAutomationWristMenuItemId(ruleId));

  const handleToggleWristMenu = async (ruleId: string) => {
    if (!onUpdateWristMenuItems || wristBusyIdRef.current === ruleId) return;
    const itemId = makeAutomationWristMenuItemId(ruleId);
    const pinned = effectiveWristItems.includes(itemId);
    if (pinned && effectiveWristItems.length <= 1) return;
    if (!pinned && effectiveWristItems.length >= MAX_WRIST_MENU_ITEMS) return;
    const next = pinned
      ? effectiveWristItems.filter((item) => item !== itemId)
      : [...effectiveWristItems, itemId];
    wristBusyIdRef.current = ruleId;
    setWristBusyId(ruleId);
    try {
      ws.clearError();
      await onUpdateWristMenuItems(next);
    } catch (reason) {
      ws.reportError(reason);
    } finally {
      wristBusyIdRef.current = null;
      setWristBusyId(null);
    }
  };

  const handleDeleteRule = async (ruleId: string) => {
    const latestRules = rulesRef.current;
    const removedIndex = latestRules.findIndex((item) => item.id === ruleId);
    if (removedIndex === -1) {
      deletingIdsRef.current.delete(ruleId);
      setDeletingIds(new Set(deletingIdsRef.current));
      return;
    }
    const removedRule = structuredClone(latestRules[removedIndex]);
    const itemId = makeAutomationWristMenuItemId(ruleId);
    const latestWristItems = effectiveWristItemsRef.current;
    const removedWristIndex = latestWristItems.indexOf(itemId);
    const wasPinned = removedWristIndex !== -1;

    try {
      await ws.deleteRule(ruleId);
    } catch {
      return;
    } finally {
      deletingIdsRef.current.delete(ruleId);
      setDeletingIds(new Set(deletingIdsRef.current));
    }

    const updateWrist = onUpdateWristMenuItemsRef.current;
    if (wasPinned && updateWrist && latestWristItems.length > 1) {
      try {
        await updateWrist(latestWristItems.filter((item) => item !== itemId));
      } catch (reason) {
        ws.reportError(reason);
      }
    }

    showUndoToast({
      message: t("automation.toast.ruleDeleted", { name: removedRule.name }),
      onUndo: async () => {
        const restored = await ws.createRule({
          name: removedRule.name,
          icon: removedRule.icon,
          color: removedRule.color,
          enabled: removedRule.enabled,
          definition: structuredClone(removedRule.definition),
        });
        const currentIds = rulesRef.current
          .map((item) => item.id)
          .filter((id) => id !== restored.id);
        const insertAt = Math.min(Math.max(0, removedIndex), currentIds.length);
        currentIds.splice(insertAt, 0, restored.id);
        if (currentIds.length > 1) {
          try {
            await ws.reorderRules(currentIds);
          } catch {
            // Reorder rollback and error reporting are handled by useAutomationWorkspace.
          }
        }
        const latestUpdateWrist = onUpdateWristMenuItemsRef.current;
        if (wasPinned && latestUpdateWrist) {
          const restoredItemId = makeAutomationWristMenuItemId(restored.id);
          const nextWristItems = restoreListItemAtIndex(
            effectiveWristItemsRef.current,
            restoredItemId,
            removedWristIndex,
            (item) => item === restoredItemId,
            MAX_WRIST_MENU_ITEMS,
          );
          if (nextWristItems !== effectiveWristItemsRef.current) {
            try {
              await latestUpdateWrist(nextWristItems);
            } catch (reason) {
              ws.reportError(reason);
            }
          }
        }
      },
    });
  };

  const requestDeleteRule = (ruleId: string) => {
    if (deletingIdsRef.current.has(ruleId)) return;
    deletingIdsRef.current.add(ruleId);
    setDeletingIds(new Set(deletingIdsRef.current));
    ruleListMotion.scheduleRemove(ruleId, () => {
      void handleDeleteRule(ruleId);
    });
  };

  const editingRule = editingId ? ws.rules.find((r) => r.id === editingId) ?? null : null;
  const ruleIds = useMemo(() => ws.rules.map((r) => r.id), [ws.rules]);
  const ruleListMotion = useAnimatedList(ruleIds, !editingRule);

  useEffect(() => {
    if (!editingRule) {
      onDirtyChange?.(false);
    }
  }, [editingRule, onDirtyChange]);

  useEffect(() => () => {
    onDirtyChange?.(false);
  }, [onDirtyChange]);

  const handleCreateBlank = async () => {
    if (creatingRef.current) return;
    creatingRef.current = true;
    setCreating(true);
    try {
      const created = await ws.createRule({
        name: t("automation.defaults.newName"),
        icon: "workflow",
        color: "blue",
        enabled: true,
        definition: {
          format_version: 1,
          trigger: {
            type: "condition.matched",
            cooldown_ms: 1500,
            stop_propagation_on_match: false,
            combinator: "all",
            conditions: [],
          },
          blocks: [],
          flows: [],
        },
      });
      setEditingId(created.id);
    } catch {
      // Error state is recorded by useAutomationWorkspace.
    } finally {
      creatingRef.current = false;
      setCreating(false);
    }
  };

  const handleCreateFromTemplate = async (template: AutomationTemplate) => {
    if (creatingRef.current) return;
    creatingRef.current = true;
    setCreating(true);
    try {
      const created = await ws.createRule(template.build(presets, t));
      setEditingId(created.id);
    } catch {
      // Error state is recorded by useAutomationWorkspace.
    } finally {
      creatingRef.current = false;
      setCreating(false);
    }
  };

  const handleDuplicate = async (rule: AutomationRule) => {
    if (duplicatingIdsRef.current.has(rule.id)) return;
    duplicatingIdsRef.current.add(rule.id);
    setDuplicatingIds(new Set(duplicatingIdsRef.current));
    try {
      await ws.createRule({
        name: `${rule.name} (${t("automation.actions.copySuffix")})`,
        icon: rule.icon,
        color: rule.color,
        enabled: false,
        definition: structuredClone(rule.definition),
      });
    } catch {
      // Error state is recorded by useAutomationWorkspace.
    } finally {
      duplicatingIdsRef.current.delete(rule.id);
      setDuplicatingIds(new Set(duplicatingIdsRef.current));
    }
  };

  const handleReorder = async (index: number, delta: -1 | 1) => {
    if (reorderingRef.current) return;
    const nextIndex = index + delta;
    if (nextIndex < 0 || nextIndex >= ws.rules.length) return;
    const ids = ws.rules.map((r) => r.id);
    const [moved] = ids.splice(index, 1);
    ids.splice(nextIndex, 0, moved);
    reorderingRef.current = true;
    setReordering(true);
    try {
      await ws.reorderRules(ids);
    } catch {
      // Rollback and error state are handled by useAutomationWorkspace.
    } finally {
      reorderingRef.current = false;
      setReordering(false);
    }
  };

  const handleTogglePaused = async () => {
    if (togglingPausedRef.current) return;
    togglingPausedRef.current = true;
    setTogglingPaused(true);
    try {
      await ws.togglePaused(!ws.paused);
    } catch {
      // Error state is recorded by useAutomationWorkspace.
    } finally {
      togglingPausedRef.current = false;
      setTogglingPaused(false);
    }
  };

  const handleUndoLast = async () => {
    if (undoingLastRef.current) return;
    undoingLastRef.current = true;
    setUndoingLast(true);
    try {
      await ws.undoLast();
    } catch {
      // Error state is recorded by useAutomationWorkspace.
    } finally {
      undoingLastRef.current = false;
      setUndoingLast(false);
    }
  };

  const handleToggleRule = async (ruleId: string, checked: boolean) => {
    if (togglingIdsRef.current.has(ruleId)) return;
    togglingIdsRef.current.add(ruleId);
    setTogglingIds(new Set(togglingIdsRef.current));
    try {
      await ws.toggleRule(ruleId, checked);
    } catch {
      // Rollback and error state are handled by useAutomationWorkspace.
    } finally {
      togglingIdsRef.current.delete(ruleId);
      setTogglingIds(new Set(togglingIdsRef.current));
    }
  };

  const handleRunRuleNow = async (ruleId: string) => {
    if (busyIdRef.current === ruleId) return;
    busyIdRef.current = ruleId;
    setBusyId(ruleId);
    try {
      await ws.runRuleNow(ruleId);
    } catch {
      // Error state is recorded by useAutomationWorkspace.
    } finally {
      busyIdRef.current = null;
      setBusyId(null);
    }
  };

  if (editingRule) {
    const pinned = isPinnedToWristMenu(editingRule.id);
    return (
      <AutomationEditor
        key={editingRule.id}
        rule={editingRule}
        presets={presets}
        glossarySources={glossarySources}
        liveContext={ws.context}
        vrOverlayEnabled={vrOverlayEnabled && Boolean(onUpdateWristMenuItems)}
        pinnedToWristMenu={pinned}
        wristMenuFull={wristMenuFull}
        wristMenuBusy={wristBusyId === editingRule.id}
        canUnpinWristMenu={effectiveWristItems.length > 1}
        onToggleWristMenu={() => void handleToggleWristMenu(editingRule.id)}
        onDirtyChange={onDirtyChange}
        onBack={() => setEditingId(null)}
        onSave={ws.updateRule}
        onRunNow={ws.runRuleNow}
        onTest={ws.testRule}
        onLoadRuns={ws.loadRuns}
      />
    );
  }

  const worldName = (health !== undefined ? health?.room_context?.world_name : liveHealth?.worldName)
    ?? ws.context?.world_name;
  const worldRegion = ws.context?.world_region;
  const muted = (health !== undefined ? health?.vrchat_mute_sync?.muted : liveHealth?.muted)
    ?? ws.context?.muted;
  const session = health !== undefined ? health?.language_session : liveHealth?.languageSession;
  const sessionLabel = !session || session.kind === "global"
    ? t("automation.context.sessionGlobal")
    : session.kind === "preset"
      ? t("automation.context.sessionPreset", { name: session.preset_name })
      : t("automation.context.sessionOverride");
  const sessionOverridden = Boolean(session && session.kind !== "global");

  return (
    <div className="automation-surface">
      <header className="automation-surface-header">
        <div className="automation-surface-heading">
          <span className="automation-heading-icon" aria-hidden="true">
            <Workflow size={18} />
          </span>
          <h2 className="automation-page-title">{t("automation.title")}</h2>
        </div>

        <div className="automation-header-actions">
          {ws.undo && (
            <button
              type="button"
              className="secondary-button automation-compact-button automation-undo-btn"
              data-tooltip={t("automation.actions.undoLast", { name: ws.undo.automation_name })}
              disabled={undoingLast}
              onClick={() => void handleUndoLast()}
            >
              <Undo2 size={14} aria-hidden="true" />
              <span>{t("automation.actions.undoLast", { name: ws.undo.automation_name })}</span>
            </button>
          )}
          <button
            type="button"
            className={`secondary-button automation-compact-button ${ws.paused ? "is-warning" : ""}`}
            disabled={togglingPaused}
            onClick={() => void handleTogglePaused()}
          >
            {ws.paused ? <Play size={14} aria-hidden="true" /> : <Pause size={14} aria-hidden="true" />}
            <span>{t(ws.paused ? "automation.actions.resumeAll" : "automation.actions.pauseAll")}</span>
          </button>
          <button
            type="button"
            className="primary-button automation-compact-button"
            disabled={creating}
            onClick={() => void handleCreateBlank()}
          >
            <Plus size={15} aria-hidden="true" />
            <span>{t("automation.actions.new")}</span>
          </button>
        </div>
      </header>

      <section className="automation-context-bar" aria-label={t("automation.context.title")}>
        <div className="automation-context-items">
          <div className="automation-context-chip">
            <span className={`automation-status-dot ${worldName ? "is-live" : ""}`} aria-hidden="true" />
            <Globe size={13} aria-hidden="true" />
            <span className="automation-context-label">{t("automation.fields.world_name")}</span>
            <strong title={worldName || undefined}>{worldName || t("automation.context.none")}</strong>
            {worldRegion && <span className="automation-region-tag">{worldRegion.toUpperCase()}</span>}
          </div>
          <div className="automation-context-chip">
            <Mic size={13} aria-hidden="true" />
            <span className="automation-context-label">{t("automation.fields.muted")}</span>
            <strong>
              {muted === null || muted === undefined
                ? t("automation.context.unknown")
                : t(muted ? "automation.values.true" : "automation.values.false")}
            </strong>
          </div>
          <div className={`automation-context-chip ${sessionOverridden ? "is-accent" : ""}`}>
            <Languages size={13} aria-hidden="true" />
            <span className="automation-context-label">{t("automation.context.languageSession")}</span>
            <strong title={sessionLabel}>{sessionLabel}</strong>
          </div>
        </div>
        <button
          type="button"
          className="secondary-button automation-icon-button"
          aria-label={t("common.refresh")}
          onClick={() => void ws.refresh()}
        >
          <RefreshCw size={14} className={ws.loading ? "spinning" : ""} aria-hidden="true" />
        </button>
      </section>

      <div className="automation-surface-body">
        {ws.error && (
          <InlineAlert tone="error" compact onClose={ws.clearError}>
            {ws.error}
          </InlineAlert>
        )}

        <section className="automation-section">
          <div className="automation-section-head">
            <h3>{t("automation.gallery.myAutomations")}</h3>
            {ws.loaded && <span className="status-chip">{ws.rules.length}</span>}
          </div>

          {ws.rules.length === 0 ? (
            ws.loaded ? (
              <EmptyState
                className="automation-empty-state"
                icon={<Workflow size={22} />}
                message={t("automation.gallery.empty")}
                primaryAction={{
                  label: t("automation.actions.new"),
                  icon: <Plus size={14} aria-hidden="true" />,
                  disabled: creating,
                  onClick: () => void handleCreateBlank(),
                }}
              />
            ) : !ws.error ? (
              <div className="automation-loading-state" role="status">
                <LoaderCircle size={20} className="spinning" aria-hidden="true" />
                <p>{t("common.loading")}</p>
              </div>
            ) : null
          ) : (
            <div className="automation-card-grid" ref={ruleListMotion.bindContainerRef}>
              {ws.rules.map((rule, index) => {
                const removing = ruleListMotion.isRemoving(rule.id);
                const deleting = deletingIds.has(rule.id);
                const duplicating = duplicatingIds.has(rule.id);
                const toggling = togglingIds.has(rule.id);
                return (
                <article
                  key={rule.id}
                  ref={ruleListMotion.bindItemRef(rule.id)}
                  className={[
                    "automation-shortcut-card",
                    rule.enabled ? "" : "is-off",
                    removing ? "is-removing" : "",
                  ].filter(Boolean).join(" ")}
                >
                  <div className="automation-shortcut-card-top">
                    <button
                      type="button"
                      className="automation-shortcut-card-main"
                      disabled={removing || deleting}
                      onClick={() => setEditingId(rule.id)}
                    >
                      <span className={`automation-badge automation-accent-${rule.color}`}>
                        {renderAutomationIcon(rule.icon, 17)}
                      </span>
                      <div className="automation-shortcut-card-info">
                        <strong>{rule.name}</strong>
                        <div className="automation-card-meta-row">
                          {(() => {
                            const ruleFlows = normalizeFlows(rule.definition);
                            if (ruleFlows.length === 0) {
                              return (
                                <span className="automation-card-count">
                                  {t("automation.gallery.emptyCanvas")}
                                </span>
                              );
                            }
                            const labels = new Set<string>();
                            for (const f of ruleFlows) {
                              if (f.trigger.type !== "condition.matched") {
                                labels.add(t(`automation.triggers.${f.trigger.type}`));
                              } else if (f.trigger.conditions && f.trigger.conditions.length > 0) {
                                labels.add(t(`automation.fields.${f.trigger.conditions[0].field}`));
                              } else {
                                labels.add(t("automation.triggers.condition.matched"));
                              }
                            }
                            return (
                              <>
                                {Array.from(labels).map((label) => (
                                  <span key={label} className="automation-card-trigger-pill" title={label}>
                                    {label}
                                  </span>
                                ))}
                                {rule.definition.notify_on_success && (
                                  <span
                                    className="automation-card-notify-pill"
                                    data-tooltip={t("automation.editor.notifyOnSuccessEnabled")}
                                    aria-label={t("automation.editor.notifyOnSuccessEnabled")}
                                  >
                                    <BellRing size={11} aria-hidden="true" />
                                  </span>
                                )}
                              </>
                            );
                          })()}
                        </div>
                      </div>
                    </button>

                    <div className="automation-card-toggle">
                      <PreferenceToggle
                        title={t("automation.editor.enabled")}
                        hideLabel
                        checked={rule.enabled}
                        disabled={toggling || removing || deleting}
                        onChange={(checked) => void handleToggleRule(rule.id, checked)}
                      />
                    </div>
                  </div>

                  <div className="automation-shortcut-card-footer">
                    <button
                      type="button"
                      className="secondary-button automation-card-run-btn"
                      disabled={busyId === rule.id || removing || deleting}
                      onClick={() => void handleRunRuleNow(rule.id)}
                    >
                      <Play size={12} aria-hidden="true" />
                      <span>{t("automation.actions.runNow")}</span>
                    </button>
                    <div className="automation-card-tools">
                      {vrOverlayEnabled && onUpdateWristMenuItems && (() => {
                        const pinned = isPinnedToWristMenu(rule.id);
                        const disabled =
                          removing
                          || deleting
                          || wristBusyId === rule.id
                          || (pinned ? effectiveWristItems.length <= 1 : wristMenuFull);
                        const tooltip = pinned
                          ? t("automation.vrMenu.removeTooltip")
                          : wristMenuFull
                            ? t("automation.vrMenu.fullTooltip", { max: MAX_WRIST_MENU_ITEMS })
                            : t("automation.vrMenu.addTooltip");
                        return (
                          <button
                            type="button"
                            className={`automation-block-tool ${pinned ? "active" : ""}`}
                            disabled={disabled}
                            data-tooltip={tooltip}
                            aria-label={tooltip}
                            aria-pressed={pinned}
                            onClick={() => void handleToggleWristMenu(rule.id)}
                          >
                            <Hand size={13} />
                          </button>
                        );
                      })()}
                      <button
                        type="button"
                        className="automation-block-tool"
                        disabled={index === 0 || reordering || removing || deleting}
                        data-tooltip={t("automation.actions.moveUp")}
                        aria-label={t("automation.actions.moveUp")}
                        onClick={() => void handleReorder(index, -1)}
                      >
                        <ArrowUp size={13} />
                      </button>
                      <button
                        type="button"
                        className="automation-block-tool"
                        disabled={index === ws.rules.length - 1 || reordering || removing || deleting}
                        data-tooltip={t("automation.actions.moveDown")}
                        aria-label={t("automation.actions.moveDown")}
                        onClick={() => void handleReorder(index, 1)}
                      >
                        <ArrowDown size={13} />
                      </button>
                      <button
                        type="button"
                        className="automation-block-tool"
                        disabled={duplicating || removing || deleting}
                        data-tooltip={t("automation.actions.duplicate")}
                        aria-label={t("automation.actions.duplicate")}
                        onClick={() => void handleDuplicate(rule)}
                      >
                        <Copy size={13} />
                      </button>
                      <button
                        type="button"
                        className="automation-block-tool danger"
                        data-tooltip={t("common.delete")}
                        aria-label={t("common.delete")}
                        disabled={removing || deleting}
                        onClick={() => requestDeleteRule(rule.id)}
                      >
                        <Trash2 size={13} />
                      </button>
                    </div>
                  </div>
                </article>
                );
              })}
            </div>
          )}
        </section>

        <section className="automation-section">
          <div className="automation-section-head">
            <h3>{t("automation.gallery.templates")}</h3>
          </div>
          <div className="automation-template-grid">
            {AUTOMATION_TEMPLATES.map((tpl) => (
              <button
                key={tpl.id}
                type="button"
                className="automation-template-card"
                disabled={creating}
                onClick={() => void handleCreateFromTemplate(tpl)}
              >
                <span className={`automation-badge automation-accent-${tpl.color}`}>
                  {renderAutomationIcon(tpl.icon, 16)}
                </span>
                <div className="automation-template-text">
                  <strong>{t(tpl.titleKey)}</strong>
                  <span>{t(tpl.descriptionKey)}</span>
                </div>
                <span className="automation-template-plus" aria-hidden="true">
                  <Plus size={14} />
                </span>
              </button>
            ))}
          </div>
        </section>
      </div>
    </div>
  );
}
