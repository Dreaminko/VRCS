import { ChevronRight } from "lucide-react";
import { useTranslation } from "react-i18next";

import { IS_MACOS } from "../../shared/app-environment";
import { SettingsDisclosure } from "../components/SettingsDisclosure";
import {
  buildGpuSelectOptions,
  FOLLOW_GLOBAL_GPU_VALUE,
  localGpuBackendLabel,
  useLocalGpuInventory,
} from "../local-gpu";
import type { LocalLlamaOptions, LocalTranslationProtocolSetting } from "../local-llama-api";
import { PreferenceToggle, Select } from "../SettingsControls";
import { NumericStepperField, NumericTextField } from "./LocalLlamaNumericFields";

export function LocalLlamaAdvancedOptions({
  open,
  onToggle,
  options,
  onChange,
  disabled,
}: {
  open: boolean;
  onToggle: () => void;
  options: LocalLlamaOptions;
  onChange: (next: LocalLlamaOptions) => void;
  disabled: boolean;
}) {
  const { t } = useTranslation();
  const { inventory: gpuInventory } = useLocalGpuInventory();

  return (
    <div className="custom-llama-disclosure-wrap">
      <button
        className="custom-llama-disclosure-trigger"
        type="button"
        aria-expanded={open}
        onClick={onToggle}
      >
        <ChevronRight size={15} className="custom-llama-disclosure-chevron" aria-hidden="true" />
        <span>{t("settings.localLlama.advancedOptions")}</span>
        <span className="custom-llama-disclosure-summary">
          {options.device.toUpperCase()} · {options.ctx_size} ctx
        </span>
      </button>
      <SettingsDisclosure open={open} className="custom-llama-advanced-panel">
        <div className="api-profile-form-grid">
          <Select
            label={t("settings.localLlama.options.device")}
            value={options.device}
            disabled={disabled}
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
            onChange={(device) => onChange({ ...options, device: device as LocalLlamaOptions["device"] })}
          />

          {options.device !== "cpu" && (
            <Select
              label={t("settings.localGpu.targetGpu")}
              value={options.gpu_device ?? FOLLOW_GLOBAL_GPU_VALUE}
              disabled={disabled}
              floating="dialog"
              options={buildGpuSelectOptions(gpuInventory.vulkan, t, {
                includeFollowGlobal: true,
                currentValue: options.gpu_device,
              })}
              onChange={(value) => onChange({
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
            disabled={disabled || options.device === "cpu"}
            onChange={(gpu_layers) => onChange({ ...options, gpu_layers })}
          />

          <NumericTextField
            label={t("settings.localLlama.options.ctxSize")}
            value={options.ctx_size}
            min={512}
            max={65536}
            fallback={4096}
            disabled={disabled}
            onChange={(ctx_size) => onChange({ ...options, ctx_size })}
          />

          <NumericStepperField
            id="custom-llama-parallel"
            label={t("settings.localLlama.options.parallel")}
            value={options.parallel}
            min={1}
            max={4}
            step={1}
            fallback={1}
            disabled={disabled}
            onChange={(parallel) => onChange({ ...options, parallel })}
          />

          <Select
            label={t("settings.localLlama.options.translationProtocol")}
            value={options.translation_protocol ?? "auto"}
            disabled={disabled}
            floating="dialog"
            options={[
              { value: "auto", label: t("settings.localLlama.translationProtocols.auto") },
              { value: "standard_chat", label: t("settings.localLlama.translationProtocols.standard_chat") },
              { value: "plamo_pfml3", label: t("settings.localLlama.translationProtocols.plamo_pfml3") },
              { value: "translategemma", label: t("settings.localLlama.translationProtocols.translategemma") },
              { value: "index_translate", label: t("settings.localLlama.translationProtocols.index_translate") },
              { value: "hunyuan_mt", label: t("settings.localLlama.translationProtocols.hunyuan_mt") },
            ]}
            onChange={(translation_protocol) => onChange({
              ...options,
              translation_protocol: translation_protocol as LocalTranslationProtocolSetting,
            })}
          />

          <Select
            label={t("settings.localLlama.options.reasoningFormat")}
            value={options.reasoning_format}
            disabled={disabled}
            floating="dialog"
            options={[
              { value: "auto", label: t("settings.localLlama.options.reasoningAuto") },
              { value: "deepseek", label: "DeepSeek (<think>)" },
              { value: "none", label: t("settings.localLlama.options.reasoningNone") },
            ]}
            onChange={(reasoning_format) => onChange({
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
            disabled={disabled}
            onChange={(sec) => onChange({ ...options, request_timeout_ms: sec * 1000 })}
          />

          <NumericTextField
            label={t("settings.localLlama.options.idleUnloadSeconds")}
            value={options.idle_unload_seconds}
            min={0}
            max={86400}
            fallback={0}
            disabled={disabled}
            onChange={(idle_unload_seconds) => onChange({ ...options, idle_unload_seconds })}
          />

          <div className="custom-llama-full-span">
            <PreferenceToggle
              title={t("settings.localLlama.options.jinja")}
              description={t("settings.localLlama.options.jinjaDescription")}
              checked={options.jinja}
              disabled={disabled}
              onChange={(checked) => onChange({ ...options, jinja: checked })}
            />
          </div>
        </div>
      </SettingsDisclosure>
    </div>
  );
}
