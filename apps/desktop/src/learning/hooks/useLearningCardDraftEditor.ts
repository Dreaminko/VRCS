import { learningItemEditor } from "../learning-edits";
import { useLearningItemEdits } from "../learning-store";
import type { LearningWorkspaceController } from "./useLearningWorkspace";
import type {
  LearningCardDraft,
  LearningCardType,
  LearningItem,
} from "../types";

export function useLearningCardDraftEditor(item: LearningItem, workspace: LearningWorkspaceController) {
  const itemEdit = useLearningItemEdits(item.id);
  const { cardType, templateId, draft, dirty } = learningItemEditor(item, itemEdit);
  const setTemplate = (nextCardType: LearningCardType, nextTemplateId: string | null) => {
    workspace.editItem(item.id, {
      cardType: nextCardType,
      templateId: nextTemplateId,
      draft: draft
        ? { ...draft, card_type: nextCardType, template_id: nextTemplateId ?? undefined }
        : undefined,
    });
  };
  const setCardType = (next: LearningCardType) => setTemplate(next, null);
  const update = <Key extends keyof LearningCardDraft>(
    key: Key,
    value: LearningCardDraft[Key],
  ) => {
    if (draft) workspace.editItem(item.id, { draft: { ...draft, [key]: value } });
  };
  const acceptItem = (next: LearningItem) => {
    workspace.editItem(next.id, { cardType: undefined, templateId: undefined, draft: undefined });
  };

  return { cardType, templateId, draft, dirty, setCardType, setTemplate, update, acceptItem };
}
