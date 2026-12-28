/**
 * Extracts selected plain text while stripping `<rt>` and `<rp>` Ruby annotation nodes
 * so dictionary lookup (Yomitan), Ask AI, and clipboard copy never include furigana.
 */
export function extractSelectionPlainText(
  selection: Selection | null | undefined,
  withinRoot?: HTMLElement | null,
): string {
  if (!selection) return "";
  if (withinRoot) {
    if (!selection.anchorNode || !selection.focusNode) return "";
    if (!withinRoot.contains(selection.anchorNode) || !withinRoot.contains(selection.focusNode)) {
      return "";
    }
  }
  if (typeof selection.getRangeAt !== "function") {
    return selection.toString().trim();
  }
  if (selection.rangeCount === 0) return "";

  const range = selection.getRangeAt(0);
  if (range.collapsed) return "";

  const fragment = range.cloneContents();
  if (typeof fragment.querySelectorAll === "function") {
    for (const node of fragment.querySelectorAll("rt, rp")) {
      node.remove();
    }
  }
  return (fragment.textContent ?? "").trim();
}
