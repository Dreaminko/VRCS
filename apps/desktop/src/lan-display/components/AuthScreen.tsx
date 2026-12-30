import { useEffect } from "react";
import { useTranslation } from "react-i18next";

const PIN_KEYS = ["1", "2", "3", "4", "5", "6", "7", "8", "9", "C", "0", "⌫"] as const;

export interface AuthScreenProps {
  pinInput: string;
  pinError: string;
  pinBusy: boolean;
  onPinKey: (key: string) => void;
  onPinPaste: (digits: string) => void;
  onPinSubmit: () => void;
}

export function AuthScreen({
  pinInput,
  pinError,
  pinBusy,
  onPinKey,
  onPinPaste,
  onPinSubmit,
}: AuthScreenProps) {
  const { t } = useTranslation();

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.isComposing || event.keyCode === 229) return;
      if (event.ctrlKey || event.metaKey || event.altKey) return;
      if (/^\d$/.test(event.key)) {
        event.preventDefault();
        onPinKey(event.key);
      } else if (event.key === "Backspace") {
        event.preventDefault();
        onPinKey("⌫");
      } else if (event.key === "Escape" || event.key === "Delete") {
        event.preventDefault();
        onPinKey("C");
      } else if (event.key === "Enter" && pinInput.length === 6) {
        event.preventDefault();
        onPinSubmit();
      }
    };

    const onPaste = (event: ClipboardEvent) => {
      if (pinBusy) return;
      const raw = (event.clipboardData && event.clipboardData.getData("text")) || "";
      const digits = raw.replace(/\D/g, "").slice(0, 6);
      if (!digits) return;
      event.preventDefault();
      onPinPaste(digits);
    };

    document.addEventListener("keydown", onKeyDown);
    document.addEventListener("paste", onPaste);
    return () => {
      document.removeEventListener("keydown", onKeyDown);
      document.removeEventListener("paste", onPaste);
    };
  }, [pinBusy, pinInput.length, onPinKey, onPinPaste, onPinSubmit]);

  return (
    <div className="auth-screen">
      <img src="/assets/icon.svg" alt="VRCS" />
      <h1>{t("lanDisplay.authTitle")}</h1>
      <p>{t("lanDisplay.authHint")}</p>
      {pinError && <div className="alert-banner error">{pinError}</div>}
      <div className="pin-slots">
        {Array.from({ length: 6 }, (_, i) => {
          const ch = pinInput[i] || "";
          const isCursor = !pinBusy && i === pinInput.length;
          return (
            <div
              key={i}
              className={`pin-slot${ch ? " filled" : ""}${isCursor ? " active" : ""}`}
            >
              {ch}
            </div>
          );
        })}
      </div>
      <div className="pin-keypad">
        {PIN_KEYS.map((k) => (
          <button
            key={k}
            type="button"
            className="pin-key"
            disabled={pinBusy}
            data-action="pin-key"
            data-key={k}
            onClick={() => onPinKey(k)}
          >
            {k}
          </button>
        ))}
      </div>
      <span className="auth-keyboard-hint">{t("lanDisplay.authKeyboardHint")}</span>
    </div>
  );
}
