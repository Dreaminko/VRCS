import { lazy, Suspense, useCallback, useEffect, useRef, useState } from "react";
import type { Lookup, SelectionTarget } from "../shared/protocol/lookup";
import { DictionaryPopover } from "../dictionary/DictionaryPopover";
import { learningItemCaptureKeys, lookupLearningKey } from "../learning/learning";
import type { LearningItem } from "../learning/types";
import { useSelectionAiQuery } from "../selection/useSelectionAiQuery";
import { useAnimatedPresence } from "../shared/hooks/use-animated-presence";
import { createLazyModuleLoader } from "../shared/lazy-module";
import type { AppWorkspace } from "./useAppWorkspace";

const POPOVER_CLOSE_MS = 140;

const loadSelectionAiPopover = createLazyModuleLoader(() => import("../selection/SelectionAiPopover"));
const SelectionAiPopover = lazy(() => loadSelectionAiPopover().then(
  ({ SelectionAiPopover }) => ({ default: SelectionAiPopover }),
));

type ActiveSelectionOverlay =
  | { kind: "dictionary"; lookup: Lookup; loading: boolean; error: string | null }
  | { kind: "ai"; target: SelectionTarget; hasLookup: boolean };

export function SelectionToolOverlays({
  selection,
  learning,
  ankiEnabled,
  compact = false,
}: {
  selection: AppWorkspace["selection"];
  learning: AppWorkspace["learning"];
  ankiEnabled: boolean;
  compact?: boolean;
}) {
  const aiQuery = useSelectionAiQuery(learning.workspace.preferences);
  const [collectedItem, setCollectedItem] = useState<LearningItem | null>(null);
  const lastTargetRef = useRef<SelectionTarget | null>(null);

  const activeOverlay: ActiveSelectionOverlay | null = selection.lookup && selection.tool === "dictionary"
    ? { kind: "dictionary", lookup: selection.lookup, loading: selection.lookupLoading, error: selection.lookupError }
    : selection.target && selection.tool === "ai"
      ? { kind: "ai", target: selection.target, hasLookup: Boolean(selection.lookup) }
      : null;
  const presence = useAnimatedPresence(activeOverlay, POPOVER_CLOSE_MS);

  useEffect(() => {
    if (selection.target && selection.target !== lastTargetRef.current) {
      lastTargetRef.current = selection.target;
      aiQuery.reset();
      setCollectedItem(null);
      return;
    }
    if (!presence.mounted && !selection.target && lastTargetRef.current) {
      lastTargetRef.current = null;
      aiQuery.reset();
      setCollectedItem(null);
    }
  }, [aiQuery.reset, presence.mounted, selection.target]);

  const currentLookupForTarget = useCallback((target: SelectionTarget): Lookup => (
    selection.lookup
    && selection.lookup.selectedText === target.selectedText
    && selection.lookup.context === target.context
      ? selection.lookup
      : { ...target, term: target.selectedText, entries: [] }
  ), [selection.lookup]);

  const collectForLookup = useCallback(async (lookup: Lookup) => {
    const item = await learning.workspace.collectLookup(lookup);
    if (item) setCollectedItem(item);
    return item;
  }, [learning.workspace]);

  const openLearningForLookup = useCallback(async (lookup: Lookup) => {
    const key = lookupLearningKey(lookup);
    if (collectedItem && learningItemCaptureKeys(collectedItem).includes(key)) {
      learning.actions.openLearningItem(collectedItem.id, collectedItem);
      return;
    }
    const item = await learning.workspace.collectLookup(lookup);
    if (item) {
      learning.actions.openLearningItem(item.id, item);
      return;
    }
    selection.close();
    learning.actions.openLearningPage();
  }, [collectedItem, learning.actions, learning.workspace, selection]);

  if (!presence.mounted || !presence.value) return null;

  const active = presence.value;
  const activeLookup = active.kind === "dictionary"
    ? active.lookup
    : currentLookupForTarget(active.target);
  const captured = learning.workspace.isCaptured(lookupLearningKey(activeLookup));

  return (
    <>
      {active.kind === "dictionary" && (
        <DictionaryPopover
          lookup={active.lookup}
          loading={active.loading}
          error={active.error}
          onRetry={() => void selection.retryLookup()}
          ankiEnabled={ankiEnabled}
          captured={captured}
          compact={compact || undefined}
          closing={presence.closing}
          onAskAi={() => void selection.openAi()}
          onAddLearning={collectForLookup}
          onOpenLearning={!compact ? () => void openLearningForLookup(active.lookup) : undefined}
          onClose={selection.close}
        />
      )}
      {active.kind === "ai" && (
        <Suspense fallback={null}>
          <SelectionAiPopover
            target={active.target}
            preferences={learning.workspace.preferences}
            query={aiQuery}
            captured={captured}
            compact={compact || undefined}
            closing={presence.closing}
            onBack={active.hasLookup ? selection.returnToDictionary : undefined}
            onAddLearning={() => collectForLookup(currentLookupForTarget(selection.target ?? active.target))}
            onOpenLearning={!compact ? () => void openLearningForLookup(currentLookupForTarget(selection.target ?? active.target)) : undefined}
            onConfigure={() => void selection.openAiSettings()}
            onClose={selection.close}
          />
        </Suspense>
      )}
    </>
  );
}
