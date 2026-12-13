import { type ComponentProps, useEffect, useId, useState } from "react";
import "./icon-action.css";

type IconButtonProps = Pick<
  ComponentProps<"button">,
  "aria-checked" | "aria-pressed" | "children" | "className" | "disabled" | "onClick" | "role"
> & { "aria-label": string; hint: string };

/** The tooltip adds action wording without replacing the control's accessible name. */
export function IconAction({ hint, disabled, onClick, ...button }: IconButtonProps) {
  const id = useId();
  const [hovered, setHovered] = useState(false);
  const [focused, setFocused] = useState(false);
  const open = !disabled && (hovered || focused);

  // A button can lose DOM focus when disabled without dispatching a blur event.
  useEffect(() => {
    if (disabled) {
      setHovered(false);
      setFocused(false);
    }
  }, [disabled]);

  useEffect(() => {
    if (!open) return;
    const dismissOnEscape = (event: KeyboardEvent) => {
      if (event.key === "Escape") hide();
    };
    document.addEventListener("keydown", dismissOnEscape);
    return () => document.removeEventListener("keydown", dismissOnEscape);
  }, [open]);

  function hide() {
    setHovered(false);
    setFocused(false);
  }

  return (
    <span
      className="card-icon-action"
      onPointerEnter={(event) => {
        if (event.pointerType !== "touch") setHovered(true);
      }}
      onPointerLeave={(event) => {
        if (event.pointerType !== "touch") setHovered(false);
      }}
    >
      <button
        {...button}
        type="button"
        disabled={disabled}
        aria-describedby={id}
        onFocus={(event) => setFocused(event.currentTarget.matches(":focus-visible"))}
        onBlur={() => setFocused(false)}
        onPointerDown={hide}
        onClick={(event) => {
          hide();
          onClick?.(event);
        }}
      />
      <span className="card-icon-tooltip" id={id} role="tooltip" hidden={!open}>
        {hint}
      </span>
    </span>
  );
}
