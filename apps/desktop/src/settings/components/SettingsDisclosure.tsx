import { useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { prefersReducedMotion } from "../../shared/app-motion";

export function SettingsDisclosure({ open, children, className = "" }: {
  open: boolean;
  children: ReactNode;
  className?: string;
}) {
  const [retained, setRetained] = useState(open);
  const contentRef = useRef<HTMLDivElement | null>(null);
  const animationRef = useRef<Animation | null>(null);
  const observerRef = useRef<ResizeObserver | null>(null);
  const previousOpenRef = useRef(open);
  if (open && !retained) {
    setRetained(true);
  }
  const mounted = open || retained;

  useLayoutEffect(() => {
    const disconnectObserver = () => {
      observerRef.current?.disconnect();
      observerRef.current = null;
    };
    const changed = previousOpenRef.current !== open;
    previousOpenRef.current = open;
    const content = contentRef.current;
    const previous = animationRef.current;
    const style = content && previous ? getComputedStyle(content) : null;
    const current = style ? {
      height: style.height, opacity: style.opacity, marginBlockStart: style.marginBlockStart,
    } : null;
    disconnectObserver();
    previous?.cancel();
    animationRef.current = null;
    if (!content) return;

    if (!changed || !content.animate || prefersReducedMotion()) {
      if (!open) setRetained(false);
      content.style.overflow = "";
      return;
    }

    const parent = content.parentElement;
    const gap = parent && parent.children.length > 1 ? parseFloat(getComputedStyle(parent).rowGap) || 0 : 0;
    const collapsed = { height: "0px", opacity: 0, marginBlockStart: `${-gap}px` };
    let targetHeight = parseFloat(getComputedStyle(content).height) || 0;
    const expanded = { height: `${targetHeight}px`, opacity: 1, marginBlockStart: "0px" };
    // Include the parent's gap so removing the collapsed region does not shift its neighbors.
    content.style.overflow = "clip";
    const startAnimation = (
      from: Keyframe,
      to: Keyframe,
      duration: number,
    ) => {
      const animation = content.animate([from, to], {
        duration,
        easing: open ? "cubic-bezier(0.16, 1, 0.3, 1)" : "cubic-bezier(0.4, 0, 1, 1)",
        fill: "both",
      });
      animationRef.current = animation;
      void animation.finished.then(() => {
        if (animationRef.current !== animation) return;
        disconnectObserver();
        if (open) {
          animation.cancel();
          animationRef.current = null;
          content.style.overflow = "";
        } else {
          setRetained(false);
        }
      }, () => {});
      return animation;
    };
    startAnimation(current ?? (open ? collapsed : expanded), open ? expanded : collapsed, open ? 220 : 180);

    if (open && typeof ResizeObserver !== "undefined") {
      const observer = new ResizeObserver(() => {
        const activeAnimation = animationRef.current;
        if (!activeAnimation || activeAnimation.playState === "finished") return;
        const lastChild = content.lastElementChild;
        if (!lastChild) return;
        const paddingBottom = parseFloat(getComputedStyle(content).paddingBottom) || 0;
        const nextHeight = lastChild.getBoundingClientRect().bottom - content.getBoundingClientRect().top + paddingBottom;
        if (Math.abs(nextHeight - targetHeight) <= 1) return;
        const computed = getComputedStyle(content);
        const from = {
          height: computed.height,
          opacity: computed.opacity,
          marginBlockStart: computed.marginBlockStart,
        };
        const remaining = Math.max(80, Math.round(220 - Number(activeAnimation.currentTime ?? 0)));
        targetHeight = nextHeight;
        activeAnimation.cancel();
        startAnimation(from, { height: `${nextHeight}px`, opacity: 1, marginBlockStart: "0px" }, remaining);
      });
      for (const child of Array.from(content.children)) {
        observer.observe(child);
      }
      observerRef.current = observer;
    }
  }, [mounted, open]);

  useLayoutEffect(() => () => {
    observerRef.current?.disconnect();
    observerRef.current = null;
    animationRef.current?.cancel();
    animationRef.current = null;
  }, []);

  return mounted ? <div ref={contentRef} className={`settings-disclosure ${className}`}
    aria-hidden={!open} inert={!open}>{children}</div> : null;
}
