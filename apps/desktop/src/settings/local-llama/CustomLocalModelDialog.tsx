import { isTauri } from "@tauri-apps/api/core";
import { FolderOpen, LoaderCircle, RefreshCw, X } from "lucide-react";
import type { RefObject } from "react";
import { useTranslation } from "react-i18next";

import { InlineAlert } from "../../shared/ui/InlineAlert";
import { ApiCapabilitySelector } from "../api/ApiCapabilitySelector";
import { SettingsDialog } from "../../shared/ui/SettingsDialog";
import { formatLocalPath, type CustomLocalModelView } from "../local-llama-api";
import { GgufInspectionCard } from "./GgufInspectionCard";
import { LocalLlamaAdvancedOptions } from "./LocalLlamaAdvancedOptions";
import { TEXT_CAPABILITIES, useCustomLocalModelForm } from "./useCustomLocalModelForm";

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
  const form = useCustomLocalModelForm({ open, initial, onClose, onSaved });

  return (
    <SettingsDialog
      open={open}
      label={t(form.editing ? "settings.localLlama.editTitle" : "settings.localLlama.importTitle")}
      saving={form.saving}
      dirty={form.dirty}
      className="custom-llama-dialog"
      returnFocusRef={returnFocusRef}
      autoFocus
      onClose={onClose}
    >
      {({ requestClose }) => (
      <form className="api-profile-editor custom-llama-dialog-form" onSubmit={(event) => void form.submit(event)}>
        <div className="api-profile-editor-heading">
          <strong>{t(form.editing ? "settings.localLlama.editTitle" : "settings.localLlama.importTitle")}</strong>
          <small>{t("settings.localLlama.referenceNote")}</small>
        </div>

        <div className="api-profile-editor-content" data-floating-boundary>
          <div className="field cloud-text-field">
            <span>{t("settings.localLlama.modelFile")}</span>
            <div className="custom-llama-path-row">
              <input
                type="text"
                value={form.modelPath}
                title={formatLocalPath(form.modelPath) || undefined}
                disabled={form.saving}
                spellCheck={false}
                placeholder={t("settings.localLlama.modelFilePlaceholder")}
                onChange={(event) => form.setModelPath(event.target.value)}
              />
              {isTauri() && (
                <button
                  className="secondary-button"
                  type="button"
                  disabled={form.saving || form.inspecting}
                  onClick={() => void form.pickFile("model")}
                >
                  <FolderOpen size={15} />
                  {t("settings.localLlama.browse")}
                </button>
              )}
              <button
                className="secondary-button"
                type="button"
                disabled={!form.canInspect}
                onClick={() => void form.runInspect(form.modelPath, form.mmprojPath, !form.editing)}
              >
                {form.inspecting ? <LoaderCircle size={14} className="spinning" /> : <RefreshCw size={14} />}
                {t("settings.localLlama.inspect")}
              </button>
            </div>
          </div>

          {form.inspectError && (
            <InlineAlert tone="error" compact>{form.inspectError}</InlineAlert>
          )}

          {form.inspection && (
            <GgufInspectionCard inspection={form.inspection} locale={locale} />
          )}

          <label className="field cloud-text-field">
            <span>{t("settings.localLlama.displayName")}</span>
            <input
              type="text"
              value={form.name}
              disabled={form.saving}
              placeholder={form.inspection?.display_name ?? t("settings.localLlama.displayNamePlaceholder")}
              onChange={(event) => form.setName(event.target.value)}
            />
          </label>

          <div className="field cloud-text-field">
            <span>{t("settings.localLlama.mmprojFile")}</span>
            <div className="custom-llama-path-row">
              <input
                type="text"
                value={form.mmprojPath}
                title={formatLocalPath(form.mmprojPath) || undefined}
                disabled={form.saving}
                spellCheck={false}
                placeholder={t("settings.localLlama.mmprojPlaceholder")}
                onChange={(event) => form.handleMmprojChange(event.target.value)}
              />
              {isTauri() && (
                <button
                  className="secondary-button"
                  type="button"
                  disabled={form.saving || form.inspecting}
                  onClick={() => void form.pickFile("mmproj")}
                >
                  <FolderOpen size={15} />
                  {t("settings.localLlama.browse")}
                </button>
              )}
              {form.hasMmproj && (
                <button
                  className="api-profile-header-delete"
                  type="button"
                  disabled={form.saving}
                  aria-label={t("settings.localLlama.clearMmproj")}
                  data-tooltip={t("settings.localLlama.clearMmproj")}
                  onClick={form.clearMmproj}
                >
                  <X size={14} />
                </button>
              )}
            </div>
          </div>

          <ApiCapabilitySelector
            available={TEXT_CAPABILITIES}
            enabled={form.capabilities}
            disabled={form.saving}
            disabledCapabilities={form.disabledCapabilities}
            descriptions={!form.hasMmproj
              ? { image_understanding: t("settings.localLlama.mmprojRequiredHint") }
              : undefined}
            legend={t("settings.localLlama.capabilities")}
            onToggle={form.toggleCapability}
          />

          <LocalLlamaAdvancedOptions
            open={form.advancedOpen}
            onToggle={() => form.setAdvancedOpen((current) => !current)}
            options={form.options}
            onChange={form.setOptions}
            disabled={form.saving}
          />

          {form.saveError && (
            <InlineAlert tone="error" compact>{form.saveError}</InlineAlert>
          )}
        </div>

        <div className="api-profile-editor-actions">
          <div />
          <div className="settings-inline-actions">
            <button className="secondary-button" type="button" disabled={form.saving} onClick={requestClose}>
              {t("common.cancel")}
            </button>
            <button className="primary-button" type="submit" disabled={form.saving || form.inspecting}>
              {form.saving && <LoaderCircle size={14} className="spinning" />}
              {t(form.editing ? "common.save" : "settings.localLlama.importAction")}
            </button>
          </div>
        </div>
      </form>
      )}
    </SettingsDialog>
  );
}
