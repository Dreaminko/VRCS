import type {
  AutomationBlock,
  AutomationBlockType,
  AutomationDefinition,
  AutomationFlow,
  Condition,
  TriggerType,
} from "./types.ts";

export type DropTarget = {
  containerId: string; // "root", "flow:${flowId}", "${blockId}:then", or "${blockId}:else"
  index: number;
};

export function createBlockId(): string {
  if (typeof crypto !== "undefined" && typeof crypto.randomUUID === "function") {
    return `blk_${crypto.randomUUID().slice(0, 8)}`;
  }
  return `blk_${Math.random().toString(36).slice(2, 10)}`;
}

export function createFlowId(): string {
  if (typeof crypto !== "undefined" && typeof crypto.randomUUID === "function") {
    return `flow_${crypto.randomUUID().slice(0, 8)}`;
  }
  return `flow_${Math.random().toString(36).slice(2, 10)}`;
}

export function createFlow(
  triggerType: TriggerType = "condition.matched",
  x = 40,
  y = 40,
  blocks: AutomationBlock[] = [],
  triggerConditions: Condition[] = [],
): AutomationFlow {
  return {
    id: createFlowId(),
    trigger: {
      type: triggerType,
      cooldown_ms: 1500,
      stop_propagation_on_match: false,
      combinator: "all",
      conditions: triggerConditions,
    },
    blocks,
    x: Math.round(x),
    y: Math.round(y),
    disabled: false,
  };
}

export function normalizeFlows(definition: AutomationDefinition): AutomationFlow[] {
  if (Array.isArray(definition.flows)) {
    return definition.flows;
  }
  return [
    {
      id: "main",
      trigger: definition.trigger,
      blocks: definition.blocks ?? [],
      x: 40,
      y: 40,
      disabled: false,
    },
  ];
}

export function syncDefinitionWithFlows(
  definition: AutomationDefinition,
  flows: AutomationFlow[],
): AutomationDefinition {
  return {
    ...definition,
    trigger: flows[0]?.trigger ?? definition.trigger,
    blocks: [],
    flows,
  };
}

export function cloneFlowWithFreshIds(flow: AutomationFlow): AutomationFlow {
  return {
    ...flow,
    id: createFlowId(),
    trigger: {
      ...flow.trigger,
      conditions: (flow.trigger.conditions ?? []).map((c) => ({
        ...c,
        value: Array.isArray(c.value) ? [...c.value] : c.value,
      })),
    },
    blocks: flow.blocks.map(cloneBlockWithFreshIds),
    x: Math.round(flow.x + 40),
    y: Math.round(flow.y + 40),
  };
}

export function countDefinitionBlocks(definition: AutomationDefinition): number {
  return normalizeFlows(definition).reduce((sum, flow) => sum + countBlocks(flow.blocks), 0);
}

export function listDefinitionTriggers(definition: AutomationDefinition): TriggerType[] {
  const seen = new Set<TriggerType>();
  const ordered: TriggerType[] = [];
  for (const flow of normalizeFlows(definition)) {
    if (!seen.has(flow.trigger.type)) {
      seen.add(flow.trigger.type);
      ordered.push(flow.trigger.type);
    }
  }
  return ordered;
}

export function autoArrangeFlows(flows: AutomationFlow[]): AutomationFlow[] {
  const colWidth = 468;
  const startX = 40;
  const startY = 40;
  const cols = flows.length >= 3 ? 2 : flows.length || 1;
  const colHeights = new Array<number>(cols).fill(startY);

  return flows.map((flow) => {
    let bestCol = 0;
    for (let c = 1; c < cols; c += 1) {
      if (colHeights[c] < colHeights[bestCol]) bestCol = c;
    }
    const x = startX + bestCol * colWidth;
    const y = colHeights[bestCol];
    const condHeight = (flow.trigger.conditions?.length ?? 0) * 68;
    const estimatedHeight = 148 + condHeight + Math.max(1, countBlocks(flow.blocks)) * 116;
    colHeights[bestCol] = y + estimatedHeight + 36;
    return { ...flow, x, y };
  });
}

export function nextFlowPosition(flows: AutomationFlow[]): { x: number; y: number } {
  if (flows.length === 0) return { x: 40, y: 40 };
  const maxX = flows.reduce((acc, f) => Math.max(acc, f.x), 40);
  if (flows.length <= 2) {
    return { x: Math.round(maxX + 468), y: 40 };
  }
  const index = flows.length;
  const col = index % 2;
  const row = Math.floor(index / 2);
  return { x: 40 + col * 468, y: 40 + row * 380 };
}

export function createDefaultCondition(): Condition {
  return {
    field: "world_name",
    operator: "contains_any",
    value: ["JP", "Japan"],
    case_sensitive: false,
  };
}

export function createDefaultBlock(
  type: AutomationBlockType,
  defaultPresetId = "",
  defaultGlossaryId = "",
): AutomationBlock {
  const id = createBlockId();
  switch (type) {
    case "if_else":
      return {
        id,
        type: "if_else",
        disabled: false,
        combinator: "any",
        conditions: [createDefaultCondition()],
        then_blocks: [],
        else_blocks: [],
      };
    case "wait":
      return { id, type: "wait", disabled: false, seconds: 2 };
    case "stop":
      return { id, type: "stop", disabled: false, stop_matching: false };
    case "apply_language_preset":
      return { id, type: "apply_language_preset", disabled: false, preset_id: defaultPresetId };
    case "set_language_override":
      return {
        id,
        type: "set_language_override",
        disabled: false,
        translation_mode: "automatic",
        speaker_target_language: "zh-Hans",
        microphone_target_language: "ja",
      };
    case "reset_language_global":
      return { id, type: "reset_language_global", disabled: false };
    case "set_osc_enabled":
      return { id, type: "set_osc_enabled", disabled: false, enabled: false };
    case "send_chatbox":
      return { id, type: "send_chatbox", disabled: false, text: "Hi! Using live translator" };
    case "set_capture_running":
      return { id, type: "set_capture_running", disabled: false, running: true };
    case "create_conversation":
      return { id, type: "create_conversation", disabled: false, title_template: "{{world_name}}" };
    case "set_unitext":
      return { id, type: "set_unitext", disabled: false, action: "clear" };
    case "set_glossary_source_enabled":
      return { id, type: "set_glossary_source_enabled", disabled: false, source_id: defaultGlossaryId, enabled: true };
    case "send_osc_parameter":
      return { id, type: "send_osc_parameter", disabled: false, parameter: "TranslatorActive", value_type: "bool", value: "true" };
    case "set_vr_overlay_visible":
      return { id, type: "set_vr_overlay_visible", disabled: false, target: "headset", visible: false };
    case "notify":
      return {
        id,
        type: "notify",
        disabled: false,
        title: "",
        message: "{{world_name}}",
        tone: "info",
        channel: "both",
      };
  }
}

export function cloneBlockWithFreshIds(block: AutomationBlock): AutomationBlock {
  const id = createBlockId();
  if (block.type === "if_else") {
    return {
      ...block,
      id,
      conditions: block.conditions.map((c) => ({
        ...c,
        value: Array.isArray(c.value) ? [...c.value] : c.value,
      })),
      then_blocks: block.then_blocks.map(cloneBlockWithFreshIds),
      else_blocks: block.else_blocks.map(cloneBlockWithFreshIds),
    };
  }
  return { ...block, id };
}

export function countBlocks(blocks: AutomationBlock[]): number {
  let count = 0;
  for (const block of blocks) {
    count += 1;
    if (block.type === "if_else") {
      count += countBlocks(block.then_blocks) + countBlocks(block.else_blocks);
    }
  }
  return count;
}

export function containsBlockId(blocks: AutomationBlock[], targetId: string): boolean {
  for (const block of blocks) {
    if (block.id === targetId) return true;
    if (block.type === "if_else") {
      if (containsBlockId(block.then_blocks, targetId) || containsBlockId(block.else_blocks, targetId)) {
        return true;
      }
    }
  }
  return false;
}

export function findBlock(blocks: AutomationBlock[], id: string): AutomationBlock | null {
  for (const block of blocks) {
    if (block.id === id) return block;
    if (block.type === "if_else") {
      const found = findBlock(block.then_blocks, id) ?? findBlock(block.else_blocks, id);
      if (found) return found;
    }
  }
  return null;
}

export function updateBlock(
  blocks: AutomationBlock[],
  id: string,
  updater: (block: AutomationBlock) => AutomationBlock,
): AutomationBlock[] {
  return blocks.map((block) => {
    if (block.id === id) return updater(block);
    if (block.type === "if_else") {
      return {
        ...block,
        then_blocks: updateBlock(block.then_blocks, id, updater),
        else_blocks: updateBlock(block.else_blocks, id, updater),
      };
    }
    return block;
  });
}

export function removeBlock(
  blocks: AutomationBlock[],
  id: string,
): { blocks: AutomationBlock[]; removed: AutomationBlock | null } {
  let removed: AutomationBlock | null = null;
  const next: AutomationBlock[] = [];
  for (const block of blocks) {
    if (block.id === id) {
      removed = block;
      continue;
    }
    if (block.type === "if_else") {
      const thenRes = removeBlock(block.then_blocks, id);
      const elseRes = removeBlock(block.else_blocks, id);
      if (thenRes.removed) removed = thenRes.removed;
      if (elseRes.removed) removed = elseRes.removed;
      next.push({
        ...block,
        then_blocks: thenRes.blocks,
        else_blocks: elseRes.blocks,
      });
    } else {
      next.push(block);
    }
  }
  return { blocks: next, removed };
}

export function insertBlockAt(
  blocks: AutomationBlock[],
  target: DropTarget,
  blockToInsert: AutomationBlock,
): AutomationBlock[] {
  if (target.containerId === "root") {
    const next = [...blocks];
    const clamped = Math.max(0, Math.min(target.index, next.length));
    next.splice(clamped, 0, blockToInsert);
    return next;
  }
  const [ownerId, branch] = target.containerId.split(":");
  return blocks.map((block) => {
    if (block.type !== "if_else") return block;
    if (block.id === ownerId) {
      if (branch === "then") {
        const list = [...block.then_blocks];
        list.splice(Math.max(0, Math.min(target.index, list.length)), 0, blockToInsert);
        return { ...block, then_blocks: list };
      }
      if (branch === "else") {
        const list = [...block.else_blocks];
        list.splice(Math.max(0, Math.min(target.index, list.length)), 0, blockToInsert);
        return { ...block, else_blocks: list };
      }
    }
    return {
      ...block,
      then_blocks: insertBlockAt(block.then_blocks, target, blockToInsert),
      else_blocks: insertBlockAt(block.else_blocks, target, blockToInsert),
    };
  });
}

export function moveBlock(
  blocks: AutomationBlock[],
  blockId: string,
  target: DropTarget,
): AutomationBlock[] {
  const source = findBlock(blocks, blockId);
  if (!source) return blocks;
  if (target.containerId !== "root") {
    const ownerId = target.containerId.split(":")[0];
    if (ownerId === blockId || (source.type === "if_else" && containsBlockId([source], ownerId))) {
      return blocks;
    }
  }
  const { blocks: stripped, removed } = removeBlock(blocks, blockId);
  if (!removed) return blocks;
  return insertBlockAt(stripped, target, removed);
}

export function duplicateBlock(blocks: AutomationBlock[], blockId: string): AutomationBlock[] {
  const result: AutomationBlock[] = [];
  for (const block of blocks) {
    if (block.id === blockId) {
      result.push(block, cloneBlockWithFreshIds(block));
    } else if (block.type === "if_else") {
      result.push({
        ...block,
        then_blocks: duplicateBlock(block.then_blocks, blockId),
        else_blocks: duplicateBlock(block.else_blocks, blockId),
      });
    } else {
      result.push(block);
    }
  }
  return result;
}

export function nudgeBlock(
  blocks: AutomationBlock[],
  blockId: string,
  direction: -1 | 1,
): AutomationBlock[] {
  const index = blocks.findIndex((b) => b.id === blockId);
  if (index !== -1) {
    const nextIndex = index + direction;
    if (nextIndex < 0 || nextIndex >= blocks.length) return blocks;
    const copy = [...blocks];
    const [item] = copy.splice(index, 1);
    copy.splice(nextIndex, 0, item);
    return copy;
  }
  return blocks.map((block) => {
    if (block.type !== "if_else") return block;
    return {
      ...block,
      then_blocks: nudgeBlock(block.then_blocks, blockId, direction),
      else_blocks: nudgeBlock(block.else_blocks, blockId, direction),
    };
  });
}

export interface DropBlockRectLike {
  dataset?: { blockId?: string };
  getBoundingClientRect: () => { top: number; height: number };
}

export interface DropContainerElementLike {
  dataset?: { dropContainer?: string };
  children: ArrayLike<DropBlockRectLike>;
}

export interface HitTestDocLike {
  elementsFromPoint?: (x: number, y: number) => ArrayLike<unknown>;
}

function isDropContainer(node: unknown): node is DropContainerElementLike {
  if (!node || typeof node !== "object") return false;
  const candidate = node as Partial<DropContainerElementLike>;
  return typeof candidate.dataset?.dropContainer === "string"
    && candidate.dataset.dropContainer.length > 0
    && candidate.children !== undefined;
}

/**
 * Resolves the innermost drop container and insertion index under pointer coordinates.
 */
export function hitTestBlockDrop(
  clientX: number,
  clientY: number,
  draggedBlockId?: string,
  doc: HitTestDocLike | undefined = typeof document !== "undefined" ? document : undefined,
): DropTarget | null {
  if (!doc?.elementsFromPoint) return null;
  const stack = Array.from(doc.elementsFromPoint(clientX, clientY));
  const container = stack.find((el) => {
    if (!isDropContainer(el)) return false;
    const id = el.dataset?.dropContainer ?? "";
    if (draggedBlockId && id.startsWith(`${draggedBlockId}:`)) return false;
    return true;
  });
  if (!container || !isDropContainer(container)) return null;

  const containerId = container.dataset!.dropContainer!;
  const items = Array.from(container.children).filter(
    (child) => typeof child.dataset?.blockId === "string" && child.dataset.blockId !== draggedBlockId,
  );
  let index = items.length;
  for (let i = 0; i < items.length; i += 1) {
    const rect = items[i].getBoundingClientRect();
    if (clientY < rect.top + rect.height / 2) {
      index = i;
      break;
    }
  }
  return { containerId, index };
}

export function findBlockInFlows(flows: AutomationFlow[], id: string): AutomationBlock | null {
  for (const flow of flows) {
    const found = findBlock(flow.blocks, id);
    if (found) return found;
  }
  return null;
}

export function updateBlockInFlows(
  flows: AutomationFlow[],
  id: string,
  updater: (block: AutomationBlock) => AutomationBlock,
): AutomationFlow[] {
  return flows.map((flow) => ({
    ...flow,
    blocks: updateBlock(flow.blocks, id, updater),
  }));
}

export function removeBlockInFlows(
  flows: AutomationFlow[],
  id: string,
): { flows: AutomationFlow[]; removed: AutomationBlock | null } {
  let removed: AutomationBlock | null = null;
  const next = flows.map((flow) => {
    const res = removeBlock(flow.blocks, id);
    if (res.removed) removed = res.removed;
    return { ...flow, blocks: res.blocks };
  });
  return { flows: next, removed };
}

export function insertBlockInFlows(
  flows: AutomationFlow[],
  target: DropTarget,
  blockToInsert: AutomationBlock,
): AutomationFlow[] {
  if (target.containerId.startsWith("flow:")) {
    const flowId = target.containerId.slice("flow:".length);
    return flows.map((flow) => {
      if (flow.id !== flowId) return flow;
      const next = [...flow.blocks];
      const clamped = Math.max(0, Math.min(target.index, next.length));
      next.splice(clamped, 0, blockToInsert);
      return { ...flow, blocks: next };
    });
  }
  return flows.map((flow) => ({
    ...flow,
    blocks: insertBlockAt(flow.blocks, target, blockToInsert),
  }));
}

export function moveBlockInFlows(
  flows: AutomationFlow[],
  blockId: string,
  target: DropTarget,
): AutomationFlow[] {
  const source = findBlockInFlows(flows, blockId);
  if (!source) return flows;
  if (!target.containerId.startsWith("flow:") && target.containerId !== "root") {
    const ownerId = target.containerId.split(":")[0];
    if (ownerId === blockId || (source.type === "if_else" && containsBlockId([source], ownerId))) {
      return flows;
    }
  }
  const { flows: stripped, removed } = removeBlockInFlows(flows, blockId);
  if (!removed) return flows;
  return insertBlockInFlows(stripped, target, removed);
}

export function duplicateBlockInFlows(flows: AutomationFlow[], blockId: string): AutomationFlow[] {
  return flows.map((flow) => ({
    ...flow,
    blocks: duplicateBlock(flow.blocks, blockId),
  }));
}

export function nudgeBlockInFlows(
  flows: AutomationFlow[],
  blockId: string,
  direction: -1 | 1,
): AutomationFlow[] {
  return flows.map((flow) => ({
    ...flow,
    blocks: nudgeBlock(flow.blocks, blockId, direction),
  }));
}
