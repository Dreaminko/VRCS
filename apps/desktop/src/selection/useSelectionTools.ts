import { useCallback, useEffect, useRef, useState } from "react";

import type { LookupOrigin } from "../shared/protocol/lookup";
import type { ReportRuntimeError } from "../core-client/useRuntimeErrors";
import { useDictionaryLookup } from "../dictionary/useDictionaryLookup";
import { useTextSelection } from "./useTextSelection";

const MAX_DICTIONARY_QUERY_CHARS = 100;

export function useSelectionTools({
  enabled,
  dictionaryLookupEnabled,
  dictionaryCacheKey,
  reportError,
}: {
  enabled: boolean;
  dictionaryLookupEnabled: boolean;
  dictionaryCacheKey?: string;
  reportError: ReportRuntimeError;
}) {
  const enabledRef = useRef(enabled);
  enabledRef.current = enabled;
  const [tool, setTool] = useState<"dictionary" | "ai" | null>(null);
  const dictionary = useDictionaryLookup({ reportError, cacheKey: dictionaryCacheKey });
  const { clearLookup, lookupSelection } = dictionary;
  const textSelection = useTextSelection();

  const clear = useCallback(() => {
    setTool(null);
    clearLookup();
    textSelection.clearSelection();
  }, [clearLookup, textSelection.clearSelection]);

  useEffect(() => {
    if (!enabled) clear();
  }, [enabled, clear]);

  const selectText = useCallback(async (context: string, origin?: LookupOrigin) => {
    if (!enabledRef.current) return;
    const target = textSelection.captureSelection(context, origin);
    if (!target) {
      clear();
      return;
    }

    clearLookup();
    const shouldLookup = dictionaryLookupEnabled && [...target.selectedText].length <= MAX_DICTIONARY_QUERY_CHARS;
    setTool(shouldLookup ? "dictionary" : "ai");
    if (shouldLookup) await lookupSelection(target);
  }, [clear, clearLookup, dictionaryLookupEnabled, lookupSelection, textSelection.captureSelection]);

  const openAi = useCallback(async () => {
    if (!enabledRef.current) return;
    setTool("ai");
  }, []);

  const returnToDictionary = useCallback(() => {
    if (dictionary.lookup) setTool("dictionary");
  }, [dictionary.lookup]);

  return {
    tool: enabled ? tool : null,
    target: enabled ? textSelection.target : null,
    lookup: dictionary.lookup,
    lookupLoading: dictionary.loading,
    lookupError: dictionary.error,
    retryLookup: dictionary.retryLookup,
    clear,
    close: clear,
    selectText,
    openAi,
    returnToDictionary,
  };
}
