import { useEffect, useId, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { INTERFACE_LAYOUT_CHANGE_EVENT } from "../interface-scale";

type Tooltip = { target: HTMLElement; label: string; keyboard: boolean };

// Bottom dock buttons paint their own tooltips with CSS.
const SELECTOR = "[data-tooltip]:not(.bottom-dock .dock-button)";
const COLD_OPEN_DELAY_MS = 260;
const WARM_OPEN_DELAY_MS = 55;
const WARM_COOLDOWN_MS = 380;

function isElementOverflowing(node: HTMLElement): boolean {
  return node.scrollWidth > node.clientWidth + 1 || node.scrollHeight > node.clientHeight + 1;
}

function isTooltipTargetOverflowing(element: HTMLElement): boolean {
  if (!element.hasAttribute("data-tooltip-overflow")) return true;
  if (isElementOverflowing(element)) return true;
  for (let index = 0; index < element.children.length; index += 1) {
    const child = element.children[index];
    if (child instanceof HTMLElement && isElementOverflowing(child)) {
      return true;
    }
  }
  return false;
}

export function ControlTooltip() {
  const [tooltip, setTooltip] = useState<Tooltip | null>(null);
  const tooltipRef = useRef<HTMLDivElement>(null);
  const hideRef = useRef<() => void>(() => undefined);
  const id = useId();

  useEffect(() => {
    let target: HTMLElement | null = null;
    let timer: number | undefined;
    let observer: MutationObserver | undefined;
    let warmUntil = 0;
    let wasVisible = false;
    const hide = () => {
      window.clearTimeout(timer);
      observer?.disconnect();
      if (wasVisible) {
        warmUntil = performance.now() + WARM_COOLDOWN_MS;
        wasVisible = false;
      }
      target = null;
      setTooltip(null);
    };
    hideRef.current = hide;
    const labelFor = (element: HTMLElement) => element.isConnected
      && !element.matches('[aria-haspopup]:not([aria-haspopup="false"])[aria-expanded="true"]')
      && isTooltipTargetOverflowing(element)
      ? element.dataset.tooltip?.trim() : undefined;
    const show = (element: HTMLElement | null, keyboard = false) => {
      if (element === target) return;
      const warm = wasVisible || performance.now() < warmUntil;
      hide();
      if (!element || !labelFor(element)) return;
      target = element;
      const reveal = () => {
        const label = labelFor(element);
        if (!label) {
          hide();
          return;
        }
        wasVisible = true;
        setTooltip({ target: element, label, keyboard });
        observer?.disconnect();
        observer = new MutationObserver((records) => {
          if (!element.isConnected) {
            hide();
            return;
          }
          if (!records.some(record => record.type === "attributes")) return;
          const nextLabel = labelFor(element);
          if (!nextLabel) hide();
          else setTooltip(current => current?.target === element && current.label !== nextLabel
            ? { ...current, label: nextLabel } : current);
        });
        observer.observe(element, {
          attributes: true,
          attributeFilter: ["data-tooltip", "aria-haspopup", "aria-expanded", "disabled"],
        });
        for (let node = element.parentNode; node; node = node.parentNode) {
          observer.observe(node, { childList: true });
        }
      };
      if (keyboard) reveal();
      else timer = window.setTimeout(reveal, warm ? WARM_OPEN_DELAY_MS : COLD_OPEN_DELAY_MS);
    };
    const closest = (node: EventTarget | null) => node instanceof Element
      ? node.closest<HTMLElement>(SELECTOR) : null;
    const over = (event: PointerEvent) => {
      if (event.pointerType !== "touch") show(closest(event.target));
    };
    const out = (event: PointerEvent) => {
      if (target && !(event.relatedTarget instanceof Node && target.contains(event.relatedTarget))) hide();
    };
    const focus = (event: FocusEvent) => {
      const element = closest(event.target);
      if (element?.matches(":focus-visible")) show(element, true);
    };
    const key = (event: KeyboardEvent) => { if (event.key === "Escape") hide(); };
    document.addEventListener("pointerover", over);
    document.addEventListener("pointerout", out);
    document.addEventListener("focusin", focus);
    document.addEventListener("focusout", hide);
    document.addEventListener("pointerdown", hide, true);
    document.addEventListener("click", hide, true);
    document.addEventListener("keydown", key, true);
    document.addEventListener("scroll", hide, true);
    document.addEventListener("visibilitychange", hide);
    window.addEventListener("blur", hide);
    window.addEventListener("resize", hide);
    window.addEventListener(INTERFACE_LAYOUT_CHANGE_EVENT, hide);
    return () => {
      window.clearTimeout(timer);
      observer?.disconnect();
      document.removeEventListener("pointerover", over);
      document.removeEventListener("pointerout", out);
      document.removeEventListener("focusin", focus);
      document.removeEventListener("focusout", hide);
      document.removeEventListener("pointerdown", hide, true);
      document.removeEventListener("click", hide, true);
      document.removeEventListener("keydown", key, true);
      document.removeEventListener("scroll", hide, true);
      document.removeEventListener("visibilitychange", hide);
      window.removeEventListener("blur", hide);
      window.removeEventListener("resize", hide);
      window.removeEventListener(INTERFACE_LAYOUT_CHANGE_EVENT, hide);
    };
  }, []);

  useLayoutEffect(() => {
    const element = tooltipRef.current;
    if (!tooltip || !element) return;
    const { target } = tooltip;
    const position = () => {
      if (!target.isConnected) {
        hideRef.current();
        return;
      }
      const rect = target.getBoundingClientRect();
      const gutter = 8;
      const gap = 10;
      const viewportWidth = window.innerWidth;
      const viewportHeight = window.innerHeight;
      const maxWidth = target.hasAttribute("data-tooltip-prose") ? 320 : 220;
      element.style.maxWidth = `${Math.max(0, Math.min(maxWidth, viewportWidth - gutter * 2))}px`;
      element.style.setProperty("--tooltip-max-height", `${Math.max(0, viewportHeight - gutter * 2)}px`);
      const width = element.offsetWidth;
      const height = element.offsetHeight;
      const center = rect.left + rect.width / 2;
      const above = rect.top - gap - height;
      const below = rect.bottom + gap;
      const side = below + height <= viewportHeight - gutter || above < gutter ? "bottom" : "top";
      const left = Math.max(gutter, Math.min(center - width / 2, viewportWidth - width - gutter));
      const top = Math.max(gutter, Math.min(side === "bottom" ? below : above, viewportHeight - height - gutter));
      element.style.left = `${left}px`;
      element.style.top = `${top}px`;
      element.style.setProperty("--tooltip-arrow-left", `${Math.max(12, Math.min(center - left, width - 12))}px`);
      element.dataset.side = side;
    };
    position();
    const observer = new ResizeObserver(position);
    observer.observe(element);
    observer.observe(target);

    const description = target.getAttribute("aria-describedby")?.split(/\s+/).filter(Boolean) ?? [];
    target.setAttribute("aria-describedby", [...description, id].join(" "));
    return () => {
      observer.disconnect();
      const remaining = target.getAttribute("aria-describedby")?.split(/\s+/).filter(value => value && value !== id);
      if (remaining?.length) target.setAttribute("aria-describedby", remaining.join(" "));
      else target.removeAttribute("aria-describedby");
    };
  }, [tooltip, id]);

  const prose = tooltip?.target.hasAttribute("data-tooltip-prose") ?? false;
  return tooltip && createPortal(
    <div ref={tooltipRef} id={id} role="tooltip" className={`control-tooltip${tooltip.keyboard ? " keyboard" : ""}${prose ? " prose" : ""}`}>
      <span className="control-tooltip-label">{tooltip.label}</span>
    </div>,
    document.body,
  );
}
