import { type ComponentProps, useId } from "react";
import { useIconTooltip } from "../../use-icon-tooltip";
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
