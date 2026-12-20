import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useState,
  type ReactNode,
  type RefObject,
} from "react";
import { useTranslation } from "react-i18next";

import { ConfirmDialog } from "../../shared/ui/ConfirmDialog";
import { DIALOG_CLOSE_MS, ModalDialog } from "../../shared/ui/ModalDialog";

export { DIALOG_CLOSE_MS };

export interface SettingsDialogDiscardConfirm {
  title?: string;
  message?: ReactNode;
  confirmLabel?: string;
}

export interface SettingsDialogRenderControls {
  requestClose: () => void;
}

const SettingsDialogCloseContext = createContext<(() => void) | null>(null);

export function useSettingsDialogClose(): (() => void) | null {
  return useContext(SettingsDialogCloseContext);
}

export function SettingsDialog({
  open = true,
  label,
  saving,
  returnFocusRef,
  className,
  autoFocus = false,
  dirty = false,
  discardConfirm,
  onClose,
  children,
}: {
  open?: boolean;
  label: string;
  saving: boolean;
  returnFocusRef: RefObject<HTMLElement | null>;
  className?: string;
  autoFocus?: boolean;
  dirty?: boolean;
  discardConfirm?: SettingsDialogDiscardConfirm;
  onClose: () => void;
  children: ReactNode | ((controls: SettingsDialogRenderControls) => ReactNode);
}) {
  const { t } = useTranslation();
  const [confirmDiscard, setConfirmDiscard] = useState(false);

  useEffect(() => {
    if (!open || saving) {
      setConfirmDiscard(false);
    }
  }, [open, saving]);

  const requestClose = useCallback(() => {
    if (saving) return;
    if (dirty) {
      setConfirmDiscard(true);
      return;
    }
    onClose();
  }, [dirty, onClose, saving]);

  const handleConfirmDiscard = useCallback(() => {
    setConfirmDiscard(false);
    onClose();
  }, [onClose]);

  const content = typeof children === "function" ? children({ requestClose }) : children;

  return (
    <>
      <ModalDialog
        open={open}
        label={label}
        saving={saving}
        returnFocusRef={returnFocusRef}
        className={className}
        autoFocus={autoFocus}
        onClose={requestClose}
      >
        <SettingsDialogCloseContext.Provider value={requestClose}>
          {content}
        </SettingsDialogCloseContext.Provider>
      </ModalDialog>
      <ConfirmDialog
        open={open && confirmDiscard}
        title={discardConfirm?.title ?? t("common.discardChanges")}
        message={discardConfirm?.message ?? t("common.confirmDiscardChanges")}
        confirmLabel={discardConfirm?.confirmLabel ?? t("common.discardChanges")}
        onClose={() => setConfirmDiscard(false)}
        onConfirm={handleConfirmDiscard}
      />
    </>
  );
}
