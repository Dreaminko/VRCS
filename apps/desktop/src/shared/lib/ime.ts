export interface ImeKeyboardEventLike {
  readonly key?: string;
  readonly isComposing?: boolean;
  readonly keyCode?: number;
  readonly nativeEvent?: {
    readonly key?: string;
    readonly isComposing?: boolean;
    readonly keyCode?: number;
  } | null;
}

export function isImeComposingEvent(event: ImeKeyboardEventLike | null | undefined): boolean {
  if (!event) return false;
  const native = event.nativeEvent;
  return Boolean(
    event.isComposing
    || native?.isComposing
    || event.keyCode === 229
    || native?.keyCode === 229
    || event.key === "Process"
    || native?.key === "Process",
  );
}
