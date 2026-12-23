import { KeyRound, RefreshCw } from "lucide-react";
import type { RefObject } from "react";
import { useTranslation } from "react-i18next";

import { InlineAlert } from "../../shared/ui/InlineAlert";
import { sanitizeLanPinDigits, type LanPinRequestState } from "./lan-pairing-helpers";

export interface LanPinPairingPanelProps {
  serverName: string;
  pinInput: string;
  pinBusy: boolean;
  pinRequestState: LanPinRequestState;
  disabled: boolean;
  error: string;
  notice?: string;
  inputRef?: RefObject<HTMLInputElement | null>;
  onPinChange: (digits: string) => void;
  onResendPin: () => void;
  onSubmitPin: () => void;
}

export function LanPinPairingPanel({
  serverName,
  pinInput,
  pinBusy,
  pinRequestState,
  disabled,
  error,
  notice,
  inputRef,
  onPinChange,
  onResendPin,
  onSubmitPin,
}: LanPinPairingPanelProps) {
  const { t } = useTranslation();
  const pinDigits = sanitizeLanPinDigits(pinInput);

  return (
    <div className="api-lan-pin-panel">
      <div className="api-lan-pin-header">
        <span className="api-lan-pin-label">
          <KeyRound size={14} aria-hidden="true" />
          <span>
            {t(
              pinRequestState === "requesting"
                ? "settings.apiManagement.lanPinRequesting"
                : pinRequestState === "sent"
                  ? "settings.apiManagement.lanPinRequested"
                  : "settings.apiManagement.lanPinLabel",
              { name: serverName },
            )}
          </span>
        </span>
        <button
          className="secondary-button api-lan-pin-resend"
          type="button"
          disabled={disabled || pinBusy || pinRequestState === "requesting"}
          onClick={onResendPin}
        >
          <RefreshCw size={13} className={pinRequestState === "requesting" ? "spin" : undefined} aria-hidden="true" />
          {t("settings.apiManagement.lanPinResend")}
        </button>
      </div>
      <div className="external-api-token-input">
        <input
          ref={inputRef}
          className="api-lan-pin-input"
          type="text"
          inputMode="numeric"
          autoComplete="off"
          spellCheck={false}
          maxLength={7}
          value={pinInput}
          disabled={disabled || pinBusy}
          placeholder={t("settings.apiManagement.lanPinPlaceholder")}
          aria-label={t("settings.apiManagement.lanPinLabel", { name: serverName })}
          onChange={(event) => onPinChange(sanitizeLanPinDigits(event.target.value))}
          onKeyDown={(event) => {
            if (event.key === "Enter") {
              event.preventDefault();
              if (pinDigits.length === 6 && !pinBusy && !disabled) {
                onSubmitPin();
              }
            }
          }}
        />
        <button
          className="primary-button"
          type="button"
          disabled={disabled || pinBusy || pinDigits.length !== 6}
          onClick={onSubmitPin}
        >
          {pinBusy && <RefreshCw size={14} className="spin" aria-hidden="true" />}
          {pinBusy ? t("settings.apiManagement.lanPinPairing") : t("settings.apiManagement.lanPinPair")}
        </button>
      </div>
      {error && (
        <InlineAlert tone="error" compact className="api-model-catalog-error">
          {error}
        </InlineAlert>
      )}
      {notice && (
        <p className="api-credential-message" role="status">{notice}</p>
      )}
    </div>
  );
}
