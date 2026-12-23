export interface OrderableFeatureItem<K extends string = string> {
  id: K;
  enabled: boolean;
}

export interface PartitionedFeatureOrder<K extends string = string> {
  orderedIds: K[];
  enabledCount: number;
  disabledCount: number;
}

export function partitionFeatureItems<K extends string>(
  items: readonly OrderableFeatureItem<K>[],
  committedEnabled?: ReadonlyMap<K, boolean>,
): PartitionedFeatureOrder<K> {
  const enabledIds: K[] = [];
  const disabledIds: K[] = [];

  for (const item of items) {
    const isEnabled = committedEnabled?.get(item.id) ?? item.enabled;
    if (isEnabled) enabledIds.push(item.id);
    else disabledIds.push(item.id);
  }

  return {
    orderedIds: [...enabledIds, ...disabledIds],
    enabledCount: enabledIds.length,
    disabledCount: disabledIds.length,
  };
}

export function buildCommittedEnabledMap<K extends string>(
  items: readonly OrderableFeatureItem<K>[],
): Map<K, boolean> {
  return new Map(items.map((item) => [item.id, item.enabled]));
}

export function areBooleanMapsEqual<K extends string>(
  left: ReadonlyMap<K, boolean>,
  right: ReadonlyMap<K, boolean>,
): boolean {
  if (left.size !== right.size) return false;
  for (const [key, value] of left) {
    if (!right.has(key) || right.get(key) !== value) return false;
  }
  return true;
}
