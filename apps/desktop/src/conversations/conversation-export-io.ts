import { invoke, isTauri } from "@tauri-apps/api/core";

import type { ConversationExportFormat } from "./conversation-export";

export async function saveConversationExportFile(
  defaultName: string,
  format: ConversationExportFormat,
  contents: string,
): Promise<boolean> {
  if (isTauri()) {
    return invoke<boolean>("write_conversation_export_file", {
      defaultName,
      format,
      contents,
    });
  }
  const mimeType = format === "json"
    ? "application/json;charset=utf-8"
    : "text/plain;charset=utf-8";
  const url = URL.createObjectURL(new Blob([contents], { type: mimeType }));
  const link = document.createElement("a");
  link.href = url;
  link.download = defaultName;
  document.body.appendChild(link);
  link.click();
  link.remove();
  URL.revokeObjectURL(url);
  return true;
}
