import { createContext, useContext, useEffect, useEffectEvent, useRef } from "react";

/** A hidden pane can keep a dialog's draft mounted, but not its modal focus trap. */
export const DialogVisibility = createContext(true);

function focusOpener(opener: HTMLElement | null) {
  if (!opener?.isConnected || opener === document.body) return false;
  opener.focus();
  return document.activeElement === opener;
}

function closeModal(
  dialog: HTMLDialogElement,
  opener: HTMLElement | null,
  fallback: () => HTMLElement | null | undefined,
) {
  if (dialog.open) dialog.close();
  if (focusOpener(opener)) return;
  const target = fallback();
  if (target?.isConnected) target.focus();
}

export function useVisibleModal(fallbackFocus?: () => HTMLElement | null) {
  const dialog = useRef<HTMLDialogElement>(null);
  const opener = useRef<HTMLElement>(null);
  const visible = useContext(DialogVisibility);
  const getFallback = useEffectEvent(() => fallbackFocus?.());

  useEffect(() => {
    const node = dialog.current;
    if (!visible || !node) return;
    // Returning to a suspended modal must not replace the original opener with a category link.
    opener.current ??= document.activeElement as HTMLElement | null;
    node.showModal();
    return () => closeModal(node, opener.current, getFallback);
  }, [visible]);

  return { dialog, visible };
}
