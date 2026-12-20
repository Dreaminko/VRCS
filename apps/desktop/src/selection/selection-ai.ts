import type { SelectionTarget } from "../shared/protocol/lookup";
import type { LearningPreferences } from "../learning/hooks/useLearningWorkspace";
import type { SelectionQueryInput, SelectionQueryTurn } from "../learning/types";

export function selectionAiConfigured(preferences: LearningPreferences): boolean {
  return Boolean(preferences.profileId && preferences.model.trim());
}

export function selectionQueryInput(
  target: SelectionTarget,
  question: string,
  preferences: LearningPreferences,
  history: SelectionQueryTurn[] = [],
): SelectionQueryInput {
  const recentHistory = history
    .slice(-6)
    .map((turn) => ({ question: turn.question.trim(), answer: turn.answer.trim() }))
    .filter((turn) => turn.question && turn.answer);
  return {
    selected_text: target.selectedText,
    source_text: target.context,
    source_translation: target.origin?.translation ?? null,
    source_language: target.origin?.language ?? null,
    question: question.trim(),
    ...(recentHistory.length ? { history: recentHistory } : {}),
    profile_id: preferences.profileId,
    model: preferences.model.trim(),
    explanation_language: preferences.explanationLanguage,
    level: preferences.explanationLevel,
    thinking_enabled: preferences.thinkingEnabled,
    reasoning_control: preferences.reasoningControl,
  };
}
