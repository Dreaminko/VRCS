export const CONNECTIONS_COLLAPSED_STORAGE_KEY = "vrcs.connectionsCollapsedCards";

export const CONNECTION_FEATURE_IDS = [
  "osc",
  "osc_inbound",
  "unitext",
  "anki",
  "vrcx",
  "external_api",
  "mcp",
  "lan_server",
  "lan_display",
] as const;

export type ConnectionFeatureId = (typeof CONNECTION_FEATURE_IDS)[number];

const VALID_IDS = new Set<string>(CONNECTION_FEATURE_IDS);

export function readCollapsedConnectionCards(): Set<ConnectionFeatureId> {
  try {
    const raw = window.localStorage.getItem(CONNECTIONS_COLLAPSED_STORAGE_KEY);
    const parsed: unknown = JSON.parse(raw ?? "null");
    if (!Array.isArray(parsed)) return new Set();
    return new Set(
      parsed.filter((id): id is ConnectionFeatureId => typeof id === "string" && VALID_IDS.has(id)),
    );
  } catch {
    return new Set();
  }
}

export function saveCollapsedConnectionCards(collapsed: ReadonlySet<ConnectionFeatureId>): void {
  try {
    window.localStorage.setItem(
      CONNECTIONS_COLLAPSED_STORAGE_KEY,
      JSON.stringify([...collapsed]),
    );
  } catch {
    // Keep in-memory state when localStorage is unavailable.
  }
}

export function shouldToggleHeadingCollapse(target: EventTarget | null): boolean {
  if (!(target instanceof Element)) return false;
  return !target.closest("button, a, input, select, textarea, label, [role='switch']");
}
