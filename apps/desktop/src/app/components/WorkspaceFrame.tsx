import { useLayoutEffect, useRef } from "react";
import type { ReactNode, RefObject, UIEventHandler } from "react";
import type { Page } from "../../shared/protocol/lookup";

export function WorkspaceFrame({
  page,
  toolbar,
  chatbox,
  scrollRef,
  onScroll,
  followingLive,
  children,
}: {
  page: Page;
  toolbar?: ReactNode;
  chatbox?: ReactNode;
  scrollRef: RefObject<HTMLDivElement | null>;
  onScroll: UIEventHandler<HTMLDivElement>;
  followingLive?: boolean;
  children: ReactNode;
}) {
  const frameRef = useRef<HTMLDivElement>(null);
  const toolbarRef = useRef<HTMLDivElement>(null);
  const chatboxSlotRef = useRef<HTMLDivElement>(null);
  const hasToolbar = page === "live" && Boolean(toolbar);

  useLayoutEffect(() => {
    const frame = frameRef.current;
    if (page !== "live" || !frame) return;
    const shell = frame.closest<HTMLElement>(".app-shell");
    const metricTarget = shell ?? frame;
    const dock = shell?.querySelector<HTMLElement>(":scope > .bottom-dock") ?? null;

    // Measure floating capsules in layout CSS pixels so clearances track wrapping and interface scale.
    const resize = () => {
      let dockClearance = 0;
      if (dock) {
        const frameRect = frame.getBoundingClientRect();
        const dockRect = dock.getBoundingClientRect();
        if (dockRect.height > 0 && frameRect.height > 0) {
          const zoom = frame.offsetHeight > 0 ? frameRect.height / frame.offsetHeight : 1;
          const dockGap = parseFloat(getComputedStyle(metricTarget).getPropertyValue("--bottom-dock-gap")) || 12;
          const rawOverlap = (frameRect.bottom - dockRect.top) / (zoom || 1);
          dockClearance = rawOverlap > 0 ? Math.max(0, Math.round(rawOverlap + dockGap)) : 0;
        }
      }
      const toolbarHeight = toolbarRef.current?.offsetHeight ?? 0;
      const chatboxHeight = chatboxSlotRef.current?.offsetHeight ?? 0;
      frame.style.setProperty("--live-workspace-height", `${frame.clientHeight}px`);
      frame.style.setProperty("--chatbox-composer-height", `${chatboxHeight}px`);
      if (toolbarHeight > 0) {
        frame.style.setProperty("--live-top-clearance", `${toolbarHeight + 16}px`);
      } else {
        frame.style.removeProperty("--live-top-clearance");
      }
      metricTarget.style.setProperty("--live-chatbox-height", `${chatboxHeight}px`);
      if (dock) {
        metricTarget.style.setProperty("--live-dock-clearance", `${dockClearance}px`);
      } else {
        metricTarget.style.removeProperty("--live-dock-clearance");
      }
    };

    resize();
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(resize);
    observer.observe(frame);
    if (toolbarRef.current) observer.observe(toolbarRef.current);
    if (chatboxSlotRef.current) observer.observe(chatboxSlotRef.current);
    if (dock) observer.observe(dock);
    return () => {
      observer.disconnect();
      frame.style.removeProperty("--live-top-clearance");
      metricTarget.style.removeProperty("--live-chatbox-height");
      metricTarget.style.removeProperty("--live-dock-clearance");
    };
  }, [page, hasToolbar]);

  return (
    <div className="workspace-frame" ref={frameRef}>
      {hasToolbar && <div className="live-toolbar" ref={toolbarRef}>{toolbar}</div>}
      <div
        key={page}
        className={`app-scroll-region app-scroll-region-${page}`}
        data-following-live={page === "live" && followingLive !== undefined ? String(followingLive) : undefined}
        ref={scrollRef}
        onScroll={onScroll}
      >
        <main className={`workspace workspace-${page}`}>{children}</main>
      </div>
      {page === "live" && <div className="live-chatbox-slot" ref={chatboxSlotRef}>{chatbox}</div>}
    </div>
  );
}
