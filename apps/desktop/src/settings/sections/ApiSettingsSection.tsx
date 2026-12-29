import { useCallback, useRef, useState } from "react";
import { KeyRound } from "lucide-react";
import { useTranslation } from "react-i18next";
import type { ApiProfileView } from "../../providers/types";
import { ConfirmDialog } from "../../shared/ui/ConfirmDialog";
import { SegmentedToggleGroup } from "../../shared/ui/SegmentedToggleGroup";
import type {
  ApplySettings,
  RecognitionActions,
  RecognitionModels,
  SaveState,
} from "../settings-types";
import type { Settings } from "../types";
import { ApiManagementSettingsSection } from "./ApiManagementSettingsSection";
import { LocalModelsSection } from "./LocalModelsSection";
import { ModelAssignmentsSection } from "./ModelAssignmentsSection";

export type ApiSettingsTab = "models" | "profiles" | "local";

export function ApiSettingsSection({
  settings,
  profiles,
  applySettings,
  onRefreshSettings,
  onOpenRecognition,
  activeTab,
  onTabChange,
  onPendingDefaultsChange,
  asrModels,
  asrActions,
  saveState,
  disabled,
}: {
  settings: Settings;
  profiles: ApiProfileView[];
  applySettings: ApplySettings;
  onRefreshSettings: () => Promise<void>;
  onOpenRecognition: () => void;
  activeTab: ApiSettingsTab;
  onTabChange: (tab: ApiSettingsTab) => void;
  onPendingDefaultsChange?: (hasPending: boolean) => void;
  asrModels: RecognitionModels;
  asrActions: RecognitionActions;
  saveState: SaveState;
  disabled: boolean;
}) {
  const { t, i18n } = useTranslation();
  const locale = i18n.resolvedLanguage ?? "en-US";
  const [hasPendingDefaults, setHasPendingDefaults] = useState(false);
  const [pendingTab, setPendingTab] = useState<ApiSettingsTab | null>(null);
  const onPendingDefaultsChangeRef = useRef(onPendingDefaultsChange);
  onPendingDefaultsChangeRef.current = onPendingDefaultsChange;

  const handlePendingDefaultsChange = useCallback((pending: boolean) => {
    setHasPendingDefaults(pending);
    onPendingDefaultsChangeRef.current?.(pending);
  }, []);

  const requestTabChange = (nextTab: ApiSettingsTab) => {
    if (nextTab === activeTab) return;
    if (activeTab === "models" && hasPendingDefaults) {
      setPendingTab(nextTab);
      return;
    }
    onTabChange(nextTab);
  };

  return <div className="settings-section settings-section-active api-settings-view" id="settings-panel-api"
    role="tabpanel" aria-labelledby="settings-tab-api">
    <div className="section-heading">
      <div><KeyRound size={18} /><h2>{t("settings.modelAssignments.title")}</h2></div>
      <SegmentedToggleGroup className="api-settings-tabs" aria-label={t("settings.modelAssignments.title")}>
        {(["models", "local", "profiles"] as const).map((value) => <button key={value} type="button"
          aria-pressed={activeTab === value} className={activeTab === value ? "active" : ""}
          onClick={() => requestTabChange(value)}>
          {t(value === "local" ? "settings.recognition.localModels" : `settings.modelAssignments.${value}`)}
        </button>)}
      </SegmentedToggleGroup>
    </div>
    {activeTab === "models" && <ModelAssignmentsSection settings={settings} profiles={profiles}
      applySettings={applySettings} onPendingDefaultsChange={handlePendingDefaultsChange} />}
    {activeTab === "local" && <LocalModelsSection
      settings={settings}
      locale={locale}
      disabled={disabled}
      saveState={saveState}
      models={asrModels}
      actions={asrActions}
      applySettings={applySettings}
    />}
    {activeTab === "profiles" && <ApiManagementSettingsSection
      settings={settings}
      onRefreshSettings={onRefreshSettings}
      onOpenRecognition={onOpenRecognition}
      embedded
    />}
    <ConfirmDialog
      open={pendingTab !== null}
      title={t("settings.modelAssignments.discardPendingTitle")}
      message={t("settings.modelAssignments.discardPendingMessage")}
      confirmLabel={t("common.discardChanges")}
      busy={false}
      onClose={() => setPendingTab(null)}
      onConfirm={() => {
        const next = pendingTab;
        setPendingTab(null);
        if (next) {
          handlePendingDefaultsChange(false);
          onTabChange(next);
        }
      }}
    />
  </div>;
}
