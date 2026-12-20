import { useLayoutEffect, useRef } from "react";
import type { ReactNode, RefObject, UIEventHandler } from "react";
import type { Page } from "../../shared/protocol/lookup";

export function WorkspaceFrame({ page, toolbar, chatbox, scrollRef, onScroll, children }: {
  page: Page;
  toolbar?: ReactNode;
  chatbox?: ReactNode;
  scrollRef: RefObject<HTMLDivElement | null>;
  onScroll: UIEventHandler<HTMLDivElement>;
  children: ReactNode;
}) {
  const frameRef = useRef<HTMLDivElement>(null);
  const chatboxSlotRef = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const frame = frameRef.current;
    if (page !== "live" || !frame) return;
    // Use available layout pixels so panel limits also follow interface scaling.
    const resize = () => {
      frame.style.setProperty("--live-workspace-height", `${frame.clientHeight}px`);
      frame.style.setProperty("--chatbox-composer-height", `${chatboxSlotRef.current?.offsetHeight ?? 0}px`);
    };
    resize();
    const observer = new ResizeObserver(resize);
    observer.observe(frame);
    if (chatboxSlotRef.current) observer.observe(chatboxSlotRef.current);
    return () => observer.disconnect();
  }, [page]);

  return <div className="workspace-frame" ref={frameRef}>
    {page === "live" && toolbar && <div className="live-toolbar">{toolbar}</div>}
    <div key={page} className={`app-scroll-region app-scroll-region-${page}`} ref={scrollRef} onScroll={onScroll}>
      <main className={`workspace workspace-${page}`}>{children}</main>
    </div>
    {page === "live" && <div className="live-chatbox-slot" ref={chatboxSlotRef}>{chatbox}</div>}
  </div>;
}
