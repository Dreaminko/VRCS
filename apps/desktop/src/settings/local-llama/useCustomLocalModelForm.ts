import { isTauri } from "@tauri-apps/api/core";
import { open as openFileDialog } from "@tauri-apps/plugin-dialog";
import { useEffect, useState, type FormEvent } from "react";
import { useTranslation } from "react-i18next";

import { localizedError } from "../../shared/app-utils";
import type { ApiCapability } from "../../providers/types";
import {
  formatLocalPath,
  isDedicatedTranslationProtocol,
  localLlamaApi,
  type CustomLocalModelView,
  type GgufInspection,
  type LocalLlamaOptions,
} from "../local-llama-api";

export const DEFAULT_OPTIONS: LocalLlamaOptions = {
  device: "auto",
  gpu_device: null,
  gpu_layers: -1,
  ctx_size: 4096,
  parallel: 1,
  threads: null,
  jinja: true,
  reasoning_format: "auto",
  request_timeout_ms: 60_000,
  idle_unload_seconds: 300,
  translation_protocol: "auto",
};

export const TEXT_CAPABILITIES: ApiCapability[] = [
  "text_generation",
  "text_translation",
  "image_understanding",
];

function extractPath(selected: string | string[] | null): string | null {
  if (!selected) return null;
  return Array.isArray(selected) ? (selected[0] ?? null) : selected;
}

function customLocalModelSnapshot(values: {
  modelPath: string;
  mmprojPath: string;
  name: string;
  capabilities: ApiCapability[];
  options: LocalLlamaOptions;
}): string {
  return JSON.stringify(values);
}

const DEFAULT_CAPABILITIES: ApiCapability[] = [
  "text_generation",
  "text_translation",
];

const DEFAULT_SNAPSHOT = customLocalModelSnapshot({
  modelPath: "",
  mmprojPath: "",
  name: "",
  capabilities: DEFAULT_CAPABILITIES,
  options: DEFAULT_OPTIONS,
});

export function useCustomLocalModelForm({
  open,
  initial,
  onClose,
  onSaved,
}: {
  open: boolean;
  initial: CustomLocalModelView | null;
  onClose: () => void;
  onSaved: () => Promise<void> | void;
}) {
  const { t } = useTranslation();
  const editing = Boolean(initial);
  const [modelPath, setModelPath] = useState("");
  const [mmprojPath, setMmprojPath] = useState("");
  const [name, setName] = useState("");
  const [capabilities, setCapabilities] = useState<ApiCapability[]>(DEFAULT_CAPABILITIES);
  const [options, setOptions] = useState<LocalLlamaOptions>(DEFAULT_OPTIONS);
  const [initialSnapshot, setInitialSnapshot] = useState(DEFAULT_SNAPSHOT);
  const [advancedOpen, setAdvancedOpen] = useState(false);
  const [inspection, setInspection] = useState<GgufInspection | null>(null);
  const [inspecting, setInspecting] = useState(false);
  const [inspectError, setInspectError] = useState("");
  const [saving, setSaving] = useState(false);
  const [saveError, setSaveError] = useState("");

  useEffect(() => {
    if (!open) return;
    if (initial) {
      const nextOptions = { ...DEFAULT_OPTIONS, ...initial.options };
      const cleanModelPath = formatLocalPath(initial.model_path);
      const cleanMmprojPath = initial.mmproj_path ? formatLocalPath(initial.mmproj_path) : "";
      setModelPath(cleanModelPath);
      setMmprojPath(cleanMmprojPath);
      setName(initial.name);
      setCapabilities(initial.capabilities);
      setOptions(nextOptions);
      setInitialSnapshot(customLocalModelSnapshot({
        modelPath: cleanModelPath,
        mmprojPath: cleanMmprojPath,
        name: initial.name,
        capabilities: initial.capabilities,
        options: nextOptions,
      }));
      setInspection({
        model_path: cleanModelPath,
        mmproj_path: cleanMmprojPath || null,
        display_name: initial.name,
        total_bytes: initial.total_bytes,
        shard_files: initial.shard_files,
        metadata: initial.metadata,
        mmproj_metadata: null,
        recommended_ctx_size: initial.options.ctx_size,
        estimated_memory_bytes: initial.total_bytes,
      });
    } else {
      setModelPath("");
      setMmprojPath("");
      setName("");
      setCapabilities(DEFAULT_CAPABILITIES);
      setOptions(DEFAULT_OPTIONS);
      setInitialSnapshot(DEFAULT_SNAPSHOT);
      setInspection(null);
    }
    setAdvancedOpen(false);
    setInspectError("");
    setSaveError("");
  }, [initial, open]);

  const runInspect = async (
    nextModelPath: string,
    nextMmprojPath: string,
    applyDefaults: boolean,
  ) => {
    const trimmedModel = nextModelPath.trim();
    if (!trimmedModel) {
      setInspection(null);
      setInspectError("");
      return;
    }
    setInspecting(true);
    setInspectError("");
    try {
      const result = await localLlamaApi.inspect(trimmedModel, nextMmprojPath);
      setInspection(result);
      setModelPath(result.model_path);
      setMmprojPath(result.mmproj_path ?? "");
      if (applyDefaults) {
        setName((current) => (current.trim() ? current : result.display_name));
        setOptions((current) => ({ ...current, ctx_size: result.recommended_ctx_size }));
        const dedicated = isDedicatedTranslationProtocol(
          result.metadata.detected_translation_protocol,
        );
        if (dedicated) {
          setCapabilities(
            result.mmproj_path
              ? ["text_translation", "image_understanding"]
              : ["text_translation"],
          );
        } else {
          setCapabilities(
            result.mmproj_path
              ? [...DEFAULT_CAPABILITIES, "image_understanding"]
              : DEFAULT_CAPABILITIES,
          );
        }
      } else if (result.mmproj_path) {
        setCapabilities((current) => (
          current.includes("image_understanding")
            ? current
            : [...current, "image_understanding"]
        ));
      } else {
        setCapabilities((current) => current.filter((cap) => cap !== "image_understanding"));
      }
    } catch (reason) {
      setInspection(null);
      setInspectError(localizedError(reason, t, "errors.localLlama.inspectFailed"));
    } finally {
      setInspecting(false);
    }
  };

  const pickFile = async (kind: "model" | "mmproj") => {
    if (!isTauri()) return;
    try {
      const selected = extractPath(await openFileDialog({
        multiple: false,
        filters: [{ name: "GGUF", extensions: ["gguf"] }],
      }));
      if (!selected) return;
      if (kind === "model") {
        setModelPath(selected);
        await runInspect(selected, mmprojPath, !editing);
      } else {
        setMmprojPath(selected);
        await runInspect(modelPath, selected, false);
      }
    } catch (reason) {
      setSaveError(localizedError(reason, t, "errors.localLlama.inspectFailed"));
    }
  };

  const handleMmprojChange = (next: string) => {
    setMmprojPath(next);
    if (!next.trim()) {
      setCapabilities((current) => current.filter((cap) => cap !== "image_understanding"));
    }
  };

  const clearMmproj = () => {
    setMmprojPath("");
    setCapabilities((current) => current.filter((cap) => cap !== "image_understanding"));
  };

  const toggleCapability = (cap: ApiCapability) => {
    setCapabilities((current) => {
      if (current.includes(cap)) {
        return current.length > 1 ? current.filter((item) => item !== cap) : current;
      }
      return [...current, cap];
    });
  };

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    if (saving || inspecting) return;
    const trimmedModel = modelPath.trim();
    if (!trimmedModel) {
      setSaveError(t("settings.localLlama.validation.modelRequired"));
      return;
    }
    setSaving(true);
    setSaveError("");
    try {
      const normalizedMmproj = mmprojPath.trim() ? mmprojPath.trim() : null;
      const filteredCaps = normalizedMmproj
        ? capabilities
        : capabilities.filter((cap) => cap !== "image_understanding");
      const effectiveDedicated = options.translation_protocol && options.translation_protocol !== "auto"
        ? isDedicatedTranslationProtocol(options.translation_protocol)
        : isDedicatedTranslationProtocol(
          inspection?.metadata.detected_translation_protocol ?? initial?.effective_translation_protocol,
        );
      const finalCaps: ApiCapability[] = filteredCaps.length
        ? filteredCaps
        : [effectiveDedicated ? "text_translation" : "text_generation"];
      if (initial) {
        await localLlamaApi.updateModel(initial.id, {
          name: name.trim() || initial.name,
          model_path: trimmedModel,
          mmproj_path: normalizedMmproj,
          capabilities: finalCaps,
          options,
        });
      } else {
        await localLlamaApi.importModel({
          model_path: trimmedModel,
          mmproj_path: normalizedMmproj,
          name: name.trim() || undefined,
          capabilities: finalCaps,
          options,
        });
      }
      await onSaved();
      onClose();
    } catch (reason) {
      setSaveError(localizedError(reason, t, "errors.localLlama.saveFailed"));
    } finally {
      setSaving(false);
    }
  };

  const dirty = initialSnapshot !== customLocalModelSnapshot({
    modelPath,
    mmprojPath,
    name,
    capabilities,
    options,
  });

  const hasMmproj = Boolean(mmprojPath.trim());
  const canInspect = Boolean(modelPath.trim()) && !inspecting && !saving;
  const disabledCapabilities: ApiCapability[] = [
    ...(!hasMmproj ? (["image_understanding"] as ApiCapability[]) : []),
    ...(capabilities.length === 1 ? capabilities : []),
  ];

  return {
    editing,
    dirty,
    modelPath,
    setModelPath,
    mmprojPath,
    handleMmprojChange,
    clearMmproj,
    name,
    setName,
    capabilities,
    toggleCapability,
    options,
    setOptions,
    advancedOpen,
    setAdvancedOpen,
    inspection,
    inspecting,
    inspectError,
    saving,
    saveError,
    hasMmproj,
    canInspect,
    disabledCapabilities,
    runInspect,
    pickFile,
    submit,
  };
}
