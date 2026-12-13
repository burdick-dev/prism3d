import { type ComponentProps, type PointerEventHandler, useCallback, useEffect, useId, useState } from "react";
import "./icon-action.css";

type IconButtonProps = Pick<
  ComponentProps<"button">,
  "aria-checked" | "aria-pressed" | "children" | "className" | "disabled" | "onClick" | "role"
> & { "aria-label": string; hint: string; onClick: NonNullable<ComponentProps<"button">["onClick"]> };

/** The tooltip adds action wording without replacing the control's accessible name. */
export function IconAction({ hint, disabled, onClick, ...button }: IconButtonProps) {
  const id = useId();
  const { open, beginHover, endHover, setFocused, dismiss } = useIconTooltip(disabled === true);

  return (
    <span className="card-icon-action" onPointerEnter={beginHover} onPointerLeave={endHover}>
      <button
        {...button}
        type="button"
        disabled={disabled}
        aria-describedby={id}
        onFocus={(event) => setFocused(event.currentTarget.matches(":focus-visible"))}
        onBlur={() => setFocused(false)}
        onPointerDown={dismiss}
        onClick={(event) => {
          dismiss();
          onClick(event);
        }}
      />
      <span className="card-icon-tooltip" id={id} role="tooltip" hidden={!open}>
        {hint}
      </span>
    </span>
  );
}

function useIconTooltip(disabled: boolean) {
  const [hovered, setHovered] = useState(false);
  const [focused, setFocused] = useState(false);
  const open = !disabled && (hovered || focused);
  const dismiss = useCallback(() => {
    setHovered(false);
    setFocused(false);
  }, []);

  // A button can lose DOM focus when disabled without dispatching a blur event.
  useEffect(() => {
    if (disabled) dismiss();
  }, [disabled, dismiss]);
  useTooltipEscape(open, dismiss);

  const beginHover: PointerEventHandler<HTMLSpanElement> = (event) => setHovered(event.pointerType !== "touch");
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
