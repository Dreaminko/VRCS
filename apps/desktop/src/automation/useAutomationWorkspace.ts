import { useCallback, useEffect, useRef, useState } from "react";

import { subscribeCoreAutomationExecuted } from "../core-client/useCoreEventStream";
import { automationApi } from "./api";
import type {
  AutomationContext,
  AutomationInput,
  AutomationRule,
  AutomationRunRecord,
  AutomationTestInput,
  AutomationUndoInfo,
} from "./types";

interface AutomationWorkspaceCache {
  rules: AutomationRule[];
  paused: boolean;
  undo: AutomationUndoInfo | null;
  context: AutomationContext | null;
  loaded: boolean;
}

let cachedWorkspace: AutomationWorkspaceCache | null = null;
let workspaceVersion = 0;

export function resetAutomationWorkspaceCache(): void {
  cachedWorkspace = null;
  workspaceVersion += 1;
}

function updateCachedWorkspace(patch: Partial<AutomationWorkspaceCache>): void {
  workspaceVersion += 1;
  cachedWorkspace = {
    rules: cachedWorkspace?.rules ?? [],
    paused: cachedWorkspace?.paused ?? false,
    undo: cachedWorkspace?.undo ?? null,
    context: cachedWorkspace?.context ?? null,
    loaded: cachedWorkspace?.loaded ?? false,
    ...patch,
  };
}

function formatError(reason: unknown): string {
  return reason instanceof Error ? reason.message : String(reason);
}

export function useAutomationWorkspace(active: boolean) {
  const [rules, setRules] = useState<AutomationRule[]>(() => cachedWorkspace?.rules ?? []);
  const [paused, setPaused] = useState(() => cachedWorkspace?.paused ?? false);
  const [undo, setUndo] = useState<AutomationUndoInfo | null>(() => cachedWorkspace?.undo ?? null);
  const [context, setContext] = useState<AutomationContext | null>(() => cachedWorkspace?.context ?? null);
  const [loaded, setLoaded] = useState(() => cachedWorkspace?.loaded ?? false);
  const [loading, setLoading] = useState(() => active && !(cachedWorkspace?.loaded ?? false));
  const [error, setError] = useState<string | null>(null);
  const rulesRef = useRef(rules);
  rulesRef.current = rules;
  const mountedRef = useRef(true);
  const refreshSeqRef = useRef(0);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  const clearError = useCallback(() => {
    setError(null);
  }, []);

  const reportError = useCallback((reason: unknown) => {
    setError(formatError(reason));
  }, []);

  const refresh = useCallback(async () => {
    const requestSeq = ++refreshSeqRef.current;
    const requestVersion = ++workspaceVersion;
    try {
      setLoading(true);
      const data = await automationApi.list();
      if (requestVersion !== workspaceVersion) return;
      const nextCache: AutomationWorkspaceCache = {
        rules: data.automations,
        paused: data.paused,
        undo: data.undo,
        context: data.context,
        loaded: true,
      };
      cachedWorkspace = nextCache;
      if (!mountedRef.current) return;
      setRules(nextCache.rules);
      setPaused(nextCache.paused);
      setUndo(nextCache.undo);
      setContext(nextCache.context);
      setLoaded(true);
      setError(null);
    } catch (reason) {
      if (!mountedRef.current || requestSeq !== refreshSeqRef.current) return;
      setError(formatError(reason));
    } finally {
      if (mountedRef.current && requestSeq === refreshSeqRef.current) {
        setLoading(false);
      }
    }
  }, []);

  useEffect(() => {
    if (!active) return;
    void refresh();
  }, [active, refresh]);

  useEffect(() => {
    if (!active) return;
    return subscribeCoreAutomationExecuted(() => {
      void refresh();
    });
  }, [active, refresh]);

  const createRule = useCallback(async (input: AutomationInput): Promise<AutomationRule> => {
    setError(null);
    try {
      const created = await automationApi.create(input);
      setRules((prev) => {
        const next = [...prev, created];
        updateCachedWorkspace({ rules: next });
        return next;
      });
      return created;
    } catch (reason) {
      setError(formatError(reason));
      throw reason;
    }
  }, []);

  const updateRule = useCallback(async (id: string, input: AutomationInput): Promise<AutomationRule> => {
    setError(null);
    try {
      const updated = await automationApi.update(id, input);
      setRules((prev) => {
        const next = prev.map((item) => (item.id === id ? updated : item));
        updateCachedWorkspace({ rules: next });
        return next;
      });
      return updated;
    } catch (reason) {
      setError(formatError(reason));
      throw reason;
    }
  }, []);

  const toggleRule = useCallback(async (id: string, enabled: boolean) => {
    setError(null);
    setRules((prev) => {
      const next = prev.map((item) => (item.id === id ? { ...item, enabled } : item));
      updateCachedWorkspace({ rules: next });
      return next;
    });
    try {
      await automationApi.setEnabled(id, enabled);
    } catch (reason) {
      setRules((prev) => {
        const next = prev.map((item) => (item.id === id ? { ...item, enabled: !enabled } : item));
        updateCachedWorkspace({ rules: next });
        return next;
      });
      setError(formatError(reason));
      throw reason;
    }
  }, []);

  const deleteRule = useCallback(async (id: string) => {
    setError(null);
    try {
      await automationApi.delete(id);
      setRules((prev) => {
        const next = prev.filter((item) => item.id !== id);
        updateCachedWorkspace({ rules: next });
        return next;
      });
    } catch (reason) {
      setError(formatError(reason));
      throw reason;
    }
  }, []);

  const reorderRules = useCallback(async (ids: string[]) => {
    let previousRules = rulesRef.current;
    setError(null);
    setRules((prev) => {
      previousRules = prev;
      const byId = new Map(prev.map((rule) => [rule.id, rule]));
      const next = ids
        .map((id, index) => {
          const rule = byId.get(id);
          return rule ? { ...rule, sort_order: index } : null;
        })
        .filter((rule): rule is AutomationRule => rule !== null);
      updateCachedWorkspace({ rules: next });
      return next;
    });
    try {
      await automationApi.reorder(ids);
    } catch (reason) {
      updateCachedWorkspace({ rules: previousRules });
      setRules(previousRules);
      setError(formatError(reason));
      throw reason;
    }
  }, []);

  const togglePaused = useCallback(async (nextPaused: boolean) => {
    setError(null);
    try {
      const res = await automationApi.setPaused(nextPaused);
      updateCachedWorkspace({ paused: res.paused });
      setPaused(res.paused);
    } catch (reason) {
      setError(formatError(reason));
      throw reason;
    }
  }, []);

  const runRuleNow = useCallback(async (id: string): Promise<AutomationRunRecord> => {
    setError(null);
    try {
      const res = await automationApi.runNow(id);
      updateCachedWorkspace({ undo: res.undo });
      setUndo(res.undo);
      return res.run;
    } catch (reason) {
      setError(formatError(reason));
      throw reason;
    }
  }, []);

  const testRule = useCallback((id: string, input: AutomationTestInput) => {
    return automationApi.test(id, input);
  }, []);

  const undoLast = useCallback(async () => {
    setError(null);
    try {
      const res = await automationApi.undo();
      if (res.undone) {
        updateCachedWorkspace({ undo: null });
        setUndo(null);
      }
      return res;
    } catch (reason) {
      setError(formatError(reason));
      throw reason;
    }
  }, []);

  const loadRuns = useCallback((id: string) => {
    return automationApi.runs(id, 20);
  }, []);

  return {
    rules,
    paused,
    undo,
    context,
    loaded,
    loading,
    error,
    clearError,
    reportError,
    refresh,
    createRule,
    updateRule,
    toggleRule,
    deleteRule,
    reorderRules,
    togglePaused,
    runRuleNow,
    testRule,
    undoLast,
    loadRuns,
  };
}
