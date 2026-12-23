import type { ModelBinding, ModelSelection } from "./models";
import type { LearningAiSettings, Settings } from "./settings";

export const EMPTY_MODEL_BINDING: ModelBinding = { backend: "api", profile_id: null, model: "" };
export const DEFAULT_MODEL_SELECTION: ModelSelection = { ...EMPTY_MODEL_BINDING, use_default_model: true };
export const DEFAULT_LEARNING_AI: LearningAiSettings = {
  ...DEFAULT_MODEL_SELECTION, thinking_enabled: false, reasoning_control: null,
};

export function resolveModelSelection<T extends ModelSelection>(selection: T, fallback: ModelBinding): T {
  if (!selection.use_default_model) return selection;
  const resolved = {
    ...selection,
    backend: fallback.backend ?? "api",
    profile_id: fallback.profile_id,
    model: fallback.model,
  };
  if ("reasoning_control" in resolved && (
    (selection.backend ?? "api") !== (fallback.backend ?? "api")
    || selection.profile_id !== fallback.profile_id
    || selection.model !== fallback.model
    || resolved.backend === "plamo_local"
  )) {
    resolved.reasoning_control = null;
  }
  if ("thinking_enabled" in resolved && resolved.backend === "plamo_local") {
    resolved.thinking_enabled = false;
  }
  return resolved;
}

export function learningModelSelection(settings: Settings | null | undefined): LearningAiSettings {
  const selection = settings?.learning_ai ?? DEFAULT_LEARNING_AI;
  return resolveModelSelection(selection, settings?.model_defaults?.text ?? EMPTY_MODEL_BINDING);
}
