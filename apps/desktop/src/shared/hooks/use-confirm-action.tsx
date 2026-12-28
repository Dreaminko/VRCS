import { useCallback, useEffect, useRef, useState, type ReactElement, type ReactNode, type RefObject } from "react";

import type { PopoverPreferredSide } from "../lib/popover-placement";
import { ConfirmDialog } from "../ui/ConfirmDialog";
import { Popconfirm } from "../ui/Popconfirm";

export interface ConfirmActionRequest {
  title: string;
  message: ReactNode;
  confirmLabel?: string;
  tone?: "danger" | "primary";
  placement?: PopoverPreferredSide;
  mode?: "auto" | "popconfirm" | "dialog";
  anchor?: HTMLElement | RefObject<HTMLElement | null> | null;
  busyLabel?: string;
  icon?: ReactNode;
  returnFocusRef?: RefObject<HTMLButtonElement | null>;
  onConfirm: () => unknown | Promise<unknown>;
}

interface ConfirmActionState {
  open: boolean;
  request: ConfirmActionRequest | null;
  usePopconfirm: boolean;
}

export interface ConfirmActionController {
  open: boolean;
  busy: boolean;
  confirm: (request: ConfirmActionRequest) => void;
  close: () => void;
  dialog: ReactElement;
}

function resolveAnchorElement(
  anchor?: HTMLElement | RefObject<HTMLElement | null> | null,
): HTMLElement | null {
  if (anchor) {
    if ("current" in anchor) {
      return anchor.current;
    }
    return anchor;
  }
  if (typeof document !== "undefined" && document.activeElement instanceof HTMLButtonElement) {
    return document.activeElement;
  }
  return null;
}

export function useConfirmAction(): ConfirmActionController {
  const [state, setState] = useState<ConfirmActionState>({
    open: false,
    request: null,
    usePopconfirm: false,
  });
  const [busy, setBusy] = useState(false);
  const busyRef = useRef(false);
  const mountedRef = useRef(true);
  const anchorElementRef = useRef<HTMLElement | null>(null);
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
    const anchorEl = request.mode === "dialog" ? null : resolveAnchorElement(request.anchor);
    anchorElementRef.current = anchorEl;
    capturedFocusRef.current = anchorEl instanceof HTMLButtonElement
      ? anchorEl
      : (typeof document !== "undefined" && document.activeElement instanceof HTMLButtonElement
        ? document.activeElement
        : null);
    requestRef.current = request;
    setState({
      open: true,
      request,
      usePopconfirm: request.mode !== "dialog" && Boolean(anchorEl),
    });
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
  const dialog = state.usePopconfirm ? (
    <Popconfirm
      open={state.open && Boolean(request)}
      anchorRef={anchorElementRef}
      title={request?.title ?? ""}
      message={request?.message ?? ""}
      confirmLabel={request?.confirmLabel}
      tone={request?.tone ?? "danger"}
      placement={request?.placement ?? "auto"}
      busy={busy}
      busyLabel={request?.busyLabel}
      icon={request?.icon}
      returnFocusRef={request?.returnFocusRef ?? capturedFocusRef}
      onClose={close}
      onConfirm={handleConfirm}
    />
  ) : (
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
