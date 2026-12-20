/**
 * Restores a previously removed item into the latest list at its original index.
 * Returns the original list reference unchanged when an equivalent item already exists
 * or when restoring would exceed an optional maximum list length.
 */
export function restoreListItemAtIndex<T>(
  current: readonly T[],
  item: T,
  originalIndex: number,
  isDuplicate: (existing: T) => boolean,
  maxLength?: number,
): T[] {
  if (current.some(isDuplicate)) return current as T[];
  if (maxLength !== undefined && current.length >= maxLength) return current as T[];
  const insertAt = Math.min(Math.max(0, originalIndex), current.length);
  const next = [...current];
  next.splice(insertAt, 0, item);
  return next;
}
