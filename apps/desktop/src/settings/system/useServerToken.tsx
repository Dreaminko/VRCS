import { RefreshCw } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import type { ConfirmActionController } from "../../shared/hooks/use-confirm-action";
import type { CredentialStatus } from "../../shared/protocol/credentials";
import { createRandomToken, deriveTokenState, type ServerTokenState } from "./server-card-utils";

export interface UseServerTokenOptions {
  loadStatus: () => Promise<CredentialStatus>;
  saveToken: (token: string) => Promise<CredentialStatus>;
  deleteToken: () => Promise<CredentialStatus>;
  translationPrefix: string;
  confirmAction: Pick<ConfirmActionController, "confirm">;
  onTokenSaved?: () => void;
  onTokenDeleted?: () => void;
}

export interface ServerTokenController {
  tokenStatus: CredentialStatus | null;
  tokenStatusError: boolean;
  tokenBusy: boolean;
  tokenMessage: string;
  tokenMessageError: boolean;
  generatedToken: string;
  tokenInput: string;
  setTokenInput: (value: string) => void;
  tokenState: ServerTokenState;
  tokenStatusMessage: string;
  storeToken: (token: string, reveal: boolean) => Promise<boolean>;
  generateToken: () => Promise<void>;
  requestGenerateToken: (trigger?: HTMLElement | null) => void;
  deleteToken: () => Promise<void>;
  ensureTokenConfigured: () => Promise<boolean>;
  copyGeneratedToken: () => Promise<void>;
}

export function useServerToken({
  loadStatus,
  saveToken,
  deleteToken: deleteTokenApi,
  translationPrefix,
  confirmAction,
  onTokenSaved,
  onTokenDeleted,
}: UseServerTokenOptions): ServerTokenController {
  const { t } = useTranslation();
  const [tokenStatus, setTokenStatus] = useState<CredentialStatus | null>(null);
  const [tokenStatusError, setTokenStatusError] = useState(false);
  const [tokenBusy, setTokenBusy] = useState(false);
  const [tokenMessage, setTokenMessage] = useState("");
  const [tokenMessageError, setTokenMessageError] = useState(false);
  const [generatedToken, setGeneratedToken] = useState("");
  const [tokenInput, setTokenInput] = useState("");

  const loadStatusRef = useRef(loadStatus);
  loadStatusRef.current = loadStatus;

  useEffect(() => {
    let cancelled = false;
    void loadStatusRef.current().then(
      (status) => {
        if (!cancelled) {
          setTokenStatus(status);
          setTokenStatusError(false);
        }
      },
      () => {
        if (!cancelled) setTokenStatusError(true);
      },
    );
    return () => {
      cancelled = true;
    };
  }, []);

  const storeToken = async (token: string, reveal: boolean): Promise<boolean> => {
    if (!token.trim()) return false;
    setTokenBusy(true);
    setTokenMessage("");
    setTokenMessageError(false);
    try {
      setTokenStatus(await saveToken(token));
      onTokenSaved?.();
      setGeneratedToken(reveal ? token : "");
      setTokenInput("");
      setTokenMessage(t(`${translationPrefix}.tokenSaved`));
      return true;
    } catch {
      setTokenMessageError(true);
      setTokenMessage(t(`${translationPrefix}.tokenSaveFailed`));
      return false;
    } finally {
      setTokenBusy(false);
    }
  };

  const generateToken = async () => {
    await storeToken(createRandomToken(), true);
  };

  const requestGenerateToken = (trigger?: HTMLElement | null) => {
    if (tokenStatus?.stored_configured) {
      confirmAction.confirm({
        anchor: trigger,
        title: t(`${translationPrefix}.regenerateTokenTitle`),
        message: t(`${translationPrefix}.regenerateTokenConfirm`),
        confirmLabel: t(`${translationPrefix}.regenerateTokenConfirmButton`),
        icon: <RefreshCw size={15} aria-hidden="true" />,
        onConfirm: generateToken,
      });
      return;
    }
    void generateToken();
  };

  const deleteToken = async () => {
    setTokenBusy(true);
    setTokenMessage("");
    setTokenMessageError(false);
    try {
      setTokenStatus(await deleteTokenApi());
      onTokenDeleted?.();
      setGeneratedToken("");
      setTokenMessage(t(`${translationPrefix}.tokenDeleted`));
    } catch {
      setTokenMessageError(true);
      setTokenMessage(t(`${translationPrefix}.tokenDeleteFailed`));
    } finally {
      setTokenBusy(false);
    }
  };

  const ensureTokenConfigured = async (): Promise<boolean> => {
    let status = tokenStatus;
    if (status === null) {
      try {
        status = await loadStatus();
        setTokenStatus(status);
        setTokenStatusError(false);
      } catch {
        setTokenStatusError(true);
        setTokenMessageError(true);
        setTokenMessage(t(`${translationPrefix}.tokenLoadFailed`));
        return false;
      }
    }
    if (status.configured || status.environment_override) {
      return true;
    }
    const customToken = tokenInput.trim();
    return customToken
      ? storeToken(customToken, false)
      : storeToken(createRandomToken(), true);
  };

  const copyGeneratedToken = async () => {
    if (!generatedToken) return;
    try {
      await navigator.clipboard.writeText(generatedToken);
      setTokenMessageError(false);
      setTokenMessage(t(`${translationPrefix}.tokenCopied`));
    } catch {
      setTokenMessageError(true);
      setTokenMessage(t(`${translationPrefix}.tokenCopyFailed`));
    }
  };

  const tokenState = deriveTokenState(tokenStatus, tokenStatusError);
  const tokenStatusMessage = tokenState === "failed"
    ? t(`${translationPrefix}.tokenLoadFailed`)
    : tokenState === "checking"
      ? t(`${translationPrefix}.tokenChecking`)
      : tokenState === "environment"
        ? t(`${translationPrefix}.tokenEnvironment`)
        : tokenState === "configured"
          ? t(`${translationPrefix}.tokenConfigured`)
          : t(`${translationPrefix}.tokenMissing`);

  return {
    tokenStatus,
    tokenStatusError,
    tokenBusy,
    tokenMessage,
    tokenMessageError,
    generatedToken,
    tokenInput,
    setTokenInput,
    tokenState,
    tokenStatusMessage,
    storeToken,
    generateToken,
    requestGenerateToken,
    deleteToken,
    ensureTokenConfigured,
    copyGeneratedToken,
  };
}
