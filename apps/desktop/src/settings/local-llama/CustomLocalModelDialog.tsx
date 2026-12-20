import { isTauri } from "@tauri-apps/api/core";
import { open as openFileDialog } from "@tauri-apps/plugin-dialog";
import { ChevronDown, ChevronRight, ChevronUp, FolderOpen, LoaderCircle, RefreshCw, X } from "lucide-react";
import { useEffect, useState, type RefObject } from "react";
import { useTranslation } from "react-i18next";

import { IS_MACOS } from "../../app/app-environment";
import { localizedError } from "../../app/app-utils";
import type { ApiCapability } from "../../providers/types";
import { InlineAlert } from "../../shared/ui/InlineAlert";
import { ApiCapabilitySelector } from "../api/ApiCapabilitySelector";
import { SettingsDialog } from "../components/SettingsDialog";
import { SettingsDisclosure } from "../components/SettingsDisclosure";
import {
  formatLocalPath,
  localLlamaApi,
  type CustomLocalModelView,
  type GgufInspection,
  type LocalLlamaOptions,
} from "../local-llama-api";
import { formatBytes } from "../settings-derived";
import { PreferenceToggle, Select } from "../SettingsControls";
import {
  buildGpuSelectOptions,
  FOLLOW_GLOBAL_GPU_VALUE,
  localGpuBackendLabel,
  useLocalGpuInventory,
} from "../local-gpu";

const DEFAULT_OPTIONS: LocalLlamaOptions = {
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

function NumericTextField({
  label,
  value,
  min,
  max,
  fallback,
  disabled,
  allowNegative = false,
  onChange,
}: {
  label: string;
  value: number;
  min: number;
  max: number;
  fallback: number;
  disabled: boolean;
  allowNegative?: boolean;
  onChange: (value: number) => void;
}) {
  const [draft, setDraft] = useState(String(value));
  const pattern = allowNegative ? /^-?\d+$/ : /^\d+$/;

  useEffect(() => {
    setDraft(String(value));
  }, [value]);

  const commit = (raw: string) => {
    const trimmed = raw.trim();
    const next = pattern.test(trimmed)
      ? Math.min(max, Math.max(min, Number(trimmed)))
      : fallback;
    setDraft(String(next));
    onChange(next);
  };

  return (
    <label className="field cloud-text-field">
      <span>{label}</span>
      <input
        type="text"
        inputMode="numeric"
        spellCheck={false}
        value={draft}
        disabled={disabled}
        onChange={(event) => {
          const raw = event.target.value;
          setDraft(raw);
          const trimmed = raw.trim();
          if (!pattern.test(trimmed)) return;
          const parsed = Number(trimmed);
          if (parsed >= min && parsed <= max) {
            onChange(parsed);
          }
        }}
        onBlur={() => commit(draft)}
      />
    </label>
  );
}

function NumericStepperField({
  id,
  label,
  value,
  min,
  max,
  step = 1,
  fallback,
  disabled,
  onChange,
}: {
  id: string;
  label: string;
  value: number;
  min: number;
  max: number;
  step?: number;
  fallback: number;
  disabled: boolean;
  onChange: (value: number) => void;
}) {
  const [draft, setDraft] = useState(String(value));

  useEffect(() => {
    setDraft(String(value));
  }, [value]);

  const commit = (next: number) => {
    const clamped = Math.min(max, Math.max(min, Math.round(next)));
    setDraft(String(clamped));
    onChange(clamped);
  };

  const stepBy = (delta: number) => {
    if (disabled) return;
    commit(value + delta);
  };

  return (
    <div className="field">
      <span>{label}</span>
      <div
        className={disabled ? "system-scale-input custom-llama-stepper-input is-disabled" : "system-scale-input custom-llama-stepper-input"}
        role="group"
        aria-label={label}
      >
        <span className="system-scale-value">
          <input
            id={id}
            type="number"
            inputMode="numeric"
            min={min}
            max={max}
            step={step}
            value={draft}
            disabled={disabled}
            aria-label={label}
            onChange={(event) => {
              const raw = event.target.value;
              setDraft(raw);
              const trimmed = raw.trim();
              if (!/^\d+$/.test(trimmed)) return;
              const parsed = Number(trimmed);
              if (parsed >= min && parsed <= max) {
                onChange(parsed);
              }
            }}
            onBlur={() => {
              const trimmed = draft.trim();
              const parsed = Number(trimmed);
              commit(trimmed !== "" && Number.isFinite(parsed) ? parsed : fallback);
            }}
            onKeyDown={(event) => {
              if (event.key === "ArrowUp" || event.key === "ArrowDown") {
                event.preventDefault();
                stepBy(event.key === "ArrowUp" ? step : -step);
              }
              if (event.key === "Enter") {
                event.currentTarget.blur();
              }
            }}
          />
        </span>
        <span className="system-scale-stepper">
          <button
            type="button"
            disabled={disabled || value >= max}
            aria-label={`${label} +${step}`}
            onClick={() => stepBy(step)}
          >
            <ChevronUp size={13} strokeWidth={2} />
          </button>
          <button
            type="button"
            disabled={disabled || value <= min}
            aria-label={`${label} -${step}`}
            onClick={() => stepBy(-step)}
          >
            <ChevronDown size={13} strokeWidth={2} />
          </button>
        </span>
      </div>
    </div>
  );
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
  const { inventory: gpuInventory } = useLocalGpuInventory();
  const editing = Boolean(initial);
  const [modelPath, setModelPath] = useState("");
  const [mmprojPath, setMmprojPath] = useState("");
  const [name, setName] = useState("");
  const [capabilities, setCapabilities] = useState<ApiCapability[]>([
    "text_generation",
    "text_translation",
  ]);
  const [options, setOptions] = useState<LocalLlamaOptions>(DEFAULT_OPTIONS);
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
      setCapabilities(["text_generation", "text_translation"]);
      setOptions(DEFAULT_OPTIONS);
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
  const disabledCapabilities: ApiCapability[] = [
    ...(!hasMmproj ? (["image_understanding"] as ApiCapability[]) : []),
    ...(capabilities.length === 1 ? capabilities : []),
  ];

  return (
    <SettingsDialog
      open={open}
      label={t(editing ? "settings.localLlama.editTitle" : "settings.localLlama.importTitle")}
      saving={saving}
      className="custom-llama-dialog"
      returnFocusRef={returnFocusRef}
      autoFocus
      onClose={onClose}
    >
      <form className="api-profile-editor custom-llama-dialog-form" onSubmit={(event) => void submit(event)}>
        <div className="api-profile-editor-heading">
          <strong>{t(editing ? "settings.localLlama.editTitle" : "settings.localLlama.importTitle")}</strong>
          <small>{t("settings.localLlama.referenceNote")}</small>
        </div>

        <div className="api-profile-editor-content" data-floating-boundary>
          <div className="field cloud-text-field">
            <span>{t("settings.localLlama.modelFile")}</span>
            <div className="custom-llama-path-row">
              <input
                type="text"
                value={modelPath}
                title={formatLocalPath(modelPath) || undefined}
                disabled={saving}
                spellCheck={false}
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
                {inspecting ? <LoaderCircle size={14} className="spinning" /> : <RefreshCw size={14} />}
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
              <div className="model-selection-badges">
                {inspection.metadata.architecture && (
                  <span className="model-selection-badge">{inspection.metadata.architecture}</span>
                )}
                {inspection.metadata.quantization && (
                  <span className="model-selection-badge">{inspection.metadata.quantization}</span>
                )}
                {inspection.shard_files.length > 1 && (
                  <span className="model-selection-badge">
                    {t("settings.localLlama.shardCount", { count: inspection.shard_files.length })}
                  </span>
                )}
                {inspection.metadata.context_length && (
                  <span className="model-selection-badge">
                    {t("settings.localLlama.maxContext", { tokens: inspection.metadata.context_length })}
                  </span>
                )}
              </div>
              {!inspection.metadata.has_chat_template && (
                <InlineAlert tone="warning" compact>
                  {t("settings.localLlama.missingChatTemplate")}
                </InlineAlert>
              )}
            </div>
          )}

          <label className="field cloud-text-field">
            <span>{t("settings.localLlama.displayName")}</span>
            <input
              type="text"
              value={name}
              disabled={saving}
              placeholder={inspection?.display_name ?? t("settings.localLlama.displayNamePlaceholder")}
              onChange={(event) => setName(event.target.value)}
            />
          </label>

          <div className="field cloud-text-field">
            <span>{t("settings.localLlama.mmprojFile")}</span>
            <div className="custom-llama-path-row">
              <input
                type="text"
                value={mmprojPath}
                title={formatLocalPath(mmprojPath) || undefined}
                disabled={saving}
                spellCheck={false}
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
                  className="api-profile-header-delete"
                  type="button"
                  disabled={saving}
                  aria-label={t("settings.localLlama.clearMmproj")}
                  data-tooltip={t("settings.localLlama.clearMmproj")}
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

          <ApiCapabilitySelector
            available={TEXT_CAPABILITIES}
            enabled={capabilities}
            disabled={saving}
            disabledCapabilities={disabledCapabilities}
            descriptions={!hasMmproj
              ? { image_understanding: t("settings.localLlama.mmprojRequiredHint") }
              : undefined}
            legend={t("settings.localLlama.capabilities")}
            onToggle={toggleCapability}
          />

          <div className="custom-llama-disclosure-wrap">
            <button
              className="custom-llama-disclosure-trigger"
              type="button"
              aria-expanded={advancedOpen}
              onClick={() => setAdvancedOpen((current) => !current)}
            >
              <ChevronRight size={15} className="custom-llama-disclosure-chevron" aria-hidden="true" />
              <span>{t("settings.localLlama.advancedOptions")}</span>
              <span className="custom-llama-disclosure-summary">
                {options.device.toUpperCase()} · {options.ctx_size} ctx
              </span>
            </button>
            <SettingsDisclosure open={advancedOpen} className="custom-llama-advanced-panel">
              <div className="api-profile-form-grid">
                <Select
                  label={t("settings.localLlama.options.device")}
                  value={options.device}
                  disabled={saving}
                  floating="dialog"
                  options={[
                    { value: "auto", label: t("settings.localLlama.devices.auto") },
                    {
                      value: "gpu",
                      label: IS_MACOS || gpuInventory.vulkan.some((device) => device.backend === "metal")
                        ? localGpuBackendLabel(gpuInventory.vulkan, IS_MACOS)
                        : t("settings.localLlama.devices.gpu"),
                    },
                    { value: "cpu", label: t("settings.localLlama.devices.cpu") },
                  ]}
                  onChange={(device) => setOptions({ ...options, device: device as LocalLlamaOptions["device"] })}
                />

                {options.device !== "cpu" && (
                  <Select
                    label={t("settings.localGpu.targetGpu")}
                    value={options.gpu_device ?? FOLLOW_GLOBAL_GPU_VALUE}
                    disabled={saving}
                    floating="dialog"
                    options={buildGpuSelectOptions(gpuInventory.vulkan, t, {
                      includeFollowGlobal: true,
                      currentValue: options.gpu_device,
                    })}
                    onChange={(value) => setOptions({
                      ...options,
                      gpu_device: value === FOLLOW_GLOBAL_GPU_VALUE ? null : value,
                    })}
                  />
                )}

                <NumericTextField
                  label={t("settings.localLlama.options.gpuLayers")}
                  value={options.gpu_layers}
                  min={-1}
                  max={999}
                  fallback={-1}
                  allowNegative
                  disabled={saving || options.device === "cpu"}
                  onChange={(gpu_layers) => setOptions({ ...options, gpu_layers })}
                />

                <NumericTextField
                  label={t("settings.localLlama.options.ctxSize")}
                  value={options.ctx_size}
                  min={512}
                  max={65536}
                  fallback={4096}
                  disabled={saving}
                  onChange={(ctx_size) => setOptions({ ...options, ctx_size })}
                />

                <NumericStepperField
                  id="custom-llama-parallel"
                  label={t("settings.localLlama.options.parallel")}
                  value={options.parallel}
                  min={1}
                  max={4}
                  step={1}
                  fallback={1}
                  disabled={saving}
                  onChange={(parallel) => setOptions({ ...options, parallel })}
                />

                <Select
                  label={t("settings.localLlama.options.reasoningFormat")}
                  value={options.reasoning_format}
                  disabled={saving}
                  floating="dialog"
                  options={[
                    { value: "auto", label: t("settings.localLlama.options.reasoningAuto") },
                    { value: "deepseek", label: "DeepSeek (<think>)" },
                    { value: "none", label: t("settings.localLlama.options.reasoningNone") },
                  ]}
                  onChange={(reasoning_format) => setOptions({
                    ...options,
                    reasoning_format: reasoning_format as LocalLlamaOptions["reasoning_format"],
                  })}
                />

                <NumericTextField
                  label={t("settings.localLlama.options.timeoutSeconds")}
                  value={Math.round(options.request_timeout_ms / 1000)}
                  min={5}
                  max={300}
                  fallback={60}
                  disabled={saving}
                  onChange={(sec) => setOptions({ ...options, request_timeout_ms: sec * 1000 })}
                />

                <NumericTextField
                  label={t("settings.localLlama.options.idleUnloadSeconds")}
                  value={options.idle_unload_seconds}
                  min={0}
                  max={86400}
                  fallback={0}
                  disabled={saving}
                  onChange={(idle_unload_seconds) => setOptions({ ...options, idle_unload_seconds })}
                />

                <div className="custom-llama-full-span">
                  <PreferenceToggle
                    title={t("settings.localLlama.options.jinja")}
                    description={t("settings.localLlama.options.jinjaDescription")}
                    checked={options.jinja}
                    disabled={saving}
                    onChange={(checked) => setOptions({ ...options, jinja: checked })}
                  />
                </div>
              </div>
            </SettingsDisclosure>
          </div>

          {saveError && (
            <InlineAlert tone="error" compact>{saveError}</InlineAlert>
          )}
        </div>

        <div className="api-profile-editor-actions">
          <div />
          <div className="settings-inline-actions">
            <button className="secondary-button" type="button" disabled={saving} onClick={onClose}>
              {t("common.cancel")}
            </button>
            <button className="primary-button" type="submit" disabled={saving || inspecting}>
              {saving && <LoaderCircle size={14} className="spinning" />}
              {t(editing ? "common.save" : "settings.localLlama.importAction")}
            </button>
          </div>
        </div>
      </form>
    </SettingsDialog>
  );
}
