import { type PointerEvent, useEffect, useState } from "react";
import "./info-tip.css";

/**
 * An ⓘ button beside a control, with `text` as its tooltip, given `id` so the control can name it
 * in aria-describedby too. It shows on hover and on keyboard focus, a tap opens it and a second tap
 * closes it, and Escape hides it.
 */
export function InfoTip({ label, text, id }: { label: string; text: string; id: string }) {
  const tip = useTip();
  return (
    <span className="info-tip" onPointerEnter={tip.enter} onPointerLeave={tip.leave}>
      <button
        type="button"
        className="info-tip-button"
        aria-label={label}
        aria-describedby={id}
        onFocus={() => tip.focus(true)}
        onBlur={() => tip.focus(false)}
        onClick={tip.tap}
      >
        ⓘ
      </button>
      <span className="info-tip-text" id={id} role="tooltip" hidden={!tip.open}>
        {text}
      </span>
    </span>
  );
}

/** Whether the tip shows: hovered, focused or tapped open, until Escape. */
function useTip() {
  const [hovered, setHovered] = useState(false);
  const [focused, setFocused] = useState(false);
  const [tapped, setTapped] = useState(false);
  const open = hovered || focused || tapped;
  const close = () => {
    setHovered(false);
    setFocused(false);
    setTapped(false);
  };
  useEffect(() => {
    if (!open) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") close();
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [open]);
  const focus = (on: boolean) => {
    setFocused(on);
    if (!on) setTapped(false);
  };
  // Only a mouse hovers: a tap also enters the tip, and is handled as a tap.
  const hover = (on: boolean) => (event: PointerEvent) => {
    if (event.pointerType === "mouse") setHovered(on);
  };
  // A tap focuses the button before it clicks, so a first tap opens the tip and a second closes it,
  // even though the button keeps focus.
  const tap = () => (tapped ? close() : setTapped(true));
  return { open, enter: hover(true), leave: hover(false), focus, tap };
}
