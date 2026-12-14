import { useEffect, useState } from "react";
import "./info-tip.css";

/**
 * An ⓘ button beside a control, with `text` as its tooltip, given `id` so the control can name it
 * in aria-describedby too. It shows on hover and on keyboard focus, a tap toggles it on a phone,
 * and Escape hides it.
 */
export function InfoTip({ label, text, id }: { label: string; text: string; id: string }) {
  const tip = useTip();
  return (
    <span className="info-tip" onPointerEnter={() => tip.hover(true)} onPointerLeave={() => tip.hover(false)}>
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
  useEffect(() => {
    if (!open) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      setHovered(false);
      setFocused(false);
      setTapped(false);
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [open]);
  const focus = (on: boolean) => {
    setFocused(on);
    if (!on) setTapped(false);
  };
  return { open, hover: setHovered, focus, tap: () => setTapped(!tapped) };
}
