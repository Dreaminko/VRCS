import type { CardTemplateLayout } from "./types.ts";

export type TemplateDropZone = "front" | "back" | "pool";

export interface DropBlockLike {
  getBoundingClientRect: () => { top: number; height: number };
}

export interface DropZoneElementLike {
  dataset?: { dropZone?: string };
  querySelectorAll: (selector: string) => ArrayLike<DropBlockLike>;
}

export interface HitTestDocumentLike {
  elementsFromPoint?: (x: number, y: number) => ArrayLike<unknown>;
  querySelector?: (selector: string) => unknown;
}

function isDropZoneElement(value: unknown): value is DropZoneElementLike {
  if (!value || typeof value !== "object") return false;
  const candidate = value as Partial<DropZoneElementLike>;
  return typeof candidate.querySelectorAll === "function"
    && typeof candidate.dataset?.dropZone === "string"
    && candidate.dataset.dropZone.length > 0;
}

export function hitTestDropZone(
  clientX: number,
  clientY: number,
  fallbackZone: TemplateDropZone,
  layout: CardTemplateLayout,
  doc: HitTestDocumentLike | undefined = typeof document !== "undefined" ? document : undefined,
): { zone: TemplateDropZone; index: number } {
  const elements = typeof doc?.elementsFromPoint === "function"
    ? Array.from(doc.elementsFromPoint(clientX, clientY))
    : [];
  const hoveredZoneElement = elements.find(isDropZoneElement);
  const zone = (hoveredZoneElement?.dataset?.dropZone as TemplateDropZone | undefined) ?? fallbackZone;
  if (zone !== "front" && zone !== "back") {
    return { zone: "pool", index: 0 };
  }

  const maxIndex = zone === "front" ? layout.front.length : layout.back.length;
  const fallbackElement = !hoveredZoneElement && typeof doc?.querySelector === "function"
    ? doc.querySelector(`[data-drop-zone="${zone}"]`)
    : undefined;
  const zoneElement = hoveredZoneElement ?? (isDropZoneElement(fallbackElement) ? fallbackElement : undefined);
  if (!zoneElement) {
    return { zone, index: maxIndex };
  }

  const blockElements = Array.from(zoneElement.querySelectorAll("[data-drop-block]"));
  let index = blockElements.length;
  for (let i = 0; i < blockElements.length; i += 1) {
    const blockElement = blockElements[i];
    if (!blockElement) continue;
    const rect = blockElement.getBoundingClientRect();
    if (clientY < rect.top + rect.height / 2) {
      index = i;
      break;
    }
  }
  return { zone, index: Math.min(index, maxIndex) };
}
