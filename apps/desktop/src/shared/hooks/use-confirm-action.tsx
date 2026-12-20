import { useCallback, useEffect, useRef, useState, type ReactElement, type ReactNode, type RefObject } from "react";

import { ConfirmDialog } from "../ui/ConfirmDialog";

export interface ConfirmActionRequest {
  title: string;
  message: ReactNode;
  confirmLabel?: string;
  busyLabel?: string;
  icon?: ReactNode;
  returnFocusRef?: RefObject<HTMLButtonElement | null>;
  onConfirm: () => unknown | Promise<unknown>;
}

interface ConfirmActionState {
  open: boolean;
  request: ConfirmActionRequest | null;
}

export interface ConfirmActionController {
  open: boolean;
  busy: boolean;
  confirm: (request: ConfirmActionRequest) => void;
  close: () => void;
  dialog: ReactElement;
}

export function useConfirmAction(): ConfirmActionController {
  const [state, setState] = useState<ConfirmActionState>({ open: false, request: null });
  const [busy, setBusy] = useState(false);
  const busyRef = useRef(false);
  const mountedRef = useRef(true);
  const capturedFocusRef = useRef<HTMLButtonElement | null>(null);
  const requestRef = useRef<ConfirmActionRequest | null>(null);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  const confirm = useCallback((request: ConfirmActionRequest) => {
    if (busyRef.current) return;
    capturedFocusRef.current = document.activeElement instanceof HTMLButtonElement
      ? document.activeElement
      : null;
    requestRef.current = request;
    setState({ open: true, request });
  }, []);

  const close = useCallback(() => {
    if (busyRef.current) return;
    setState((current) => (current.open ? { ...current, open: false } : current));
  }, []);

  const handleConfirm = useCallback(async () => {
    const request = requestRef.current;
    if (!request || busyRef.current) return;
    busyRef.current = true;
    setBusy(true);
    try {
      await request.onConfirm();
    } finally {
      busyRef.current = false;
      if (mountedRef.current) {
        setBusy(false);
        setState((current) => (current.open ? { ...current, open: false } : current));
      }
    }
  }, []);

  const request = state.request;
  const dialog = (
    <ConfirmDialog
      open={state.open && Boolean(request)}
      title={request?.title ?? ""}
      message={request?.message ?? ""}
      confirmLabel={request?.confirmLabel}
      busy={busy}
      busyLabel={request?.busyLabel}
      icon={request?.icon}
      returnFocusRef={request?.returnFocusRef ?? capturedFocusRef}
      onClose={close}
      onConfirm={handleConfirm}
    />
  );

  return {
    open: state.open,
    busy,
    confirm,
    close,
    dialog,
  };
}
