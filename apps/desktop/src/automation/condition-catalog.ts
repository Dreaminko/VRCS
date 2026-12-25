import {
  createBlockId,
  hitTestBlockDrop,
  updateBlock,
  updateBlockInFlows,
  type DropTarget,
  type HitTestDocLike,
} from "./block-tree.ts";
import type {
  AutomationBlock,
  AutomationColor,
  AutomationFlow,
  Condition,
  ConditionField,
  ConditionOperator,
  ConditionValue,
} from "./types.ts";

export type ConditionGroup = "world" | "language" | "system";
export type ConditionKind = "text" | "list" | "enum" | "preset" | "language" | "number" | "bool";

export interface ConditionFieldMeta {
  field: ConditionField;
  group: ConditionGroup;
  kind: ConditionKind;
  accent: AutomationColor;
  enumValues?: readonly string[];
  min?: number;
  max?: number;
  unit?: string;
}

export const WORLD_REGION_VALUES = ["jp", "us", "use", "usw", "eu"] as const;
export const INSTANCE_ACCESS_VALUES = [
  "public",
  "friends_plus",
  "friends",
  "invite_plus",
  "invite",
  "group",
] as const;
export const SESSION_KIND_VALUES = ["global", "preset", "override"] as const;
export const TRANSLATION_MODE_VALUES = ["disabled", "manual", "automatic"] as const;
export const DAY_OF_WEEK_VALUES = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"] as const;

export const CONDITION_CATALOG: readonly ConditionFieldMeta[] = [
  { field: "world_name", group: "world", kind: "text", accent: "blue" },
  { field: "previous_world_name", group: "world", kind: "text", accent: "teal" },
  {
    field: "world_region",
    group: "world",
    kind: "enum",
    accent: "blue",
    enumValues: WORLD_REGION_VALUES,
  },
  {
    field: "instance_access",
    group: "world",
    kind: "enum",
    accent: "purple",
    enumValues: INSTANCE_ACCESS_VALUES,
  },
  { field: "member_names", group: "world", kind: "list", accent: "teal" },
  { field: "member_count", group: "world", kind: "number", accent: "amber", min: 0, max: 200 },
  { field: "active_member_count", group: "world", kind: "number", accent: "green", min: 0, max: 200 },
  {
    field: "world_duration_seconds",
    group: "world",
    kind: "number",
    accent: "amber",
    min: 0,
    max: 86400,
    unit: "s",
  },
  { field: "active_preset_id", group: "language", kind: "preset", accent: "blue" },
  {
    field: "language_session_kind",
    group: "language",
    kind: "enum",
    accent: "purple",
    enumValues: SESSION_KIND_VALUES,
  },
  {
    field: "translation_mode",
    group: "language",
    kind: "enum",
    accent: "blue",
    enumValues: TRANSLATION_MODE_VALUES,
  },
  { field: "last_detected_language", group: "language", kind: "language", accent: "teal" },
  { field: "muted", group: "system", kind: "bool", accent: "amber" },
  { field: "vrchat_running", group: "system", kind: "bool", accent: "green" },
  { field: "capture_running", group: "system", kind: "bool", accent: "green" },
  { field: "osc_enabled", group: "system", kind: "bool", accent: "blue" },
  { field: "unitext_enabled", group: "system", kind: "bool", accent: "teal" },
  { field: "vr_overlay_headset_visible", group: "system", kind: "bool", accent: "purple" },
  { field: "vr_overlay_wrist_visible", group: "system", kind: "bool", accent: "purple" },
  { field: "current_hour", group: "system", kind: "number", accent: "amber", min: 0, max: 23 },
  {
    field: "day_of_week",
    group: "system",
    kind: "enum",
    accent: "rose",
    enumValues: DAY_OF_WEEK_VALUES,
  },
];

const CONDITION_META_BY_FIELD = new Map<ConditionField, ConditionFieldMeta>(
  CONDITION_CATALOG.map((item) => [item.field, item]),
);

export function getConditionFieldMeta(field: ConditionField): ConditionFieldMeta {
  return CONDITION_META_BY_FIELD.get(field) ?? CONDITION_CATALOG[0];
}

const TEXT_OPERATORS: readonly ConditionOperator[] = [
  "contains_any",
  "not_contains_any",
  "contains",
  "not_contains",
  "equals",
  "not_equals",
  "starts_with",
  "ends_with",
  "matches_regex",
  "is_empty",
  "is_not_empty",
];

const LIST_OPERATORS: readonly ConditionOperator[] = [
  "contains_any",
  "not_contains_any",
  "contains",
  "not_contains",
  "equals",
  "not_equals",
  "in_list",
  "not_in_list",
  "matches_regex",
  "is_empty",
  "is_not_empty",
];

const ENUM_OPERATORS: readonly ConditionOperator[] = [
  "equals",
  "not_equals",
  "in_list",
  "not_in_list",
];

const PRESET_OR_LANG_OPERATORS: readonly ConditionOperator[] = [
  "equals",
  "not_equals",
  "in_list",
  "not_in_list",
  "is_empty",
  "is_not_empty",
];

const NUMBER_OPERATORS: readonly ConditionOperator[] = [
  "equals",
  "not_equals",
  "gt",
  "gte",
  "lt",
  "lte",
  "between",
];

const BOOL_OPERATORS: readonly ConditionOperator[] = ["is_true", "is_false"];

export function operatorsForConditionField(field: ConditionField): readonly ConditionOperator[] {
  switch (getConditionFieldMeta(field).kind) {
    case "bool":
      return BOOL_OPERATORS;
    case "number":
      return NUMBER_OPERATORS;
    case "enum":
      return ENUM_OPERATORS;
    case "preset":
    case "language":
      return PRESET_OR_LANG_OPERATORS;
    case "list":
      return LIST_OPERATORS;
    case "text":
      return TEXT_OPERATORS;
  }
}

export function isListOperator(op: ConditionOperator): boolean {
  return op === "contains_any"
    || op === "not_contains_any"
    || op === "in_list"
    || op === "not_in_list";
}

export function operatorNeedsValue(op: ConditionOperator): boolean {
  return op !== "is_empty" && op !== "is_not_empty" && op !== "is_true" && op !== "is_false";
}

export function createConditionForField(field: ConditionField, defaultPresetId = ""): Condition {
  const meta = getConditionFieldMeta(field);
  switch (field) {
    case "world_name":
      return { field, operator: "contains_any", value: ["JP", "Japan"], case_sensitive: false };
    case "previous_world_name":
      return { field, operator: "contains", value: "", case_sensitive: false };
    case "world_region":
      return { field, operator: "equals", value: "jp", case_sensitive: false };
    case "instance_access":
      return { field, operator: "equals", value: "public", case_sensitive: false };
    case "member_names":
      return { field, operator: "contains_any", value: [], case_sensitive: false };
    case "member_count":
      return { field, operator: "gte", value: 4, case_sensitive: false };
    case "active_member_count":
      return { field, operator: "gte", value: 2, case_sensitive: false };
    case "world_duration_seconds":
      return { field, operator: "gte", value: 60, case_sensitive: false };
    case "active_preset_id":
      return { field, operator: "equals", value: defaultPresetId, case_sensitive: false };
    case "language_session_kind":
      return { field, operator: "equals", value: "global", case_sensitive: false };
    case "translation_mode":
      return { field, operator: "equals", value: "automatic", case_sensitive: false };
    case "last_detected_language":
      return { field, operator: "equals", value: "ja", case_sensitive: false };
    case "current_hour":
      return { field, operator: "between", value: [22, 6], case_sensitive: false };
    case "day_of_week":
      return { field, operator: "in_list", value: ["sat", "sun"], case_sensitive: false };
    default:
      if (meta.kind === "bool") {
        return { field, operator: "is_true", value: true, case_sensitive: false };
      }
      return { field, operator: "equals", value: "", case_sensitive: false };
  }
}

export function parseRangeValue(value: ConditionValue, fallbackMin = 0, fallbackMax = 10): [number, number] {
  if (Array.isArray(value) && value.length >= 2) {
    const a = Number(value[0]);
    const b = Number(value[1]);
    if (Number.isFinite(a) && Number.isFinite(b)) return [a, b];
  }
  if (typeof value === "number" && Number.isFinite(value)) {
    return [value, value];
  }
  return [fallbackMin, fallbackMax];
}

export function coerceConditionValue(
  field: ConditionField,
  operator: ConditionOperator,
  prevValue: ConditionValue,
): ConditionValue {
  const meta = getConditionFieldMeta(field);
  if (operator === "is_true") return true;
  if (operator === "is_false") return false;
  if (operator === "is_empty" || operator === "is_not_empty") return null;

  if (operator === "between") {
    const fallback: [number, number] = field === "current_hour" ? [22, 6] : [0, 10];
    return parseRangeValue(prevValue, fallback[0], fallback[1]);
  }
  if (meta.kind === "number") {
    if (typeof prevValue === "number" && Number.isFinite(prevValue)) return prevValue;
    if (Array.isArray(prevValue) && prevValue.length > 0 && Number.isFinite(Number(prevValue[0]))) {
      return Number(prevValue[0]);
    }
    return 0;
  }
  if (isListOperator(operator)) {
    if (Array.isArray(prevValue)) {
      return prevValue.map((item) => String(item)).filter(Boolean);
    }
    if (typeof prevValue === "string" && prevValue.trim()) {
      return prevValue.split(/[,，]/).map((part) => part.trim()).filter(Boolean);
    }
    if (meta.enumValues && meta.enumValues.length > 0) {
      return [meta.enumValues[0]];
    }
    return [];
  }
  if (Array.isArray(prevValue)) {
    return prevValue.length > 0 ? String(prevValue[0]) : (meta.enumValues?.[0] ?? "");
  }
  if (typeof prevValue === "string") {
    return prevValue || (meta.enumValues?.[0] ?? "");
  }
  return meta.enumValues?.[0] ?? "";
}

export function insertConditionAt(
  blocks: AutomationBlock[],
  blockId: string,
  index: number,
  condition: Condition,
): AutomationBlock[] {
  return updateBlock(blocks, blockId, (block) => {
    if (block.type !== "if_else") return block;
    const next = [...block.conditions];
    const clamped = Math.max(0, Math.min(index, next.length));
    next.splice(clamped, 0, condition);
    return { ...block, conditions: next };
  });
}

export function moveCondition(
  blocks: AutomationBlock[],
  fromBlockId: string,
  fromIndex: number,
  toBlockId: string,
  toIndex: number,
): AutomationBlock[] {
  if (fromBlockId === toBlockId) {
    return updateBlock(blocks, fromBlockId, (block) => {
      if (block.type !== "if_else") return block;
      if (fromIndex < 0 || fromIndex >= block.conditions.length) return block;
      const next = [...block.conditions];
      const [item] = next.splice(fromIndex, 1);
      const adjusted = fromIndex < toIndex ? toIndex - 1 : toIndex;
      const clamped = Math.max(0, Math.min(adjusted, next.length));
      next.splice(clamped, 0, item);
      return { ...block, conditions: next };
    });
  }

  let extracted: Condition | null = null;
  const stripped = updateBlock(blocks, fromBlockId, (block) => {
    if (block.type !== "if_else") return block;
    if (fromIndex < 0 || fromIndex >= block.conditions.length) return block;
    extracted = block.conditions[fromIndex];
    return {
      ...block,
      conditions: block.conditions.filter((_, idx) => idx !== fromIndex),
    };
  });
  if (!extracted) return blocks;
  return insertConditionAt(stripped, toBlockId, toIndex, extracted);
}

export function wrapConditionInIfBlock(condition: Condition): AutomationBlock {
  return {
    id: createBlockId(),
    type: "if_else",
    disabled: false,
    combinator: "all",
    conditions: [condition],
    then_blocks: [],
    else_blocks: [],
  };
}

export type ConditionDropTarget =
  | { kind: "condition"; blockId: string; index: number }
  | { kind: "block"; target: DropTarget };

interface ConditionChildLike {
  dataset?: { conditionIndex?: string };
  getBoundingClientRect: () => { top: number; height: number };
}

interface ConditionContainerLike {
  dataset?: { conditionContainer?: string };
  children: ArrayLike<ConditionChildLike>;
}

function isConditionContainer(node: unknown): node is ConditionContainerLike {
  if (!node || typeof node !== "object") return false;
  const candidate = node as Partial<ConditionContainerLike>;
  return typeof candidate.dataset?.conditionContainer === "string"
    && candidate.dataset.conditionContainer.length > 0
    && candidate.children !== undefined;
}

interface FlowHeaderLike {
  dataset?: { flowHeader?: string };
}

function isFlowHeader(node: unknown): node is FlowHeaderLike {
  if (!node || typeof node !== "object") return false;
  const candidate = node as Partial<FlowHeaderLike>;
  return typeof candidate.dataset?.flowHeader === "string"
    && candidate.dataset.flowHeader.length > 0;
}

export function hitTestFlowHeader(
  clientX: number,
  clientY: number,
  doc: HitTestDocLike | undefined = typeof document !== "undefined" ? document : undefined,
): string | null {
  if (!doc?.elementsFromPoint) return null;
  const stack = Array.from(doc.elementsFromPoint(clientX, clientY));
  const found = stack.find(isFlowHeader);
  return found?.dataset?.flowHeader ?? null;
}

/**
 * Resolves a drop target for a dragged condition block:
 * - prefers the innermost `[data-condition-container]` (inserts/moves inside that Hat or If block)
 * - falls back to `[data-flow-header]` (attaches into that Flow's Trigger Hat)
 * - otherwise, when `allowBlockWrap` is true, falls back to block stack drop (auto-wraps in a new If block)
 */
export function hitTestConditionDrop(
  clientX: number,
  clientY: number,
  allowBlockWrap: boolean,
  doc: HitTestDocLike | undefined = typeof document !== "undefined" ? document : undefined,
): ConditionDropTarget | null {
  if (!doc?.elementsFromPoint) return null;
  const stack = Array.from(doc.elementsFromPoint(clientX, clientY));
  const container = stack.find(isConditionContainer);
  if (container) {
    const blockId = container.dataset!.conditionContainer!;
    const rows = Array.from(container.children).filter(
      (child) => typeof child.dataset?.conditionIndex === "string",
    );
    let index = rows.length;
    for (let i = 0; i < rows.length; i += 1) {
      const rect = rows[i].getBoundingClientRect();
      if (clientY < rect.top + rect.height / 2) {
        index = i;
        break;
      }
    }
    return { kind: "condition", blockId, index };
  }
  const header = stack.find(isFlowHeader);
  if (header?.dataset?.flowHeader) {
    return {
      kind: "condition",
      blockId: triggerConditionContainerId(header.dataset.flowHeader),
      index: 999,
    };
  }
  if (!allowBlockWrap) return null;
  const blockTarget = hitTestBlockDrop(clientX, clientY, undefined, doc);
  return blockTarget ? { kind: "block", target: blockTarget } : null;
}

export const TRIGGER_CONDITION_PREFIX = "trigger:";

export function triggerConditionContainerId(flowId: string): string {
  return `${TRIGGER_CONDITION_PREFIX}${flowId}`;
}

export function insertConditionInFlows(
  flows: AutomationFlow[],
  containerId: string,
  index: number,
  condition: Condition,
): AutomationFlow[] {
  if (containerId.startsWith(TRIGGER_CONDITION_PREFIX)) {
    const flowId = containerId.slice(TRIGGER_CONDITION_PREFIX.length);
    return flows.map((flow) => {
      if (flow.id !== flowId) return flow;
      const next = [...(flow.trigger.conditions ?? [])];
      const clamped = Math.max(0, Math.min(index, next.length));
      next.splice(clamped, 0, condition);
      return {
        ...flow,
        trigger: {
          ...flow.trigger,
          combinator: flow.trigger.combinator ?? "all",
          conditions: next,
        },
      };
    });
  }
  return updateBlockInFlows(flows, containerId, (block) => {
    if (block.type !== "if_else") return block;
    const next = [...block.conditions];
    const clamped = Math.max(0, Math.min(index, next.length));
    next.splice(clamped, 0, condition);
    return { ...block, conditions: next };
  });
}

export function moveConditionInFlows(
  flows: AutomationFlow[],
  fromContainerId: string,
  fromIndex: number,
  toContainerId: string,
  toIndex: number,
): AutomationFlow[] {
  if (fromContainerId === toContainerId) {
    if (fromContainerId.startsWith(TRIGGER_CONDITION_PREFIX)) {
      const flowId = fromContainerId.slice(TRIGGER_CONDITION_PREFIX.length);
      return flows.map((flow) => {
        if (flow.id !== flowId) return flow;
        const list = flow.trigger.conditions ?? [];
        if (fromIndex < 0 || fromIndex >= list.length) return flow;
        const next = [...list];
        const [item] = next.splice(fromIndex, 1);
        const adjusted = fromIndex < toIndex ? toIndex - 1 : toIndex;
        const clamped = Math.max(0, Math.min(adjusted, next.length));
        next.splice(clamped, 0, item);
        return { ...flow, trigger: { ...flow.trigger, conditions: next } };
      });
    }
    return updateBlockInFlows(flows, fromContainerId, (block) => {
      if (block.type !== "if_else") return block;
      if (fromIndex < 0 || fromIndex >= block.conditions.length) return block;
      const next = [...block.conditions];
      const [item] = next.splice(fromIndex, 1);
      const adjusted = fromIndex < toIndex ? toIndex - 1 : toIndex;
      const clamped = Math.max(0, Math.min(adjusted, next.length));
      next.splice(clamped, 0, item);
      return { ...block, conditions: next };
    });
  }

  let extracted: Condition | null = null;
  let stripped = flows;
  if (fromContainerId.startsWith(TRIGGER_CONDITION_PREFIX)) {
    const flowId = fromContainerId.slice(TRIGGER_CONDITION_PREFIX.length);
    stripped = flows.map((flow) => {
      if (flow.id !== flowId) return flow;
      const list = flow.trigger.conditions ?? [];
      if (fromIndex < 0 || fromIndex >= list.length) return flow;
      extracted = list[fromIndex];
      return {
        ...flow,
        trigger: {
          ...flow.trigger,
          conditions: list.filter((_, idx) => idx !== fromIndex),
        },
      };
    });
  } else {
    stripped = updateBlockInFlows(flows, fromContainerId, (block) => {
      if (block.type !== "if_else") return block;
      if (fromIndex < 0 || fromIndex >= block.conditions.length) return block;
      extracted = block.conditions[fromIndex];
      return {
        ...block,
        conditions: block.conditions.filter((_, idx) => idx !== fromIndex),
      };
    });
  }
  if (!extracted) return flows;
  return insertConditionInFlows(stripped, toContainerId, toIndex, extracted);
}

export function findFirstIfBlockIdInFlows(flows: AutomationFlow[]): string | null {
  for (const flow of flows) {
    for (const block of flow.blocks) {
      if (block.type === "if_else") return block.id;
    }
  }
  return null;
}

export function findDefaultConditionTargetInFlows(
  flows: AutomationFlow[],
  preferredFlowId?: string | null,
): string | null {
  const preferredFlow = preferredFlowId ? flows.find((f) => f.id === preferredFlowId) : undefined;
  if (preferredFlow && preferredFlow.trigger.type === "condition.matched") {
    return triggerConditionContainerId(preferredFlow.id);
  }
  const condFlow = flows.find((f) => f.trigger.type === "condition.matched");
  if (condFlow) return triggerConditionContainerId(condFlow.id);
  const firstIf = findFirstIfBlockIdInFlows(flows);
  if (firstIf) return firstIf;
  return flows[0] ? triggerConditionContainerId(flows[0].id) : null;
}
