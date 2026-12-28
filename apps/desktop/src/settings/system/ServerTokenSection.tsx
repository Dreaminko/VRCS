import { Copy, KeyRound, RefreshCw, Save, Trash2 } from "lucide-react";
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";

import type { ConfirmActionController } from "../../shared/hooks/use-confirm-action";
import { InlineAlert } from "../../shared/ui/InlineAlert";
import { SettingsDisclosure } from "../components/SettingsDisclosure";
import type { ServerTokenController } from "./useServerToken";

export interface ServerTokenSectionProps {
  token: ServerTokenController;
  translationPrefix: string;
  confirmAction: Pick<ConfirmActionController, "confirm">;
  deleteDisabled?: boolean;
  wrapGeneratedTokenInDisclosure?: boolean;
  displayedGeneratedToken?: string;
  onCopyGeneratedToken?: () => void | Promise<void>;
  copyIcon?: ReactNode;
  inputAutoComplete?: string;
  inputSpellCheck?: boolean;
  configuredStatusText?: string;
}

export function ServerTokenSection({
  token,
  translationPrefix,
  confirmAction,
  deleteDisabled = false,
  wrapGeneratedTokenInDisclosure = false,
  displayedGeneratedToken,
  onCopyGeneratedToken,
  copyIcon,
  inputAutoComplete,
  inputSpellCheck,
  configuredStatusText,
}: ServerTokenSectionProps) {
  const { t } = useTranslation();
  const {
    tokenStatus,
    tokenBusy,
    tokenMessage,
    tokenMessageError,
    generatedToken,
    tokenInput,
    setTokenInput,
    tokenState,
    tokenStatusMessage,
    storeToken,
    requestGenerateToken,
    deleteToken,
    copyGeneratedToken,
  } = token;

  const displayStatusMessage = tokenState === "configured" && configuredStatusText
    ? configuredStatusText
    : tokenStatusMessage;
  const shownGeneratedToken = displayedGeneratedToken ?? generatedToken;
  const handleCopy = onCopyGeneratedToken ?? copyGeneratedToken;

  const generatedTokenBlock = (
    <div className="external-api-generated-token">
      <code>{shownGeneratedToken}</code>
      <button className="secondary-button" type="button" onClick={() => void handleCopy()}>
        {copyIcon ?? <Copy size={14} aria-hidden="true" />}
        {t(`${translationPrefix}.copyToken`)}
      </button>
    </div>
  );

  return (
    <div className="external-api-token-section">
      <div className="external-api-token-row">
        <span className="external-api-token-copy">
          <span className="external-api-token-title">
            <KeyRound size={15} aria-hidden="true" />
            <strong>{t(`${translationPrefix}.token`)}</strong>
          </span>
          <small className={`external-api-token-status ${tokenState}`}>{displayStatusMessage}</small>
        </span>
        <div className="external-api-token-actions">
          {tokenStatus?.stored_configured && (
            <button
              className="secondary-button external-api-delete-button"
              type="button"
              disabled={tokenBusy || tokenStatus.environment_override || deleteDisabled}
              onClick={(event) => confirmAction.confirm({
                anchor: event?.currentTarget,
                title: t(`${translationPrefix}.deleteToken`),
                message: t(`${translationPrefix}.deleteTokenConfirm`),
                confirmLabel: t(`${translationPrefix}.deleteToken`),
                icon: <Trash2 size={15} aria-hidden="true" />,
                onConfirm: deleteToken,
              })}
            >
              <Trash2 size={14} aria-hidden="true" />
              {t(`${translationPrefix}.deleteToken`)}
            </button>
          )}
          <button
            className="secondary-button"
            type="button"
            disabled={tokenBusy || tokenStatus?.environment_override}
            onClick={(event) => requestGenerateToken(event?.currentTarget)}
          >
            <RefreshCw size={14} aria-hidden="true" />
            {t(`${translationPrefix}.generateToken`)}
          </button>
        </div>
      </div>
      <div className="external-api-token-input">
        <input
          type="password"
          value={tokenInput}
          autoComplete={inputAutoComplete}
          spellCheck={inputSpellCheck}
          placeholder={t(`${translationPrefix}.tokenInput`)}
          aria-label={t(`${translationPrefix}.tokenInput`)}
          disabled={tokenBusy || tokenStatus?.environment_override}
          onChange={(event) => setTokenInput(event.currentTarget.value)}
        />
        <button
          className="secondary-button"
          type="button"
          disabled={tokenBusy || tokenStatus?.environment_override || !tokenInput.trim()}
          onClick={() => void storeToken(tokenInput, false)}
        >
          <Save size={14} aria-hidden="true" />
          {t(`${translationPrefix}.saveToken`)}
        </button>
      </div>
      {wrapGeneratedTokenInDisclosure ? (
        <SettingsDisclosure open={Boolean(generatedToken)}>
          {generatedTokenBlock}
        </SettingsDisclosure>
      ) : (
        generatedToken && generatedTokenBlock
      )}
      {tokenMessage && (
        tokenMessageError ? (
          <InlineAlert tone="error" compact className="external-api-feedback is-error">
            {tokenMessage}
          </InlineAlert>
        ) : (
          <p className="external-api-feedback" role="status" aria-live="polite">{tokenMessage}</p>
        )
      )}
    </div>
  );
}
