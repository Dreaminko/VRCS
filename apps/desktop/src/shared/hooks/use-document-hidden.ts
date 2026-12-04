import { useSyncExternalStore } from "react";

function subscribeVisibility(listener: () => void): () => void {
  if (typeof document === "undefined") return () => undefined;
  document.addEventListener("visibilitychange", listener);
  return () => document.removeEventListener("visibilitychange", listener);
}

function getDocumentHidden(): boolean {
  return typeof document !== "undefined" ? document.hidden : false;
}

export function useDocumentHidden(): boolean {
  return useSyncExternalStore(subscribeVisibility, getDocumentHidden, () => false);
}
