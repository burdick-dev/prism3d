import { type PointerEventHandler, useCallback, useEffect, useState } from "react";

export function useIconTooltip(disabled: boolean) {
  const [hovered, setHovered] = useState(false);
  const [focused, setFocused] = useState(false);
  const open = !disabled && (hovered || focused);
  const dismiss = useCallback(() => {
    setHovered(false);
    setFocused(false);
  }, []);

  // An icon can lose DOM focus when disabled without dispatching a blur event.
  useEffect(() => {
    if (disabled) dismiss();
  }, [disabled, dismiss]);
  useTooltipEscape(open, dismiss);

  const beginHover: PointerEventHandler<HTMLElement> = (event) => setHovered(event.pointerType !== "touch");
  const endHover = () => setHovered(false);
  return { open, beginHover, endHover, setFocused, dismiss };
}

function useTooltipEscape(open: boolean, dismiss: () => void) {
  useEffect(() => {
    if (!open) return;
    const dismissOnEscape = (event: KeyboardEvent) => {
      if (event.key === "Escape") dismiss();
    };
    document.addEventListener("keydown", dismissOnEscape);
    return () => document.removeEventListener("keydown", dismissOnEscape);
  }, [open, dismiss]);
}
