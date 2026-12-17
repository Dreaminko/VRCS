import { useEffect, useMemo, useRef, useState } from "react";
import type { CSSProperties, ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Check, ChevronDown, ChevronRight, ChevronUp, Info, LoaderCircle } from "lucide-react";

import {
  ankiDeckAncestors,
  ankiDeckDisplayName,
  ankiDeckParent,
  buildAnkiDeckTree,
  visibleAnkiDeckNodes,
} from "../anki/anki-decks";
import type { AudioDevice } from "../capture/types";
import { useDismissibleLayer } from "../shared/hooks/use-dismissible-layer";
import { useDropdownMenuMotion } from "../shared/hooks/use-dropdown-menu-motion";
import { DropdownField } from "../shared/ui/DropdownField";
import type { DropdownOption } from "../shared/ui/DropdownField";

export function PreferenceToggle({ title, description, tooltip, hideLabel = false, checked, disabled, onChange }: {
  title: string;
  description?: string;
  tooltip?: string;
  hideLabel?: boolean;
  checked: boolean;
  disabled: boolean;
  onChange: (checked: boolean) => void;
}) {
  return (
    <div className={`settings-toggle-row ${disabled ? "disabled" : ""}`} data-tooltip={tooltip}>
      {!hideLabel && <span className="settings-toggle-copy">
        <strong>{title}</strong>
        {description && <small>{description}</small>}
      </span>}
      <button
        className="settings-switch-button"
        type="button"
        role="switch"
        aria-checked={checked}
        aria-label={title}
        aria-description={tooltip}
        disabled={disabled}
        onClick={() => onChange(!checked)}
      >
        <span className="switch-track" aria-hidden="true"><span /></span>
      </button>
    </div>
  );
}

export function Select({ label, helper, value, values = [], options, disabled = false, floating, hideLabel = false, placeholder, onChange }: {
  label: string;
  helper?: string;
  value: string;
  values?: readonly string[];
  options?: DropdownOption[];
  disabled?: boolean;
  floating?: "page" | "dialog";
  hideLabel?: boolean;
  placeholder?: string;
  onChange: (value: string) => void;
}) {
  return (
    <div className="field">
      {!hideLabel && <span>{label}</span>}
      <DropdownField
        label={label}
        value={value}
        options={options ?? values.map((item) => ({ value: item, label: item }))}
        disabled={disabled}
        floating={Boolean(floating)}
        floatingLayer={floating}
        placeholder={placeholder}
        onChange={onChange}
      />
      {helper && <small>{helper}</small>}
    </div>
  );
}

export function RangeField({ label, value, min, max, step, disabled, formatValue, onCommit, onPreview, hideLabel = false, hideValue, hideBounds, trackSlot }: {
  label: string;
  value: number;
  min: number;
  max: number;
  step: number;
  disabled: boolean;
  formatValue: (value: number) => string;
  onCommit: (value: number) => void;
  onPreview?: (value: number) => void;
  hideLabel?: boolean;
  hideValue?: boolean;
  hideBounds?: boolean;
  trackSlot?: ReactNode;
}) {
  const { t } = useTranslation();
  const [draftValue, setDraftValue] = useState(value);
  const draftValueRef = useRef(value);
  const committedValueRef = useRef(value);
  const progress = ((draftValue - min) / (max - min)) * 100;

  useEffect(() => {
    draftValueRef.current = value;
    committedValueRef.current = value;
    setDraftValue(value);
  }, [value]);

  const commit = () => {
    const next = draftValueRef.current;
    if (next === committedValueRef.current) return;
    committedValueRef.current = next;
    onCommit(next);
  };

  return (
    <label className={`range-field ${disabled ? "disabled" : ""}`}>
      <span className={`range-field-header ${hideLabel ? "value-only" : ""}`}>
        {!hideLabel && <span>{label}</span>}
        {!hideValue && <output aria-label={t("common.currentValue", { label })}>{formatValue(draftValue)}</output>}
      </span>
      <span className={`range-input-wrap${trackSlot ? " range-input-wrap-meter" : ""}`}>
        {trackSlot}
        <input
          className="range-input"
          type="range"
          min={min}
          max={max}
          step={step}
          value={draftValue}
          disabled={disabled}
          aria-label={label}
          aria-valuetext={formatValue(draftValue)}
          style={{ "--range-progress": `${progress}%` } as CSSProperties}
          onChange={(event) => {
            const next = Number(event.target.value);
            draftValueRef.current = next;
            setDraftValue(next);
            onPreview?.(next);
          }}
          onPointerUp={commit}
          onPointerCancel={commit}
          onKeyUp={commit}
          onBlur={commit}
        />
      </span>
      {!hideBounds && (
        <span className="range-bounds" aria-hidden="true">
          <span>{formatValue(min)}</span>
          <span>{formatValue(max)}</span>
        </span>
      )}
    </label>
  );
}

export function NumericStepperInput({
  label,
  value,
  min,
  max,
  step = 1,
  unit,
  disabled = false,
  onChange,
}: {
  label: string;
  value: number;
  min: number;
  max: number;
  step?: number;
  unit?: string;
  disabled?: boolean;
  onChange: (value: number) => void;
}) {
  const [draft, setDraft] = useState(String(value));

  useEffect(() => {
    setDraft(String(value));
  }, [value]);

  const commit = (next: number) => {
    const clamped = Math.min(max, Math.max(min, Math.round(next)));
    setDraft(String(clamped));
    if (clamped !== value) {
      onChange(clamped);
    }
  };

  const stepBy = (delta: number) => {
    if (disabled) return;
    commit(value + delta);
  };

  const stepUnit = unit ?? "";

  return (
    <div
      className={`system-scale-input${disabled ? " is-disabled" : ""}`}
      role="group"
      aria-label={label}
    >
      <span className="system-scale-value">
        <input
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
            commit(trimmed !== "" && Number.isFinite(parsed) ? parsed : value);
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
        {unit && <em aria-hidden="true">{unit}</em>}
      </span>
      <span className="system-scale-stepper">
        <button
          type="button"
          disabled={disabled || value >= max}
          aria-label={`${label} +${step}${stepUnit}`}
          data-tooltip={`+${step}${stepUnit}`}
          onClick={() => stepBy(step)}
        >
          <ChevronUp size={13} strokeWidth={2} />
        </button>
        <button
          type="button"
          disabled={disabled || value <= min}
          aria-label={`${label} -${step}${stepUnit}`}
          data-tooltip={`-${step}${stepUnit}`}
          onClick={() => stepBy(-step)}
        >
          <ChevronDown size={13} strokeWidth={2} />
        </button>
      </span>
    </div>
  );
}

export function DeckTreeSelect({ label, helper, value, decks, disabled, onChange }: {
  label: string;
  helper?: string;
  value: string;
  decks: string[];
  disabled: boolean;
  onChange: (value: string) => void;
}) {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? "en-US";
  const [open, setOpen] = useState(false);
  const [expandedNames, setExpandedNames] = useState<Set<string>>(
    () => new Set(ankiDeckAncestors(value)),
  );
  const [activeName, setActiveName] = useState(value);
  const rootRef = useRef<HTMLDivElement | null>(null);
  const triggerRef = useRef<HTMLButtonElement | null>(null);
  const { menuRef, mounted: menuMounted } = useDropdownMenuMotion(open);
  const itemRefs = useRef(new Map<string, HTMLButtonElement>());
  const tree = useMemo(() => buildAnkiDeckTree(decks, locale), [decks, locale]);
  const visibleNodes = useMemo(
    () => visibleAnkiDeckNodes(tree, expandedNames),
    [tree, expandedNames],
  );

  const closeAndFocusTrigger = () => {
    setOpen(false);
    requestAnimationFrame(() => triggerRef.current?.focus());
  };

  const openTree = () => {
    setExpandedNames((current) => new Set([
      ...current,
      ...ankiDeckAncestors(value),
    ]));
    setActiveName(value || tree[0]?.name || "");
    setOpen(true);
  };

  const toggleExpanded = (name: string) => {
    setExpandedNames((current) => {
      const next = new Set(current);
      if (next.has(name)) next.delete(name);
      else next.add(name);
      return next;
    });
  };

  const choose = (name: string) => {
    onChange(name);
    setActiveName(name);
    closeAndFocusTrigger();
  };

  useDismissibleLayer(open, rootRef, closeAndFocusTrigger);

  useEffect(() => {
    if (disabled) setOpen(false);
  }, [disabled]);

  useEffect(() => {
    if (!open) return;
    const frame = requestAnimationFrame(() => itemRefs.current.get(activeName)?.focus());
    return () => cancelAnimationFrame(frame);
  }, [activeName, open]);

  return (
    <div className="field">
      <span>{label}</span>
      <div className={`deck-tree-field ${open ? "open" : ""} ${menuMounted ? "menu-visible" : ""}`} ref={rootRef}>
        <button
          className="dropdown-trigger deck-tree-trigger"
          type="button"
          ref={triggerRef}
          disabled={disabled}
          aria-haspopup="tree"
          aria-expanded={open}
          aria-controls="anki-deck-tree"
          onClick={() => {
            if (open) setOpen(false);
            else openTree();
          }}
          onKeyDown={(event) => {
            if (event.key === "ArrowDown" || event.key === "Enter" || event.key === " ") {
              event.preventDefault();
              openTree();
            }
          }}
        >
          <span className="dropdown-value">{ankiDeckDisplayName(value)}</span>
          <ChevronDown className="dropdown-chevron" size={16} />
        </button>
        {menuMounted && (
          <div className="deck-tree-menu" ref={menuRef} aria-hidden={!open} inert={!open}>
            <div
              className="deck-tree-list"
              id="anki-deck-tree"
              role="tree"
              aria-label={label}
            >
              {visibleNodes.map((node, index) => {
                const current = node.name === value;
                return (
                  <div
                    className={`deck-tree-row ${current ? "selected" : ""}`}
                    key={node.name}
                    role="none"
                    style={{ "--deck-indent": `${(node.depth - 1) * 16}px` } as CSSProperties}
                  >
                    {node.hasChildren ? (
                      <button
                        className="deck-tree-toggle"
                        type="button"
                        tabIndex={-1}
                        aria-label={t(
                          node.expanded ? "common.collapseNamed" : "common.expandNamed",
                          { name: node.label },
                        )}
                        onClick={() => toggleExpanded(node.name)}
                      >
                        <ChevronRight className={node.expanded ? "expanded" : ""} size={15} />
                      </button>
                    ) : (
                      <span className="deck-tree-leaf-space" aria-hidden="true" />
                    )}
                    <button
                      className={`deck-tree-item ${node.selectable ? "" : "group-only"}`}
                      type="button"
                      role="treeitem"
                      aria-level={node.depth}
                      aria-expanded={node.hasChildren ? node.expanded : undefined}
                      aria-selected={current}
                      tabIndex={node.name === activeName ? 0 : -1}
                      ref={(element) => {
                        if (element) itemRefs.current.set(node.name, element);
                        else itemRefs.current.delete(node.name);
                      }}
                      onClick={() => {
                        if (node.selectable) choose(node.name);
                        else toggleExpanded(node.name);
                      }}
                      onKeyDown={(event) => {
                        if (event.key === "ArrowDown") {
                          event.preventDefault();
                          setActiveName(visibleNodes[Math.min(index + 1, visibleNodes.length - 1)].name);
                        } else if (event.key === "ArrowUp") {
                          event.preventDefault();
                          setActiveName(visibleNodes[Math.max(index - 1, 0)].name);
                        } else if (event.key === "Home") {
                          event.preventDefault();
                          setActiveName(visibleNodes[0].name);
                        } else if (event.key === "End") {
                          event.preventDefault();
                          setActiveName(visibleNodes[visibleNodes.length - 1].name);
                        } else if (event.key === "ArrowRight" && node.hasChildren) {
                          event.preventDefault();
                          if (!node.expanded) toggleExpanded(node.name);
                          else if (visibleNodes[index + 1]) setActiveName(visibleNodes[index + 1].name);
                        } else if (event.key === "ArrowLeft") {
                          event.preventDefault();
                          if (node.expanded) toggleExpanded(node.name);
                          else {
                            const parent = ankiDeckParent(node.name);
                            if (parent) setActiveName(parent);
                          }
                        } else if (event.key === "Enter" || event.key === " ") {
                          event.preventDefault();
                          if (node.selectable) choose(node.name);
                          else toggleExpanded(node.name);
                        }
                      }}
                    >
                      <span>{node.label}</span>
                      {current && <Check size={15} />}
                    </button>
                  </div>
                );
              })}
            </div>
          </div>
        )}
      </div>
      {helper && <small>{helper}</small>}
    </div>
  );
}

export function DeviceGroup({ icon, title, note, beforeList, devices, devicesReady, devicesError = false, selectedDeviceId, selectedDeviceKey, specialRows, disabled, onSelectDevice }: {
  icon: ReactNode;
  title: string;
  note?: string;
  beforeList?: ReactNode;
  devices: AudioDevice[];
  devicesReady: boolean;
  devicesError?: boolean;
  selectedDeviceId: number | null;
  selectedDeviceKey?: string | null;
  specialRows: Array<{
    key: string;
    name: string;
    description?: string;
    chosen: boolean;
    disabled?: boolean;
    onSelect: () => void;
  }>;
  disabled: boolean;
  onSelectDevice: (device: AudioDevice) => void;
}) {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? "en-US";
  const selectedValue = selectedDeviceKey
    ? `device-key:${selectedDeviceKey}`
    : selectedDeviceId !== null
      ? `device-id:${selectedDeviceId}`
      : `source:${specialRows.find((row) => row.chosen)?.key ?? ""}`;
  const options = [
    ...specialRows.map((row) => ({
      value: `source:${row.key}`,
      label: row.name,
      description: row.description,
      disabled: row.disabled,
    })),
    ...devices.map((device) => ({
      value: device.device_key ? `device-key:${device.device_key}` : `device-id:${device.id}`,
      label: device.name,
      description: t("settings.audio.deviceDescription", {
        sampleRate: new Intl.NumberFormat(locale).format(device.sample_rate),
        channels: device.channels,
        defaultSuffix: device.is_default ? t("settings.audio.defaultSuffix") : "",
      }),
    })),
  ];
  return (
    <div className="device-group">
      <div className="device-group-heading">
        <div className="device-group-title">
          <span className="device-group-icon">{icon}</span>
          <div><h3>{title}</h3>{note && <span>{note}</span>}</div>
        </div>
        <div className="device-select">
          <DropdownField
            label={title}
            value={selectedValue}
            options={options}
            disabled={disabled}
            floating
            placeholder={devicesReady
              ? t(selectedDeviceKey || selectedDeviceId !== null ? "settings.audio.reselectionRequired" : "common.unavailable")
              : t(devicesError ? "common.unavailable" : "settings.audio.scanning")}
            onChange={(value) => {
              if (value === selectedValue) return;
              const specialRow = specialRows.find((row) => value === `source:${row.key}`);
              if (specialRow) {
                specialRow.onSelect();
                return;
              }
              const device = devices.find((item) => value === (item.device_key ? `device-key:${item.device_key}` : `device-id:${item.id}`));
              if (device) onSelectDevice(device);
            }}
          />
        </div>
      </div>
      {(beforeList || !devicesReady || !devices.length) && (
        <div className="device-group-content">
          {beforeList}
          {!devicesReady
            ? devicesError
              ? <p className="device-empty" role="status"><Info size={14} aria-hidden="true" /><span>{t("common.unavailable")}</span></p>
              : <p className="device-empty" role="status"><LoaderCircle className="spinning" size={14} aria-hidden="true" /><span>{t("settings.audio.scanning")}</span></p>
            : !devices.length && <p className="device-empty" role="status"><Info size={14} aria-hidden="true" /><span>{t("settings.audio.noDevices")}</span></p>}
        </div>
      )}
    </div>
  );
}
