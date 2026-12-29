import { useEffect, useRef, useState } from "react";

import { conversationsApi } from "./api";
import type { ConversationPreview, ConversationSummary } from "./conversations";

type CacheEntry = {
  versionKey: string;
  data: ConversationPreview;
  fetchedAt: number;
};

export const MAX_CONVERSATION_PREVIEW_CACHE_ENTRIES = 20;
const ACTIVE_REFRESH_MS = 2_000;
const SKELETON_DELAY_MS = 90;

export function useConversationPreviewCache(conversation: ConversationSummary | null) {
  const cacheRef = useRef(new Map<string, CacheEntry>());
  const [preview, setPreview] = useState<ConversationPreview | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState(false);

  const id = conversation?.id ?? null;
  const active = conversation?.active ?? false;
  const versionKey = conversation
    ? `${conversation.updatedAt}:${conversation.subtitleCount}`
    : "";

  useEffect(() => {
    if (typeof document === "undefined") return;
    const clearWhenHidden = () => {
      if (document.hidden) {
        cacheRef.current.clear();
      }
    };
    document.addEventListener("visibilitychange", clearWhenHidden);
    return () => document.removeEventListener("visibilitychange", clearWhenHidden);
  }, []);

  useEffect(() => {
    if (!id) {
      setPreview(null);
      setLoading(false);
      setError(false);
      return;
    }

    const cache = cacheRef.current;
    const cached = cache.get(id);
    if (cached) {
      // Refresh LRU insertion order.
      cache.delete(id);
      cache.set(id, cached);
      setPreview(cached.data);
      setError(false);

      const fresh = cached.versionKey === versionKey
        || (active && Date.now() - cached.fetchedAt < ACTIVE_REFRESH_MS);
      if (fresh) {
        setLoading(false);
        return;
      }
    } else {
      setPreview(null);
      setError(false);
    }

    const controller = new AbortController();
    setLoading(false);
    const skeletonTimer = !cached
      ? window.setTimeout(() => {
          if (!controller.signal.aborted) setLoading(true);
        }, SKELETON_DELAY_MS)
      : null;
    const clearSkeletonTimer = () => {
      if (skeletonTimer !== null) window.clearTimeout(skeletonTimer);
    };

    void conversationsApi.conversationPreview(id, controller.signal)
      .then((data) => {
        if (controller.signal.aborted) return;
        clearSkeletonTimer();
        cache.delete(id);
        cache.set(id, { versionKey, data, fetchedAt: Date.now() });
        while (cache.size > MAX_CONVERSATION_PREVIEW_CACHE_ENTRIES) {
          const oldestKey = cache.keys().next().value;
          if (oldestKey === undefined) break;
          cache.delete(oldestKey);
        }
        setPreview(data);
        setLoading(false);
        setError(false);
      })
      .catch((reason: unknown) => {
        clearSkeletonTimer();
        if (controller.signal.aborted) return;
        if (reason instanceof Error && reason.name === "AbortError") return;
        setLoading(false);
        if (!cached) setError(true);
      });

    return () => {
      clearSkeletonTimer();
      controller.abort();
    };
  }, [active, id, versionKey]);

  return { preview, loading, error };
}
