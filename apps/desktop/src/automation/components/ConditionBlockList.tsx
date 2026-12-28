import {
  Activity,
  ArrowLeftRight,
  AudioLines,
  Calendar,
  Clock,
  Globe,
  GripVertical,
  History,
  Languages,
  Layers3,
  MapPin,
  Mic,
  MicOff,
  Monitor,
  Radio,
  Shield,
  Sliders,
  Timer,
  Users,
  X,
} from "lucide-react";
import type { PointerEvent as ReactPointerEvent, ReactNode } from "react";
import { useCallback, useMemo, useRef } from "react";
import { useTranslation } from "react-i18next";

import { useAnimatedList } from "../../shared/hooks/use-animated-list";
import { TRANSLATION_LANGUAGE_CODES } from "../../shared/lib/language-catalog";
import type { LanguagePreset } from "../../shared/protocol/settings";
import { DropdownField, type DropdownOption } from "../../shared/ui/DropdownField";
import { NumericStepperInput } from "../../shared/ui/FormControls";
import { LanguagePicker } from "../../shared/ui/LanguagePicker";
import { SegmentedToggleGroup } from "../../shared/ui/SegmentedToggleGroup";
import { UniTextIcon } from "../../shared/ui/UniTextIcon";
import {
  coerceConditionValue,
  getConditionFieldMeta,
  isListOperator,
  operatorNeedsValue,
  operatorsForConditionField,
  parseRangeValue,
} from "../condition-catalog";
import type { Condition, ConditionField, ConditionOperator } from "../types";

export function renderConditionFieldIcon(field: ConditionField, size = 14): ReactNode {
  switch (field) {
    case "world_name":
      return <Globe size={size} aria-hidden="true" />;
    case "previous_world_name":
      return <History size={size} aria-hidden="true" />;
    case "world_region":
      return <MapPin size={size} aria-hidden="true" />;
    case "instance_access":
      return <Shield size={size} aria-hidden="true" />;
    case "member_names":
    case "member_count":
      return <Users size={size} aria-hidden="true" />;
    case "active_member_count":
      return <Activity size={size} aria-hidden="true" />;
    case "world_duration_seconds":
      return <Timer size={size} aria-hidden="true" />;
    case "muted":
      return <MicOff size={size} aria-hidden="true" />;
    case "vrchat_running":
      return <Monitor size={size} aria-hidden="true" />;
    case "capture_running":
      return <Mic size={size} aria-hidden="true" />;
    case "osc_enabled":
      return <Radio size={size} aria-hidden="true" />;
    case "unitext_enabled":
      return <UniTextIcon size={size} aria-hidden="true" />;
    case "vr_overlay_headset_visible":
    case "vr_overlay_wrist_visible":
      return <Layers3 size={size} aria-hidden="true" />;
    case "active_preset_id":
      return <Languages size={size} aria-hidden="true" />;
    case "language_session_kind":
      return <Sliders size={size} aria-hidden="true" />;
    case "translation_mode":
      return <ArrowLeftRight size={size} aria-hidden="true" />;
    case "last_detected_language":
      return <AudioLines size={size} aria-hidden="true" />;
    case "current_hour":
      return <Clock size={size} aria-hidden="true" />;
    case "day_of_week":
      return <Calendar size={size} aria-hidden="true" />;
  }
}

export function ConditionBlockList({
  blockId,
  conditions,
  presets,
  conditionDropTarget,
  isDraggingCondition,
  dragOrigin,
  isActiveTarget,
  onFocusTarget,
  onStartConditionDrag,
  onUpdateCondition,
  onRemoveCondition,
}: {
  blockId: string;
  conditions: Condition[];
  presets: LanguagePreset[];
  conditionDropTarget: { blockId: string; index: number } | null;
  isDraggingCondition: boolean;
  dragOrigin?: { blockId: string; index: number } | null;
  isActiveTarget: boolean;
  onFocusTarget: () => void;
  onStartConditionDrag: (
    blockId: string,
    index: number,
    cond: Condition,
    event: ReactPointerEvent,
  ) => void;
  onUpdateCondition: (index: number, next: Condition) => void;
  onRemoveCondition: (index: number) => void;
}) {
  const { t } = useTranslation();
  const isTargetZone = conditionDropTarget?.blockId === blockId;
  const keyMapRef = useRef<WeakMap<Condition, string>>(new WeakMap());
  const keySeqRef = useRef(0);
  const conditionsRef = useRef(conditions);
  conditionsRef.current = conditions;

  const getConditionKey = useCallback((cond: Condition): string => {
    const existing = keyMapRef.current.get(cond);
    if (existing) return existing;
    keySeqRef.current += 1;
    const next = `cond-${keySeqRef.current}`;
    keyMapRef.current.set(cond, next);
    return next;
  }, []);

  const conditionKeys = conditions.map(getConditionKey);
  const listMotion = useAnimatedList(conditionKeys, true, {
    exitMs: 130,
    motionMs: 250,
    easing: "cubic-bezier(0.22, 1, 0.36, 1)",
  });

  const handleUpdate = useCallback(
    (index: number, nextCond: Condition) => {
      const current = conditionsRef.current[index];
      if (current) {
        const stableKey = getConditionKey(current);
        keyMapRef.current.set(nextCond, stableKey);
      }
      onUpdateCondition(index, nextCond);
    },
    [getConditionKey, onUpdateCondition],
  );

  const handleRemove = useCallback(
    (cond: Condition) => {
      const key = getConditionKey(cond);
      listMotion.scheduleRemove(key, () => {
        const currentIndex = conditionsRef.current.findIndex(
          (item) => keyMapRef.current.get(item) === key,
        );
        if (currentIndex >= 0) {
          onRemoveCondition(currentIndex);
        }
      });
    },
    [getConditionKey, listMotion, onRemoveCondition],
  );

  const presetOptions = useMemo<DropdownOption[]>(
    () => presets.map((preset) => ({ value: preset.id, label: preset.name })),
    [presets],
  );

  return (
    <div
      ref={listMotion.bindContainerRef}
      className={[
        "automation-condition-list",
        isDraggingCondition ? "is-cond-drag-ready" : "",
        isTargetZone ? "is-drop-active" : "",
        isActiveTarget ? "is-active-target" : "",
      ].filter(Boolean).join(" ")}
      data-condition-container={blockId}
      onClick={onFocusTarget}
    >
      {conditions.length === 0 && (
        <div className="automation-condition-empty">
          <span>{t("automation.conditions.dropHint")}</span>
        </div>
      )}

      {conditions.map((cond, index) => {
        const condKey = conditionKeys[index];
        const removing = listMotion.isRemoving(condKey);
        const meta = getConditionFieldMeta(cond.field);
        const ops = operatorsForConditionField(cond.field);
        const opOptions: DropdownOption[] = ops.map((op) => ({
          value: op,
          label: t(`automation.operators.${op}`),
        }));
        const needsValue = operatorNeedsValue(cond.operator);
        const listOp = isListOperator(cond.operator);
        const isOrigin = dragOrigin?.blockId === blockId && dragOrigin?.index === index;
        const showBefore = isTargetZone && conditionDropTarget?.index === index;
        const rawText = Array.isArray(cond.value)
          ? cond.value.join(", ")
          : cond.value === null || cond.value === undefined
            ? ""
            : String(cond.value);
        const selectedList = Array.isArray(cond.value)
          ? cond.value.map(String)
          : rawText
            ? rawText.split(/[,，]/).map((s) => s.trim()).filter(Boolean)
            : [];

        const hasInlineNumberValue =
          needsValue && meta.kind === "number" && cond.operator !== "between";
        const hasValueRow = needsValue && !hasInlineNumberValue;

        return (
          <div
            key={condKey}
            ref={listMotion.bindItemRef(condKey)}
            data-condition-index={index}
            className={[
              "automation-condition-item",
              isOrigin ? "is-drag-origin" : "",
              removing ? "is-removing" : "",
            ].filter(Boolean).join(" ")}
          >
            {showBefore && <div className="automation-drop-indicator" />}
            <div className={`automation-condition-card ${hasValueRow ? "has-value-row" : ""}`}>
              <div className="automation-condition-head">
                <button
                  type="button"
                  className="automation-drag-handle"
                  aria-label={t("automation.actions.dragCondition")}
                  onPointerDown={(event) => onStartConditionDrag(blockId, index, cond, event)}
                >
                  <GripVertical size={13} aria-hidden="true" />
                </button>

                <span
                  className={`automation-cond-field-pill automation-accent-${meta.accent}`}
                  data-tooltip={t(`automation.fieldDescriptions.${cond.field}`)}
                  data-tooltip-prose=""
                >
                  {renderConditionFieldIcon(cond.field, 13)}
                  <span>{t(`automation.fields.${cond.field}`)}</span>
                </span>

                {meta.kind === "bool" ? (
                  <SegmentedToggleGroup className="automation-segmented-compact">
                    <button
                      type="button"
                      className={cond.operator === "is_true" ? "active" : ""}
                      onClick={() =>
                        handleUpdate(index, { ...cond, operator: "is_true", value: true })
                      }
                    >
                      {t("automation.operators.is_true")}
                    </button>
                    <button
                      type="button"
                      className={cond.operator === "is_false" ? "active" : ""}
                      onClick={() =>
                        handleUpdate(index, { ...cond, operator: "is_false", value: false })
                      }
                    >
                      {t("automation.operators.is_false")}
                    </button>
                  </SegmentedToggleGroup>
                ) : (
                  <div className="automation-dropdown-inline automation-dropdown-operator">
                    <DropdownField
                      label={t(`automation.fields.${cond.field}`)}
                      value={cond.operator}
                      options={opOptions}
                      compact
                      floating
                      floatingWidth={165}
                      onChange={(value) => {
                        const nextOp = value as ConditionOperator;
                        handleUpdate(index, {
                          ...cond,
                          operator: nextOp,
                          value: coerceConditionValue(cond.field, nextOp, cond.value),
                        });
                      }}
                    />
                  </div>
                )}

                {hasInlineNumberValue && (
                  <NumericStepperInput
                    label={t(`automation.fields.${cond.field}`)}
                    value={Number(cond.value) || 0}
                    min={meta.min ?? 0}
                    max={meta.max ?? 9999}
                    step={1}
                    unit={meta.unit}
                    onChange={(value) => handleUpdate(index, { ...cond, value })}
                  />
                )}

                <button
                  type="button"
                  className="automation-block-tool danger automation-cond-remove"
                  data-tooltip={t("common.delete")}
                  aria-label={t("common.delete")}
                  disabled={removing}
                  onClick={() => handleRemove(cond)}
                >
                  <X size={13} />
                </button>
              </div>

              {hasValueRow && (
                <div className="automation-condition-value-row">
                  {meta.kind === "number" && cond.operator === "between" && (() => {
                    const [low, high] = parseRangeValue(
                      cond.value,
                      cond.field === "current_hour" ? 22 : 0,
                      cond.field === "current_hour" ? 6 : 10,
                    );
                    const overnight = cond.field === "current_hour" && low > high;
                    return (
                      <div className="automation-between-inputs">
                        <NumericStepperInput
                          label={t("automation.conditions.rangeFrom")}
                          value={low}
                          min={meta.min ?? 0}
                          max={meta.max ?? 9999}
                          step={1}
                          unit={meta.unit}
                          onChange={(nextLow) =>
                            handleUpdate(index, { ...cond, value: [nextLow, high] })
                          }
                        />
                        <span className="automation-range-sep" aria-hidden="true">–</span>
                        <NumericStepperInput
                          label={t("automation.conditions.rangeTo")}
                          value={high}
                          min={meta.min ?? 0}
                          max={meta.max ?? 9999}
                          step={1}
                          unit={meta.unit}
                          onChange={(nextHigh) =>
                            handleUpdate(index, { ...cond, value: [low, nextHigh] })
                          }
                        />
                        {overnight && (
                          <span className="automation-overnight-tag">
                            {t("automation.conditions.overnight")}
                          </span>
                        )}
                      </div>
                    );
                  })()}

                  {meta.kind === "enum" && meta.enumValues && (
                    listOp ? (
                      <div className="automation-enum-chips" role="group">
                        {meta.enumValues.map((val) => {
                          const active = selectedList.includes(val);
                          return (
                            <button
                              key={val}
                              type="button"
                              className={`automation-enum-chip ${active ? "active" : ""}`}
                              onClick={() => {
                                const next = active
                                  ? selectedList.filter((item) => item !== val)
                                  : [...selectedList, val];
                                handleUpdate(index, { ...cond, value: next });
                              }}
                            >
                              {t(`automation.fieldValues.${cond.field}.${val}`)}
                            </button>
                          );
                        })}
                      </div>
                    ) : (
                      <div className="automation-dropdown-inline automation-dropdown-value">
                        <DropdownField
                          label={t(`automation.fields.${cond.field}`)}
                          value={rawText || meta.enumValues[0]}
                          options={meta.enumValues.map((val) => ({
                            value: val,
                            label: t(`automation.fieldValues.${cond.field}.${val}`),
                          }))}
                          compact
                          floating
                          floatingWidth={190}
                          onChange={(value) => handleUpdate(index, { ...cond, value })}
                        />
                      </div>
                    )
                  )}

                  {meta.kind === "preset" && (
                    listOp ? (
                      <div className="automation-enum-chips" role="group">
                        {presets.length === 0 ? (
                          <span className="automation-inline-note">
                            {t("automation.blocks.apply_language_preset.noPresets")}
                          </span>
                        ) : (
                          presets.map((preset) => {
                            const active = selectedList.includes(preset.id);
                            return (
                              <button
                                key={preset.id}
                                type="button"
                                className={`automation-enum-chip ${active ? "active" : ""}`}
                                onClick={() => {
                                  const next = active
                                    ? selectedList.filter((item) => item !== preset.id)
                                    : [...selectedList, preset.id];
                                  handleUpdate(index, { ...cond, value: next });
                                }}
                              >
                                {preset.name}
                              </button>
                            );
                          })
                        )}
                      </div>
                    ) : (
                      <div className="automation-dropdown-inline automation-dropdown-value">
                        <DropdownField
                          label={t("automation.fields.active_preset_id")}
                          value={rawText}
                          placeholder={t("automation.blocks.apply_language_preset.selectPlaceholder")}
                          options={presetOptions}
                          compact
                          floating
                          floatingWidth={220}
                          onChange={(value) => handleUpdate(index, { ...cond, value })}
                        />
                      </div>
                    )
                  )}

                  {meta.kind === "language" && (
                    listOp ? (
                      <input
                        type="text"
                        className="automation-text-input wide"
                        placeholder="ja, en, ko"
                        value={rawText}
                        onChange={(e) =>
                          handleUpdate(index, {
                            ...cond,
                            value: e.target.value.split(/[,，]/).map((s) => s.trim()).filter(Boolean),
                          })
                        }
                      />
                    ) : (
                      <div className="automation-dropdown-inline automation-dropdown-value">
                        <LanguagePicker
                          label={t("automation.fields.last_detected_language")}
                          value={rawText}
                          languageCodes={TRANSLATION_LANGUAGE_CODES}
                          compact
                          floating
                          onChange={(value) => handleUpdate(index, { ...cond, value })}
                        />
                      </div>
                    )
                  )}

                  {(meta.kind === "text" || meta.kind === "list") && (
                    <>
                      <input
                        type="text"
                        className="automation-text-input wide"
                        placeholder={
                          listOp
                            ? t("automation.conditions.listPlaceholder")
                            : t("automation.conditions.valuePlaceholder")
                        }
                        value={rawText}
                        onChange={(e) => {
                          const val = e.target.value;
                          handleUpdate(index, {
                            ...cond,
                            value: listOp
                              ? val.split(/[,，]/).map((part) => part.trim()).filter(Boolean)
                              : val,
                          });
                        }}
                      />
                      <button
                        type="button"
                        className={`automation-case-btn ${cond.case_sensitive ? "active" : ""}`}
                        data-tooltip={t("automation.conditions.caseSensitive")}
                        aria-label={t("automation.conditions.caseSensitive")}
                        aria-pressed={cond.case_sensitive}
                        onClick={() =>
                          handleUpdate(index, { ...cond, case_sensitive: !cond.case_sensitive })
                        }
                      >
                        Aa
                      </button>
                    </>
                  )}
                </div>
              )}
            </div>
          </div>
        );
      })}

      {isTargetZone && conditionDropTarget && conditionDropTarget.index >= conditions.length && (
        <div className="automation-drop-indicator" />
      )}
    </div>
  );
}
