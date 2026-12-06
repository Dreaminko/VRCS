import { isTauri } from "@tauri-apps/api/core";
import { open as openFileDialog } from "@tauri-apps/plugin-dialog";
import { FolderOpen, RefreshCw, X } from "lucide-react";
import { useEffect, useState, type RefObject } from "react";
import { useTranslation } from "react-i18next";

import { localizedError } from "../../app/app-utils";
import type { ApiCapability } from "../../providers/types";
import { InlineAlert } from "../../shared/ui/InlineAlert";
import { SettingsDialog } from "../components/SettingsDialog";
import {
  localLlamaApi,
  type CustomLocalModelView,
  type GgufInspection,
  type LocalLlamaOptions,
} from "../local-llama-api";
import { formatBytes } from "../settings-derived";
import { Select } from "../SettingsControls";

const DEFAULT_OPTIONS: LocalLlamaOptions = {
  device: "auto",
  gpu_layers: -1,
  ctx_size: 4096,
  parallel: 2,
  threads: null,
  jinja: true,
  reasoning_format: "auto",
  request_timeout_ms: 60_000,
  idle_unload_seconds: 300,
};

const TEXT_CAPABILITIES: ApiCapability[] = [
  "text_generation",
  "text_translation",
  "image_understanding",
];

function extractPath(selected: string | string[] | null): string | null {
  if (!selected) return null;
  return Array.isArray(selected) ? (selected[0] ?? null) : selected;
}

export function CustomLocalModelDialog({
  open,
  locale,
  initial,
  returnFocusRef,
  onClose,
  onSaved,
}: {
  open: boolean;
  locale: string;
  initial: CustomLocalModelView | null;
  returnFocusRef: RefObject<HTMLButtonElement | null>;
  onClose: () => void;
  onSaved: () => Promise<void> | void;
}) {
  const { t } = useTranslation();
  const editing = Boolean(initial);
  const [modelPath, setModelPath] = useState("");
  const [mmprojPath, setMmprojPath] = useState("");
  const [name, setName] = useState("");
  const [capabilities, setCapabilities] = useState<ApiCapability[]>([
    "text_generation",
    "text_translation",
  ]);
  const [options, setOptions] = useState<LocalLlamaOptions>(DEFAULT_OPTIONS);
  const [inspection, setInspection] = useState<GgufInspection | null>(null);
  const [inspecting, setInspecting] = useState(false);
  const [inspectError, setInspectError] = useState("");
  const [saving, setSaving] = useState(false);
  const [saveError, setSaveError] = useState("");

  useEffect(() => {
    if (!open) return;
    if (initial) {
      setModelPath(initial.model_path);
      setMmprojPath(initial.mmproj_path ?? "");
      setName(initial.name);
      setCapabilities(initial.capabilities);
      setOptions({ ...DEFAULT_OPTIONS, ...initial.options });
      setInspection({
        model_path: initial.model_path,
        mmproj_path: initial.mmproj_path ?? null,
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
      setCapabilities(["text_generation", "text_translation"]);
      setOptions(DEFAULT_OPTIONS);
      setInspection(null);
    }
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
        setName((current) => current.trim() ? current : result.display_name);
        setOptions((current) => ({ ...current, ctx_size: result.recommended_ctx_size }));
      }
      if (result.mmproj_path) {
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

  const toggleCapability = (cap: ApiCapability) => {
    setCapabilities((current) => {
      if (current.includes(cap)) {
        return current.length > 1 ? current.filter((item) => item !== cap) : current;
      }
      return [...current, cap];
    });
  };

  const submit = async (event: React.FormEvent) => {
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
      const finalCaps: ApiCapability[] = filteredCaps.length ? filteredCaps : ["text_generation"];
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

  const hasMmproj = Boolean(mmprojPath.trim());
  const canInspect = Boolean(modelPath.trim()) && !inspecting && !saving;

  return (
    <SettingsDialog
      open={open}
      label={t(editing ? "settings.localLlama.editTitle" : "settings.localLlama.importTitle")}
      saving={saving}
      returnFocusRef={returnFocusRef}
      autoFocus
      onClose={onClose}
    >
      <form className="api-profile-editor" onSubmit={(event) => void submit(event)}>
        <div className="api-profile-editor-heading">
          <strong>{t(editing ? "settings.localLlama.editTitle" : "settings.localLlama.importTitle")}</strong>
          <small>{t("settings.localLlama.referenceNote")}</small>
        </div>

        <div className="api-profile-editor-content">
          <div className="field">
            <span>{t("settings.localLlama.modelFile")}</span>
            <div className="custom-llama-path-row">
              <input
                type="text"
                value={modelPath}
                disabled={saving}
                placeholder={t("settings.localLlama.modelFilePlaceholder")}
                onChange={(event) => setModelPath(event.target.value)}
              />
              {isTauri() && (
                <button
                  className="secondary-button"
                  type="button"
                  disabled={saving || inspecting}
                  onClick={() => void pickFile("model")}
                >
                  <FolderOpen size={15} />
                  {t("settings.localLlama.browse")}
                </button>
              )}
              <button
                className="secondary-button"
                type="button"
                disabled={!canInspect}
                onClick={() => void runInspect(modelPath, mmprojPath, !editing)}
              >
                <RefreshCw size={14} className={inspecting ? "spin" : undefined} />
                {t("settings.localLlama.inspect")}
              </button>
            </div>
          </div>

          {inspectError && (
            <InlineAlert tone="error" compact>{inspectError}</InlineAlert>
          )}

          {inspection && (
            <div className="custom-llama-meta-card" role="status">
              <div className="custom-llama-meta-row">
                <strong>{inspection.display_name}</strong>
                <span>{formatBytes(inspection.total_bytes, locale)}</span>
              </div>
              <small>
                {[
                  inspection.metadata.architecture,
                  inspection.metadata.quantization,
                  inspection.shard_files.length > 1
                    ? t("settings.localLlama.shardCount", { count: inspection.shard_files.length })
                    : null,
                  inspection.metadata.context_length
                    ? t("settings.localLlama.maxContext", { tokens: inspection.metadata.context_length })
                    : null,
                ].filter(Boolean).join(" · ")}
              </small>
              {!inspection.metadata.has_chat_template && (
                <InlineAlert tone="warning" compact>
                  {t("settings.localLlama.missingChatTemplate")}
                </InlineAlert>
              )}
            </div>
          )}

          <div className="field">
            <span>{t("settings.localLlama.displayName")}</span>
            <input
              type="text"
              value={name}
              disabled={saving}
              placeholder={inspection?.display_name ?? t("settings.localLlama.displayNamePlaceholder")}
              onChange={(event) => setName(event.target.value)}
            />
          </div>

          <div className="field">
            <span>{t("settings.localLlama.mmprojFile")}</span>
            <div className="custom-llama-path-row">
              <input
                type="text"
                value={mmprojPath}
                disabled={saving}
                placeholder={t("settings.localLlama.mmprojPlaceholder")}
                onChange={(event) => {
                  const next = event.target.value;
                  setMmprojPath(next);
                  if (!next.trim()) {
                    setCapabilities((current) => current.filter((cap) => cap !== "image_understanding"));
                  }
                }}
              />
              {isTauri() && (
                <button
                  className="secondary-button"
                  type="button"
                  disabled={saving || inspecting}
                  onClick={() => void pickFile("mmproj")}
                >
                  <FolderOpen size={15} />
                  {t("settings.localLlama.browse")}
                </button>
              )}
              {hasMmproj && (
                <button
                  className="api-row-icon-button"
                  type="button"
                  disabled={saving}
                  aria-label={t("settings.localLlama.clearMmproj")}
                  onClick={() => {
                    setMmprojPath("");
                    setCapabilities((current) => current.filter((cap) => cap !== "image_understanding"));
                  }}
                >
                  <X size={14} />
                </button>
              )}
            </div>
          </div>

          <div className="field">
            <span>{t("settings.localLlama.capabilities")}</span>
            <div className="custom-llama-capabilities">
              {TEXT_CAPABILITIES.map((cap) => {
                const visionDisabled = cap === "image_understanding" && !hasMmproj;
                return (
                  <label key={cap} className={visionDisabled ? "is-disabled" : undefined}>
                    <input
                      type="checkbox"
                      checked={capabilities.includes(cap)}
                      disabled={saving || visionDisabled}
                      onChange={() => toggleCapability(cap)}
                    />
                    <span>{t(`settings.apiManagement.capabilities.${cap}`)}</span>
                  </label>
                );
              })}
            </div>
          </div>

          <details className="custom-llama-advanced">
            <summary>{t("settings.localLlama.advancedOptions")}</summary>
            <div className="custom-llama-advanced-grid">
              <label className="field">
                <span>{t("settings.localLlama.options.device")}</span>
                <Select
                  label={t("settings.localLlama.options.device")}
                  value={options.device}
                  disabled={saving}
                  options={[
                    { value: "auto", label: t("settings.localLlama.devices.auto") },
                    { value: "gpu", label: t("settings.localLlama.devices.gpu") },
                    { value: "cpu", label: t("settings.localLlama.devices.cpu") },
                  ]}
                  onChange={(device) => setOptions({ ...options, device: device as LocalLlamaOptions["device"] })}
                />
              </label>

              <label className="field">
                <span>{t("settings.localLlama.options.gpuLayers")}</span>
                <input
                  type="number"
                  min={-1}
                  max={999}
                  value={options.gpu_layers}
                  disabled={saving || options.device === "cpu"}
                  onChange={(event) => setOptions({ ...options, gpu_layers: Number(event.target.value) || 0 })}
                />
              </label>

              <label className="field">
                <span>{t("settings.localLlama.options.ctxSize")}</span>
                <input
                  type="number"
                  min={512}
                  max={65536}
                  step={512}
                  value={options.ctx_size}
                  disabled={saving}
                  onChange={(event) => setOptions({ ...options, ctx_size: Math.max(512, Number(event.target.value) || 4096) })}
                />
              </label>

              <label className="field">
                <span>{t("settings.localLlama.options.parallel")}</span>
                <input
                  type="number"
                  min={1}
                  max={4}
                  value={options.parallel}
                  disabled={saving}
                  onChange={(event) => setOptions({ ...options, parallel: Math.min(4, Math.max(1, Number(event.target.value) || 1)) })}
                />
              </label>

              <label className="field">
                <span>{t("settings.localLlama.options.reasoningFormat")}</span>
                <Select
                  label={t("settings.localLlama.options.reasoningFormat")}
                  value={options.reasoning_format}
                  disabled={saving}
                  options={[
                    { value: "auto", label: "Auto" },
                    { value: "deepseek", label: "DeepSeek (<think>)" },
                    { value: "none", label: t("settings.localLlama.options.reasoningNone") },
                  ]}
                  onChange={(reasoning_format) => setOptions({
                    ...options,
                    reasoning_format: reasoning_format as LocalLlamaOptions["reasoning_format"],
                  })}
                />
              </label>

              <label className="field">
                <span>{t("settings.localLlama.options.timeoutSeconds")}</span>
                <input
                  type="number"
                  min={5}
                  max={300}
                  value={Math.round(options.request_timeout_ms / 1000)}
                  disabled={saving}
                  onChange={(event) => {
                    const sec = Math.min(300, Math.max(5, Number(event.target.value) || 60));
                    setOptions({ ...options, request_timeout_ms: sec * 1000 });
                  }}
                />
              </label>

              <label className="field">
                <span>{t("settings.localLlama.options.idleUnloadSeconds")}</span>
                <input
                  type="number"
                  min={0}
                  max={86400}
                  value={options.idle_unload_seconds}
                  disabled={saving}
                  onChange={(event) => setOptions({ ...options, idle_unload_seconds: Math.max(0, Number(event.target.value) || 0) })}
                />
              </label>

              <label className="custom-llama-checkbox">
                <input
                  type="checkbox"
                  checked={options.jinja}
                  disabled={saving}
                  onChange={(event) => setOptions({ ...options, jinja: event.target.checked })}
                />
                <span>{t("settings.localLlama.options.jinja")}</span>
              </label>
            </div>
          </details>

          {saveError && (
            <InlineAlert tone="error" compact>{saveError}</InlineAlert>
          )}
        </div>

        <div className="api-profile-editor-actions">
          <div />
          <div>
            <button className="secondary-button" type="button" disabled={saving} onClick={onClose}>
              {t("common.cancel")}
            </button>
            <button className="primary-button" type="submit" disabled={saving || inspecting}>
              {t(editing ? "common.save" : "settings.localLlama.importAction")}
            </button>
          </div>
        </div>
      </form>
    </SettingsDialog>
  );
}
