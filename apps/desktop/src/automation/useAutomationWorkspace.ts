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

function formatError(reason: unknown): string {
  return reason instanceof Error ? reason.message : String(reason);
}

export function useAutomationWorkspace(active: boolean) {
  const [rules, setRules] = useState<AutomationRule[]>([]);
  const [paused, setPaused] = useState(false);
  const [undo, setUndo] = useState<AutomationUndoInfo | null>(null);
  const [context, setContext] = useState<AutomationContext | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const rulesRef = useRef(rules);
  rulesRef.current = rules;

  const clearError = useCallback(() => {
    setError(null);
  }, []);

  const reportError = useCallback((reason: unknown) => {
    setError(formatError(reason));
  }, []);

  const refresh = useCallback(async () => {
    try {
      setLoading(true);
      const data = await automationApi.list();
      setRules(data.automations);
      setPaused(data.paused);
      setUndo(data.undo);
      setContext(data.context);
      setError(null);
    } catch (reason) {
      setError(formatError(reason));
    } finally {
      setLoading(false);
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
      setRules((prev) => [...prev, created]);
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
      setRules((prev) => prev.map((item) => (item.id === id ? updated : item)));
      return updated;
    } catch (reason) {
      setError(formatError(reason));
      throw reason;
    }
  }, []);

  const toggleRule = useCallback(async (id: string, enabled: boolean) => {
    setError(null);
    setRules((prev) => prev.map((item) => (item.id === id ? { ...item, enabled } : item)));
    try {
      await automationApi.setEnabled(id, enabled);
    } catch (reason) {
      setRules((prev) => prev.map((item) => (item.id === id ? { ...item, enabled: !enabled } : item)));
      setError(formatError(reason));
      throw reason;
    }
  }, []);

  const deleteRule = useCallback(async (id: string) => {
    setError(null);
    try {
      await automationApi.delete(id);
      setRules((prev) => prev.filter((item) => item.id !== id));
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
      return ids
        .map((id, index) => {
          const rule = byId.get(id);
          return rule ? { ...rule, sort_order: index } : null;
        })
        .filter((rule): rule is AutomationRule => rule !== null);
    });
    try {
      await automationApi.reorder(ids);
    } catch (reason) {
      setRules(previousRules);
      setError(formatError(reason));
      throw reason;
    }
  }, []);

  const togglePaused = useCallback(async (nextPaused: boolean) => {
    setError(null);
    try {
      const res = await automationApi.setPaused(nextPaused);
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
      if (res.undone) setUndo(null);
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
