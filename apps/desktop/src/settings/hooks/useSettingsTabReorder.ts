import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";

import { useAnimatedList } from "../../shared/hooks/use-animated-list";
import { moveSettingsTab, readSettingsTabOrder, saveSettingsTabOrder } from "../settings-tab-order";
import type { SettingsCategory } from "../settings-types";

const TAB_REORDER_MOTION_MS = 220;

export function useSettingsTabReorder(visibleCategories: readonly SettingsCategory[]) {
  const [order, setOrder] = useState(readSettingsTabOrder);
  const [editing, setEditing] = useState(false);
  const containerRef = useRef<HTMLDivElement | null>(null);
  const pendingFocusRef = useRef<HTMLElement | null>(null);

  const visibleOrder = useMemo(
    () => order.filter((id) => visibleCategories.includes(id)),
    [order, visibleCategories],
  );

  const animatedList = useAnimatedList(visibleOrder, true, {
    motionMs: TAB_REORDER_MOTION_MS,
  });

  const exitEditing = useCallback(() => {
    setEditing(false);
  }, []);

  const toggleEditing = useCallback(() => {
    setEditing((current) => !current);
  }, []);

  const canMoveTab = useCallback((category: SettingsCategory, direction: -1 | 1): boolean => {
    const index = visibleOrder.indexOf(category);
    if (index < 0) return false;
    const targetIndex = index + direction;
    return targetIndex >= 0 && targetIndex < visibleOrder.length;
  }, [visibleOrder]);

  const moveTab = useCallback((category: SettingsCategory, direction: -1 | 1): boolean => {
    const index = visibleOrder.indexOf(category);
    const target = visibleOrder[index + direction];
    if (index < 0 || !target) return false;

    const active = document.activeElement;
    if (active instanceof HTMLElement && containerRef.current?.contains(active)) {
      pendingFocusRef.current = active;
    }

    const next = moveSettingsTab(order, category, target);
    if (next === order) return false;
    setOrder(next);
    saveSettingsTabOrder(next);
    return true;
  }, [order, visibleOrder]);

  useLayoutEffect(() => {
    const target = pendingFocusRef.current;
    pendingFocusRef.current = null;
    if (
      target
      && target.isConnected
      && containerRef.current?.contains(target)
      && document.activeElement !== target
    ) {
      target.focus({ preventScroll: true });
    }
  }, [order]);

  useEffect(() => {
    if (!editing) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.preventDefault();
        setEditing(false);
      }
    };
    const onOutsidePointerDown = (event: PointerEvent) => {
      if (event.target instanceof Node && !containerRef.current?.contains(event.target)) {
        setEditing(false);
      }
    };
    document.addEventListener("keydown", onKeyDown, true);
    document.addEventListener("pointerdown", onOutsidePointerDown, true);
    return () => {
      document.removeEventListener("keydown", onKeyDown, true);
      document.removeEventListener("pointerdown", onOutsidePointerDown, true);
    };
  }, [editing]);

  return {
    order,
    editing,
    containerRef,
    bindContainerRef: animatedList.bindContainerRef,
    bindItemRef: animatedList.bindItemRef,
    toggleEditing,
    exitEditing,
    canMoveTab,
    moveTab,
  };
}
