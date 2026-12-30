import { useEffect, useState, type ChangeEvent, type FocusEvent, type KeyboardEvent } from "react";

export const SERVER_PORT_MIN = 1;
export const SERVER_PORT_MAX = 65_535;
const SERVER_PORT_MAX_LENGTH = 5;

export function sanitizeServerPortInput(value: string): string {
  return value.replace(/\D/g, "").slice(0, SERVER_PORT_MAX_LENGTH);
}

export function parseServerPort(raw: string): number | null {
  const trimmed = raw.trim();
  if (!/^\d+$/.test(trimmed)) return null;
  const port = Number(trimmed);
  if (!Number.isInteger(port) || port < SERVER_PORT_MIN || port > SERVER_PORT_MAX) {
    return null;
  }
  return port;
}

export interface UseServerPortInputOptions {
  port: number;
  invalidPortMessage: string;
  validateConflict?: (port: number) => string;
  onCommit: (port: number) => void;
}

export interface ServerPortInputProps {
  type: "text";
  inputMode: "numeric";
  value: string;
  "aria-invalid": boolean;
  onChange: (event: ChangeEvent<HTMLInputElement>) => void;
  onBlur: (event?: FocusEvent<HTMLInputElement>) => void;
  onKeyDown: (event: KeyboardEvent<HTMLInputElement>) => void;
}

export interface ServerPortInputController {
  portText: string;
  portError: string;
  inputProps: ServerPortInputProps;
}

export function useServerPortInput({
  port,
  invalidPortMessage,
  validateConflict,
  onCommit,
}: UseServerPortInputOptions): ServerPortInputController {
  const [portText, setPortText] = useState(() => String(port));
  const [portError, setPortError] = useState("");

  useEffect(() => {
    setPortText(String(port));
    setPortError("");
  }, [port]);

  const handleChange = (event: ChangeEvent<HTMLInputElement>) => {
    const rawValue = event.currentTarget?.value ?? event.target?.value ?? "";
    setPortText(sanitizeServerPortInput(rawValue));
    setPortError("");
  };

  const handleBlur = (event?: FocusEvent<HTMLInputElement>) => {
    const rawValue = event?.currentTarget?.value ?? portText;
    const parsed = parseServerPort(rawValue);
    if (parsed === null) {
      setPortError(invalidPortMessage);
      return;
    }
    const conflictError = validateConflict?.(parsed) ?? "";
    if (conflictError) {
      setPortError(conflictError);
      return;
    }
    setPortError("");
    setPortText(String(parsed));
    if (parsed !== port) {
      onCommit(parsed);
    }
  };

  const handleKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    if (event.key === "Enter") {
      event.preventDefault();
      event.currentTarget.blur();
    }
  };

  return {
    portText,
    portError,
    inputProps: {
      type: "text",
      inputMode: "numeric",
      value: portText,
      "aria-invalid": Boolean(portError),
      onChange: handleChange,
      onBlur: handleBlur,
      onKeyDown: handleKeyDown,
    },
  };
}
