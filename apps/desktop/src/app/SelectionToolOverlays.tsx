import type { Lookup, SelectionTarget } from "./app-types";
import { DictionaryPopover } from "../dictionary/DictionaryPopover";
import { SelectionAiPopover } from "../selection/SelectionAiPopover";
import { useAnimatedPresence } from "../shared/hooks/use-animated-presence";
import type { AppWorkspace } from "./useAppWorkspace";

const POPOVER_CLOSE_MS = 140;

type ActiveSelectionOverlay =
  | { kind: "dictionary"; lookup: Lookup; loading: boolean }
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
  const activeOverlay: ActiveSelectionOverlay | null = selection.lookup && selection.tool === "dictionary"
    ? { kind: "dictionary", lookup: selection.lookup, loading: selection.lookupLoading }
    : selection.target && selection.tool === "ai"
      ? { kind: "ai", target: selection.target, hasLookup: Boolean(selection.lookup) }
      : null;
  const presence = useAnimatedPresence(activeOverlay, POPOVER_CLOSE_MS);
  if (!presence.mounted || !presence.value) return null;

  const active = presence.value;
  return (
    <>
      {active.kind === "dictionary" && (
        <DictionaryPopover
          lookup={active.lookup}
          loading={active.loading}
          ankiEnabled={ankiEnabled}
          compact={compact || undefined}
          closing={presence.closing}
          onAskAi={() => void selection.openAi()}
          onAddLearning={learning.workspace.collectLookup}
          onClose={selection.close}
        />
      )}
      {active.kind === "ai" && (
        <SelectionAiPopover
          target={active.target}
          preferences={learning.workspace.preferences}
          compact={compact || undefined}
          closing={presence.closing}
          onBack={active.hasLookup ? selection.returnToDictionary : undefined}
          onAddLearning={async () => {
            // Capture the current target on click and reuse the lookup only if it belongs to the same selection.
            const target = selection.target;
            if (!target) return null;
            const lookup = selection.lookup
              && selection.lookup.selectedText === target.selectedText
              && selection.lookup.context === target.context
              ? selection.lookup
              : null;
            return learning.workspace.collectLookup(lookup ?? { ...target, term: target.selectedText, entries: [] });
          }}
          onConfigure={() => void selection.openAiSettings()}
          onClose={selection.close}
        />
      )}
    </>
  );
}
