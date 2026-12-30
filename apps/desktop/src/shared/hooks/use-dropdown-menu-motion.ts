import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { prefersReducedMotion } from "../app-motion";

export function useDropdownMenuMotion(open: boolean, ready = true) {
  const [retained, setRetained] = useState(false);
  const menuRef = useRef<HTMLDivElement | null>(null);
  const animationRef = useRef<Animation | null>(null);
  const mounted = open || retained;

  // Arm exit retention after the opening frame paints so opening does not trigger an extra
  // synchronous re-render inside useLayoutEffect.
  useEffect(() => {
    if (!open || !ready) return;
    if (prefersReducedMotion()) return;
    setRetained(true);
  }, [open, ready]);

  useLayoutEffect(() => {
    const menu = menuRef.current;
    const previous = animationRef.current;
    const style = menu && previous ? getComputedStyle(menu) : null;
    const current = style ? { opacity: style.opacity, transform: style.transform } : null;
    previous?.cancel();
    animationRef.current = null;
    if (!menu || !ready) {
      if (!open) setRetained(false);
      return;
    }

    if (!menu.animate || prefersReducedMotion()) {
      if (!open) setRetained(false);
      return;
    }

    const yShift = menu.dataset.side === "above" ? 6 : -6;
    const collapsed = {
      opacity: 0,
      transform: `translateY(${yShift}px) scale(0.97, 0.94)`,
    };
    const expanded = { opacity: 1, transform: "translateY(0) scale(1, 1)" };
    const animation = menu.animate([
      current ?? (open ? collapsed : expanded),
      open ? expanded : collapsed,
    ], {
      duration: open ? 180 : 120,
      easing: open ? "cubic-bezier(0.16, 1, 0.3, 1)" : "cubic-bezier(0.4, 0, 1, 1)",
      fill: "both",
    });
    animationRef.current = animation;
    void animation.finished.then(() => {
      if (animationRef.current !== animation) return;
      if (open) {
        animation.cancel();
        animationRef.current = null;
      } else {
        setRetained(false);
      }
    }, () => {});
  }, [mounted, open, ready]);

  useLayoutEffect(() => () => animationRef.current?.cancel(), []);

  return { menuRef, mounted };
}
