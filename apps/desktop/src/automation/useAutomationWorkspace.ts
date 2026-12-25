import { useCallback, useEffect, useState } from "react";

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

export function useAutomationWorkspace(active: boolean) {
  const [rules, setRules] = useState<AutomationRule[]>([]);
  const [paused, setPaused] = useState(false);
  const [undo, setUndo] = useState<AutomationUndoInfo | null>(null);
  const [context, setContext] = useState<AutomationContext | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);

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
      setError(reason instanceof Error ? reason.message : String(reason));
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
    const created = await automationApi.create(input);
    setRules((prev) => [...prev, created]);
    return created;
  }, []);

  const updateRule = useCallback(async (id: string, input: AutomationInput): Promise<AutomationRule> => {
    const updated = await automationApi.update(id, input);
    setRules((prev) => prev.map((item) => (item.id === id ? updated : item)));
    return updated;
  }, []);

  const toggleRule = useCallback(async (id: string, enabled: boolean) => {
    setRules((prev) => prev.map((item) => (item.id === id ? { ...item, enabled } : item)));
    try {
      await automationApi.setEnabled(id, enabled);
    } catch (reason) {
      setRules((prev) => prev.map((item) => (item.id === id ? { ...item, enabled: !enabled } : item)));
      throw reason;
    }
  }, []);

  const deleteRule = useCallback(async (id: string) => {
    await automationApi.delete(id);
    setRules((prev) => prev.filter((item) => item.id !== id));
  }, []);

  const reorderRules = useCallback(async (ids: string[]) => {
    setRules((prev) => {
      const byId = new Map(prev.map((rule) => [rule.id, rule]));
      return ids
        .map((id, index) => {
          const rule = byId.get(id);
          return rule ? { ...rule, sort_order: index } : null;
        })
        .filter((rule): rule is AutomationRule => rule !== null);
    });
    await automationApi.reorder(ids);
  }, []);

  const togglePaused = useCallback(async (nextPaused: boolean) => {
    const res = await automationApi.setPaused(nextPaused);
    setPaused(res.paused);
  }, []);

  const runRuleNow = useCallback(async (id: string): Promise<AutomationRunRecord> => {
    const res = await automationApi.runNow(id);
    setUndo(res.undo);
    return res.run;
  }, []);

  const testRule = useCallback((id: string, input: AutomationTestInput) => {
    return automationApi.test(id, input);
  }, []);

  const undoLast = useCallback(async () => {
    const res = await automationApi.undo();
    if (res.undone) setUndo(null);
    return res;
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
