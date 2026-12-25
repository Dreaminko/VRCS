import { request } from "../core-client/transport";
import type {
  AutomationAiChatRequest,
  AutomationAiChatResponse,
  AutomationInput,
  AutomationListResponse,
  AutomationRule,
  AutomationRunRecord,
  AutomationTestInput,
  AutomationUndoInfo,
} from "./types";

type AutomationChangeListener = () => void;
const automationChangeListeners = new Set<AutomationChangeListener>();

export function subscribeAutomationsChanged(listener: AutomationChangeListener): () => void {
  automationChangeListeners.add(listener);
  return () => {
    automationChangeListeners.delete(listener);
  };
}

function notifyAutomationsChanged(): void {
  automationChangeListeners.forEach((listener) => listener());
}

export const automationApi = {
  list(): Promise<AutomationListResponse> {
    return request<AutomationListResponse>("/api/automations");
  },

  async create(input: AutomationInput): Promise<AutomationRule> {
    const res = await request<{ automation: AutomationRule }>("/api/automations", {
      method: "POST",
      body: JSON.stringify(input),
    });
    notifyAutomationsChanged();
    return res.automation;
  },

  async update(id: string, input: AutomationInput): Promise<AutomationRule> {
    const res = await request<{ automation: AutomationRule }>(`/api/automations/${encodeURIComponent(id)}`, {
      method: "PUT",
      body: JSON.stringify(input),
    });
    notifyAutomationsChanged();
    return res.automation;
  },

  async setEnabled(id: string, enabled: boolean): Promise<{ ok: boolean; enabled: boolean }> {
    const res = await request<{ ok: boolean; enabled: boolean }>(
      `/api/automations/${encodeURIComponent(id)}/enabled`,
      {
        method: "PATCH",
        body: JSON.stringify({ enabled }),
      },
    );
    notifyAutomationsChanged();
    return res;
  },

  async reorder(ids: string[]): Promise<{ ok: boolean }> {
    const res = await request<{ ok: boolean }>("/api/automations/reorder", {
      method: "PATCH",
      body: JSON.stringify({ ids }),
    });
    notifyAutomationsChanged();
    return res;
  },

  async delete(id: string): Promise<{ ok: boolean }> {
    const res = await request<{ ok: boolean }>(`/api/automations/${encodeURIComponent(id)}`, {
      method: "DELETE",
    });
    notifyAutomationsChanged();
    return res;
  },

  async setPaused(paused: boolean): Promise<{ paused: boolean }> {
    const res = await request<{ paused: boolean }>("/api/automations/paused", {
      method: "PUT",
      body: JSON.stringify({ paused }),
    });
    notifyAutomationsChanged();
    return res;
  },

  runNow(id: string): Promise<{ run: AutomationRunRecord; undo: AutomationUndoInfo | null }> {
    return request(`/api/automations/${encodeURIComponent(id)}/run`, {
      method: "POST",
    });
  },

  async test(id: string, input: AutomationTestInput): Promise<AutomationRunRecord> {
    const res = await request<{ run: AutomationRunRecord }>(
      `/api/automations/${encodeURIComponent(id)}/test`,
      {
        method: "POST",
        body: JSON.stringify(input),
      },
    );
    return res.run;
  },

  undo(): Promise<{ undone: boolean; automation_name: string | null }> {
    return request("/api/automations/undo", {
      method: "POST",
    });
  },

  async runs(id: string, limit = 20): Promise<AutomationRunRecord[]> {
    const res = await request<{ runs: AutomationRunRecord[] }>(
      `/api/automations/${encodeURIComponent(id)}/runs?limit=${limit}`,
    );
    return res.runs;
  },

  aiChat(input: AutomationAiChatRequest): Promise<AutomationAiChatResponse> {
    return request<AutomationAiChatResponse>("/api/automations/ai/chat", {
      method: "POST",
      body: JSON.stringify(input),
    });
  },
};
