import type { TFunction } from "i18next";

import type { AnkiStatus } from "../anki/types";
import type {
  ApiProfileView,
  AsrSettings,
  ProviderDefinition,
  QwenModelRecord,
  QwenRuntimeStatus,
} from "../providers/types";
import type { Settings } from "./types";
import { formatBytes } from "../shared/lib/format-bytes.ts";
import type { DropdownOption } from "../shared/ui/DropdownField";

export { formatBytes };
import { profileDropdownOption } from "./model-selection.ts";
import {
  MANAGED_QWEN_RECOGNITION_SOURCE,
  currentRecognitionProfile,
  recognitionProfiles,
  recognitionSourceValue as dynamicRecognitionSourceValue,
  selectRecognitionProfile,
} from "../providers/recognition-services.ts";
import type {
  DebugRow,
  SettingOption,
} from "./settings-types";

export function recognitionSourceValue(asr: Settings["asr"]): string {
  return dynamicRecognitionSourceValue(asr);
}

export function selectRecognitionSource(
  asr: Settings["asr"],
  source: string,
  profiles: ApiProfileView[],
  definitions: ProviderDefinition[],
): Settings["asr"] {
  return selectRecognitionProfile(asr, source, profiles, definitions);
}

export function createRecognitionSourceOptions({
  asr,
  apiProfiles,
  qwenSupported,
  labels,
}: {
  asr: Settings["asr"];
  apiProfiles: ApiProfileView[];
  qwenSupported: boolean;
  labels: {
    managedQwen: string;
    qwenUnavailable: string;
    selectApiProfile: string;
    unavailable: string;
  };
}): DropdownOption[] {
  const recognitionSource = recognitionSourceValue(asr);
  const usesManagedQwen = asr.backend === "qwen_local_managed";
  const eligibleProfiles = recognitionProfiles(apiProfiles);
  const selectedProfile = usesManagedQwen ? undefined : currentRecognitionProfile(asr, apiProfiles);
  const unavailable = !usesManagedQwen
    && Boolean(recognitionSource)
    && !eligibleProfiles.some((profile) => profile.id === recognitionSource);
  const options: DropdownOption[] = [
    {
      value: MANAGED_QWEN_RECOGNITION_SOURCE,
      label: labels.managedQwen,
      disabled: !qwenSupported,
      description: !qwenSupported ? labels.qwenUnavailable : undefined,
    },
    ...eligibleProfiles.map(profileDropdownOption),
    ...(unavailable ? [{
      value: recognitionSource,
      label: selectedProfile?.name ?? recognitionSource,
      description: labels.unavailable,
    }] : []),
  ];
  if (!recognitionSource) {
    options.unshift({ value: "", label: labels.selectApiProfile });
  }
  return options;
}

export function managedQwenReady(
  selected: AsrSettings["managed_qwen"],
  models: QwenModelRecord[],
  runtime: QwenRuntimeStatus | null,
  modelsReady: boolean,
): boolean {
  return modelsReady
    && Boolean(runtime?.available)
    && models.some((model) => model.id === selected.package_id && model.status === "installed");
}

export type AnkiFieldIssue =
  | { kind: "unselected" }
  | { kind: "missing"; value: string }
  | { kind: "duplicate" };

export interface AnkiFieldIssues {
  deck: AnkiFieldIssue | null;
  model: AnkiFieldIssue | null;
  front_field: AnkiFieldIssue | null;
  back_field: AnkiFieldIssue | null;
}

export function createAnkiOptions(
  status: AnkiStatus | null,
  settings: Settings["anki"],
): {
  decks: string[];
  models: SettingOption[];
  frontFields: SettingOption[];
  backFields: SettingOption[];
} {
  const connected = Boolean(status?.connected);
  const mergeValid = (values: string[], current: string): string[] => {
    const trimmed = current.trim();
    const keepCurrent = Boolean(trimmed) && (!connected || values.includes(current));
    return Array.from(new Set(keepCurrent ? [current, ...values] : values));
  };
  const toOptions = (values: string[], current: string): SettingOption[] =>
    mergeValid(values, current).map((value) => ({ value, label: value }));

  const availableFields = status?.fields ?? [];
  const keepFrontCurrent = Boolean(settings.front_field.trim())
    && (!connected || availableFields.includes(settings.front_field));
  const keepBackCurrent = Boolean(settings.back_field.trim())
    && (!connected || availableFields.includes(settings.back_field));

  return {
    decks: mergeValid(status?.decks ?? [], settings.deck),
    models: toOptions(status?.models ?? [], settings.model),
    frontFields: Array.from(
      new Set([
        ...(keepFrontCurrent ? [settings.front_field] : []),
        ...availableFields.filter((field) => field !== settings.back_field),
      ]),
    ).map((value) => ({ value, label: value })),
    backFields: Array.from(
      new Set([
        ...(keepBackCurrent ? [settings.back_field] : []),
        ...availableFields.filter((field) => field !== settings.front_field),
      ]),
    ).map((value) => ({ value, label: value })),
  };
}

export function deriveAnkiFieldIssues(
  status: AnkiStatus | null,
  settings: Settings["anki"],
): AnkiFieldIssues {
  const connected = Boolean(status?.connected);
  const deckTrimmed = settings.deck.trim();
  const modelTrimmed = settings.model.trim();
  const frontTrimmed = settings.front_field.trim();
  const backTrimmed = settings.back_field.trim();

  const deck: AnkiFieldIssue | null = !deckTrimmed
    ? { kind: "unselected" }
    : connected && !(status?.decks ?? []).includes(settings.deck)
      ? { kind: "missing", value: settings.deck }
      : null;

  const modelExists = Boolean(modelTrimmed) && (!connected || (status?.models ?? []).includes(settings.model));
  const model: AnkiFieldIssue | null = !modelTrimmed
    ? { kind: "unselected" }
    : connected && !modelExists
      ? { kind: "missing", value: settings.model }
      : null;

  const fieldsLoaded = connected && modelExists;
  const availableFields = status?.fields ?? [];
  const duplicateFields = Boolean(frontTrimmed)
    && Boolean(backTrimmed)
    && settings.front_field === settings.back_field;

  const resolveFieldIssue = (raw: string, trimmed: string): AnkiFieldIssue | null => {
    if (!trimmed) return { kind: "unselected" };
    if (connected && !modelExists) return { kind: "unselected" };
    if (fieldsLoaded && !availableFields.includes(raw)) {
      return { kind: "missing", value: raw };
    }
    if (duplicateFields) return { kind: "duplicate" };
    return null;
  };

  return {
    deck,
    model,
    front_field: resolveFieldIssue(settings.front_field, frontTrimmed),
    back_field: resolveFieldIssue(settings.back_field, backTrimmed),
  };
}

export function resolveAutoPrefilledAnkiFields(
  anki: Settings["anki"],
  status: AnkiStatus | null,
): Pick<Settings["anki"], "front_field" | "back_field"> | null {
  if (!status?.connected || !anki.model.trim() || !status.models.includes(anki.model)) {
    return null;
  }
  const fields = status.fields;
  if (fields.length === 0) {
    return null;
  }
  if (fields.length === 1) {
    const onlyField = fields[0]!;
    const frontValid = Boolean(anki.front_field.trim()) && fields.includes(anki.front_field);
    if (frontValid && !anki.back_field.trim()) {
      return null;
    }
    const next = { front_field: onlyField, back_field: "" };
    return next.front_field === anki.front_field && next.back_field === anki.back_field
      ? null
      : next;
  }
  const frontValid = Boolean(anki.front_field.trim()) && fields.includes(anki.front_field);
  const backValid = Boolean(anki.back_field.trim())
    && fields.includes(anki.back_field)
    && (!frontValid || anki.back_field !== anki.front_field);
  if (frontValid && backValid) {
    return null;
  }
  const nextFront = frontValid
    ? anki.front_field
    : (fields.find((field) => !backValid || field !== anki.back_field) ?? fields[0]!);
  const nextBack = backValid && anki.back_field !== nextFront
    ? anki.back_field
    : (fields.find((field) => field !== nextFront) ?? "");
  if (nextFront === anki.front_field && nextBack === anki.back_field) {
    return null;
  }
  return {
    front_field: nextFront,
    back_field: nextBack,
  };
}

export function createDebugRows({
  draft,
  modelStatus,
  disabled,
  outputDeviceCount,
  microphoneDeviceCount,
  dictionaryCount,
  locale,
  t,
}: {
  draft: Settings;
  modelStatus: string;
  disabled: boolean;
  outputDeviceCount: number;
  microphoneDeviceCount: number;
  dictionaryCount: number;
  locale: string;
  t: TFunction;
}): DebugRow[] {
  return [
    { label: t("settings.debug.schema"), value: `v${draft.schema_version}` },
    { label: t("settings.debug.coreAddress"), value: `${draft.server.host}:${draft.server.port}` },
    { label: t("settings.debug.databasePath"), value: draft.storage.database_path },
    { label: t("settings.debug.modelDirectory"), value: draft.storage.model_directory },
    { label: t("settings.debug.sampleRate"), value: `${new Intl.NumberFormat(locale).format(draft.audio.sample_rate)} Hz` },
    { label: t("settings.debug.silence"), value: t("units.seconds", { value: draft.vad.silence_seconds.toFixed(1) }) },
    { label: t("settings.debug.maxSegment"), value: t("units.seconds", { value: draft.vad.max_speech_seconds }) },
    {
      label: t("settings.debug.historyStorageLimit"),
      value: formatBytes(draft.storage.subtitle_history_max_bytes, locale),
    },
    { label: t("settings.debug.modelStatus"), value: modelStatus },
    {
      label: t("settings.debug.transcription"),
      value: disabled ? t("status.transcribing") : t("status.stopped"),
    },
    {
      label: t("settings.debug.audioDevices"),
      value: t("settings.debug.audioDeviceCounts", {
        outputs: outputDeviceCount,
        microphones: microphoneDeviceCount,
      }),
    },
    {
      label: t("settings.debug.dictionaries"),
      value: dictionaryCount
        ? t("settings.dictionary.count", { count: dictionaryCount })
        : t("settings.dictionary.noneImported"),
    },
  ];
}
