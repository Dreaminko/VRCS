import { useCallback, useEffect, useRef, useState } from "react";

import { dictionaryApi } from "./api";
import type { DictionaryEntry } from "./types";
import type { Lookup, SelectionTarget } from "../shared/protocol/lookup";

const MAX_LOOKUP_CACHE_ENTRIES = 64;

export function useDictionaryLookup({
  reportError,
  cacheKey = "",
}: {
  reportError: (reason: unknown, fallbackKey: string, source?: string) => void;
  cacheKey?: string;
}) {
  const [lookup, setLookup] = useState<Lookup | null>(null);
  const [loading, setLoading] = useState(false);
  const requestRef = useRef(0);
  const controllerRef = useRef<AbortController | null>(null);
  const cacheRef = useRef(new Map<string, DictionaryEntry[]>());

  useEffect(() => {
    cacheRef.current.clear();
  }, [cacheKey]);

  const clearLookup = useCallback(() => {
    requestRef.current += 1;
    controllerRef.current?.abort();
    controllerRef.current = null;
    setLookup(null);
    setLoading(false);
  }, []);

  const lookupSelection = useCallback(async (target: SelectionTarget): Promise<boolean> => {
    const queryKey = target.selectedText.trim();
    const cached = queryKey ? cacheRef.current.get(queryKey) : undefined;
    if (cached) {
      cacheRef.current.delete(queryKey);
      cacheRef.current.set(queryKey, cached);
      requestRef.current += 1;
      controllerRef.current?.abort();
      controllerRef.current = null;
      setLookup({
        ...target,
        term: target.selectedText,
        entries: cached,
      });
      setLoading(false);
      return true;
    }

    const requestId = ++requestRef.current;
    controllerRef.current?.abort();
    const controller = new AbortController();
    controllerRef.current = controller;
    setLookup({
      ...target,
      term: target.selectedText,
      entries: [],
    });
    setLoading(true);
    try {
      const entries = await dictionaryApi.lookup(target.selectedText, controller.signal);
      if (requestId !== requestRef.current) return false;
      if (queryKey) {
        if (cacheRef.current.size >= MAX_LOOKUP_CACHE_ENTRIES) {
          const oldest = cacheRef.current.keys().next().value;
          if (oldest !== undefined) cacheRef.current.delete(oldest);
        }
        cacheRef.current.set(queryKey, entries);
      }
      setLookup({
        ...target,
        term: target.selectedText,
        entries,
      });
      return true;
    } catch (reason) {
      if (controller.signal.aborted || requestId !== requestRef.current) return false;
      reportError(reason, "errors.dictionary.lookup", "dictionary:lookup");
      return false;
    } finally {
      if (requestId === requestRef.current) {
        controllerRef.current = null;
        setLoading(false);
      }
    }
  }, [reportError]);

  useEffect(() => () => {
    controllerRef.current?.abort();
  }, []);

  return {
    lookup,
    loading,
    clearLookup,
    lookupSelection,
  };
}
