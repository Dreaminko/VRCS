import { useStoreValue, type SubscribableStore } from "../external-store";

function subscribeVisibility(listener: () => void): () => void {
  if (typeof document === "undefined") return () => undefined;
  document.addEventListener("visibilitychange", listener);
  return () => document.removeEventListener("visibilitychange", listener);
}

function getDocumentHidden(): boolean {
  return typeof document !== "undefined" ? document.hidden : false;
}

const documentHiddenStore: SubscribableStore<boolean> = {
  subscribe: subscribeVisibility,
  getSnapshot: getDocumentHidden,
  getServerSnapshot: () => false,
};

export function useDocumentHidden(): boolean {
  return useStoreValue(documentHiddenStore);
}
