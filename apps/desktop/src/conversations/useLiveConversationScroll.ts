import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import type { UIEvent } from "react";

import type { Page } from "../shared/protocol/lookup";
import { prefersReducedMotion } from "../shared/app-motion";
import {
  easeReturnToBottom,
  planReturnToBottomScroll,
  shouldFollowLiveScroll,
} from "../shared/lib/live-scroll";
import { catalogConversation } from "./conversation-state";
import { getConversationCatalog, subscribeConversationCatalog } from "./conversation-store";

export function useLiveConversationScroll({
  page,
  activeConversationId,
  selectedConversationId,
  openedConversationId,
  loadingConversationSubtitles,
  selectedConversationUpdatedAt,
  focusedSubtitleId,
}: {
  page: Page;
  activeConversationId: string | null;
  selectedConversationId: string | null;
  openedConversationId: string | null;
  loadingConversationSubtitles: boolean;
  selectedConversationUpdatedAt?: string | null;
  focusedSubtitleId: number | null;
}) {
  const liveScrollRef = useRef<HTMLDivElement>(null);
  const previousLiveScrollTopRef = useRef(0);
  const followingLiveSubtitlesRef = useRef(true);
  const returnAnimationFrameRef = useRef<number | null>(null);
  const [followingLiveSubtitles, setFollowingLiveSubtitles] = useState(true);
  const liveViewportReady = page === "live"
    && focusedSubtitleId === null
    && selectedConversationId !== null
    && openedConversationId === selectedConversationId
    && !loadingConversationSubtitles;
  const liveAutoScrollActive = liveViewportReady
    && selectedConversationId === activeConversationId;

  const cancelReturnAnimation = useCallback(() => {
    if (returnAnimationFrameRef.current !== null) {
      window.cancelAnimationFrame(returnAnimationFrameRef.current);
      returnAnimationFrameRef.current = null;
    }
  }, []);

  const setFollowingLive = useCallback((following: boolean) => {
    followingLiveSubtitlesRef.current = following;
    if (!following) cancelReturnAnimation();
    setFollowingLiveSubtitles(following);
  }, [cancelReturnAnimation]);

  const scrollLiveViewToBottom = useCallback(
    (behavior: ScrollBehavior = "smooth") => {
      const scrollRegion = liveScrollRef.current;
      if (!scrollRegion) return;
      cancelReturnAnimation();
      setFollowingLive(true);
      const scrollBehavior = behavior === "smooth" && prefersReducedMotion() ? "auto" : behavior;
      const maxScrollTop = Math.max(0, scrollRegion.scrollHeight - scrollRegion.clientHeight);
      if (scrollBehavior !== "smooth" || maxScrollTop - scrollRegion.scrollTop <= 1) {
        scrollRegion.scrollTop = scrollRegion.scrollHeight;
        previousLiveScrollTopRef.current = scrollRegion.scrollTop;
        return;
      }

      const plan = planReturnToBottomScroll({
        scrollTop: scrollRegion.scrollTop,
        scrollHeight: scrollRegion.scrollHeight,
        clientHeight: scrollRegion.clientHeight,
      });
      if (plan.jumped) {
        scrollRegion.scrollTop = plan.startScrollTop;
        previousLiveScrollTopRef.current = scrollRegion.scrollTop;
      }

      const startScrollTop = scrollRegion.scrollTop;
      let startTime: number | null = null;
      const step = (timestamp: number) => {
        const region = liveScrollRef.current;
        if (!region || !followingLiveSubtitlesRef.current) {
          returnAnimationFrameRef.current = null;
          return;
        }
        if (startTime === null) startTime = timestamp;
        const progress = plan.durationMs > 0
          ? Math.min(1, (timestamp - startTime) / plan.durationMs)
          : 1;
        if (progress >= 1) {
          returnAnimationFrameRef.current = null;
          region.scrollTop = region.scrollHeight;
          previousLiveScrollTopRef.current = region.scrollTop;
          return;
        }
        const liveMax = Math.max(0, region.scrollHeight - region.clientHeight);
        const nextTop = startScrollTop + (liveMax - startScrollTop) * easeReturnToBottom(progress, plan.jumped);
        region.scrollTop = liveMax <= region.scrollTop
          ? liveMax
          : Math.max(region.scrollTop, nextTop);
        previousLiveScrollTopRef.current = region.scrollTop;
        returnAnimationFrameRef.current = window.requestAnimationFrame(step);
      };
      returnAnimationFrameRef.current = window.requestAnimationFrame(step);
    },
    [cancelReturnAnimation, setFollowingLive],
  );

  const autoScrollLiveViewToBottom = useCallback(() => {
    if (!followingLiveSubtitlesRef.current || returnAnimationFrameRef.current !== null) return;
    const scrollRegion = liveScrollRef.current;
    if (!scrollRegion) return;
    scrollRegion.scrollTo({ top: scrollRegion.scrollHeight, behavior: "auto" });
    previousLiveScrollTopRef.current = scrollRegion.scrollTop;
  }, []);

  useEffect(() => cancelReturnAnimation, [cancelReturnAnimation]);

  useLayoutEffect(() => {
    cancelReturnAnimation();
    previousLiveScrollTopRef.current = 0;
    if (page === "live") return;
    const scrollRegion = liveScrollRef.current;
    if (scrollRegion) scrollRegion.scrollTop = 0;
  }, [cancelReturnAnimation, page]);

  useLayoutEffect(() => {
    if (page !== "live" && focusedSubtitleId === null) setFollowingLive(true);
  }, [focusedSubtitleId, page, setFollowingLive]);

  useLayoutEffect(() => {
    if (!liveViewportReady) return;
    cancelReturnAnimation();
    setFollowingLive(true);
    autoScrollLiveViewToBottom();
  }, [
    cancelReturnAnimation,
    liveViewportReady,
    openedConversationId,
    selectedConversationId,
    setFollowingLive,
    autoScrollLiveViewToBottom,
  ]);

  useEffect(() => {
    if (focusedSubtitleId !== null) setFollowingLive(false);
  }, [focusedSubtitleId, setFollowingLive]);

  useEffect(() => {
    if (page !== "live") return;
    const scrollRegion = liveScrollRef.current;
    if (!scrollRegion) return;

    const pauseFollowing = () => {
      if (scrollRegion.scrollTop > 0) setFollowingLive(false);
    };
    const onWheel = (event: WheelEvent) => {
      if (!event.defaultPrevented && !event.ctrlKey && event.deltaY < 0) pauseFollowing();
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.defaultPrevented || event.altKey || event.metaKey) return;
      const target = event.target instanceof Element ? event.target : null;
      if (target && target !== document.body && target !== document.documentElement && !scrollRegion.contains(target)) return;
      if (target?.closest('input, textarea, select, [contenteditable]:not([contenteditable="false"]), [role="textbox"]')) return;
      if (event.ctrlKey && event.key !== "Home") return;
      const reverseSpace = event.key === " " && event.shiftKey
        && !target?.closest('button, a[href], [role="button"]');
      if (event.key === "ArrowUp" || event.key === "PageUp" || event.key === "Home" || reverseSpace) pauseFollowing();
    };
    const onPointerDown = (event: PointerEvent) => {
      if (event.button !== 0 || event.target !== scrollRegion) return;
      const bounds = scrollRegion.getBoundingClientRect();
      const scale = bounds.width / scrollRegion.offsetWidth;
      const contentLeft = bounds.left + scrollRegion.clientLeft * scale;
      const contentRight = contentLeft + scrollRegion.clientWidth * scale;
      if (event.clientX < contentLeft || event.clientX >= contentRight) pauseFollowing();
    };
    let touch: { x: number; y: number } | null = null;
    const onTouchStart = (event: TouchEvent) => {
      const point = event.touches.length === 1 ? event.touches[0] : null;
      touch = point ? { x: point.clientX, y: point.clientY } : null;
    };
    const onTouchMove = (event: TouchEvent) => {
      const point = event.touches.length === 1 ? event.touches[0] : null;
      if (touch && point && !event.defaultPrevented) {
        const deltaY = point.clientY - touch.y;
        if (deltaY > 1 && deltaY > Math.abs(point.clientX - touch.x)) pauseFollowing();
      }
      touch = point ? { x: point.clientX, y: point.clientY } : null;
    };
    const onTouchEnd = () => { touch = null; };

    scrollRegion.addEventListener("wheel", onWheel, { passive: true });
    scrollRegion.addEventListener("pointerdown", onPointerDown);
    scrollRegion.addEventListener("touchstart", onTouchStart, { passive: true });
    scrollRegion.addEventListener("touchmove", onTouchMove, { passive: true });
    scrollRegion.addEventListener("touchend", onTouchEnd);
    scrollRegion.addEventListener("touchcancel", onTouchEnd);
    document.addEventListener("keydown", onKeyDown);
    return () => {
      scrollRegion.removeEventListener("wheel", onWheel);
      scrollRegion.removeEventListener("pointerdown", onPointerDown);
      scrollRegion.removeEventListener("touchstart", onTouchStart);
      scrollRegion.removeEventListener("touchmove", onTouchMove);
      scrollRegion.removeEventListener("touchend", onTouchEnd);
      scrollRegion.removeEventListener("touchcancel", onTouchEnd);
      document.removeEventListener("keydown", onKeyDown);
    };
  }, [page, setFollowingLive]);

  useEffect(() => {
    if (!liveViewportReady || !followingLiveSubtitles) return;
    // Delta updates grow the preview without changing the saved conversation.
    const observer = new ResizeObserver(autoScrollLiveViewToBottom);
    const scrollRegion = liveScrollRef.current;
    if (scrollRegion) observer.observe(scrollRegion);
    const content = scrollRegion?.firstElementChild;
    // The Chatbox also changes the bottom padding while opening and closing.
    if (content) observer.observe(content, { box: "border-box" });
    return () => observer.disconnect();
  }, [
    autoScrollLiveViewToBottom,
    followingLiveSubtitles,
    liveViewportReady,
  ]);

  useEffect(() => {
    if (!liveAutoScrollActive || !followingLiveSubtitles || selectedConversationUpdatedAt === undefined || selectedConversationUpdatedAt === null) return;
    const frame = window.requestAnimationFrame(autoScrollLiveViewToBottom);
    return () => window.cancelAnimationFrame(frame);
  }, [
    autoScrollLiveViewToBottom,
    followingLiveSubtitles,
    liveAutoScrollActive,
    selectedConversationUpdatedAt,
  ]);

  useEffect(() => {
    if (selectedConversationUpdatedAt !== undefined) return;
    if (!liveAutoScrollActive || !followingLiveSubtitles || selectedConversationId === null) return;
    let lastUpdatedAt = catalogConversation(getConversationCatalog(), selectedConversationId)?.updated_at ?? null;
    let frame: number | null = null;
    const unsubscribe = subscribeConversationCatalog(() => {
      const nextUpdatedAt = catalogConversation(getConversationCatalog(), selectedConversationId)?.updated_at ?? null;
      if (nextUpdatedAt === null || nextUpdatedAt === lastUpdatedAt) return;
      lastUpdatedAt = nextUpdatedAt;
      if (frame !== null) window.cancelAnimationFrame(frame);
      frame = window.requestAnimationFrame(() => {
        frame = null;
        autoScrollLiveViewToBottom();
      });
    });
    return () => {
      unsubscribe();
      if (frame !== null) window.cancelAnimationFrame(frame);
    };
  }, [
    autoScrollLiveViewToBottom,
    followingLiveSubtitles,
    liveAutoScrollActive,
    selectedConversationId,
    selectedConversationUpdatedAt,
  ]);

  const onLiveScroll = useCallback((event: UIEvent<HTMLDivElement>) => {
    if (page !== "live") return;
    const scrollRegion = event.currentTarget;
    // Layout can clamp the offset before another translation grows the content.
    // Input pauses following; only movement back toward the bottom resumes it.
    if (!followingLiveSubtitlesRef.current && scrollRegion.scrollTop > previousLiveScrollTopRef.current) {
      setFollowingLive(shouldFollowLiveScroll(false, {
        scrollTop: scrollRegion.scrollTop,
        previousScrollTop: previousLiveScrollTopRef.current,
        scrollHeight: scrollRegion.scrollHeight,
        clientHeight: scrollRegion.clientHeight,
      }));
    }
    previousLiveScrollTopRef.current = scrollRegion.scrollTop;
  }, [page, setFollowingLive]);

  return {
    liveScrollRef,
    followingLiveSubtitles,
    scrollLiveViewToBottom,
    autoScrollLiveViewToBottom,
    onLiveScroll,
  };
}
