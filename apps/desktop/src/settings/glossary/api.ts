import { request } from "../../core-client/transport";
import type { GlossaryEntry, GlossaryEntryOmission, GlossarySourceStatus } from "../types";

export const glossaryApi = {
  glossaryStatuses: () => request<GlossarySourceStatus[]>("/api/glossaries/status"),
  glossaryEntries: (id: string) => request<{ entries: GlossaryEntry[]; omitted?: GlossaryEntryOmission[] }>(
    `/api/glossaries/${encodeURIComponent(id)}/entries`,
  ),
  saveGlossaryEntries: (id: string, entries: GlossaryEntry[]) => request<GlossarySourceStatus[]>(
    `/api/glossaries/${encodeURIComponent(id)}/entries`,
    {
      method: "PUT",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ entries }),
    },
  ),
  refreshGlossary: (id: string) => request<unknown>(
    `/api/glossaries/${encodeURIComponent(id)}/refresh`,
    { method: "POST" },
  ),
};
