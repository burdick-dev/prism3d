import { type RefObject, useLayoutEffect, useState } from "react";

/** Pixels a popover keeps from the edge of the window, and from the button it opens beside. */
const edge = 8;

export type Placement = {
  /** How far to move sideways from centered on the button, to stay inside the window. */
  shift: number;
  /** On the button's other side from the one preferred. */
  flipped: boolean;
  /** The most height that fits on the chosen side; the popover scrolls beyond it. */
  room: number | undefined;
};

const unplaced: Placement = { shift: 0, flipped: false, room: undefined };

type Box = { top: number; bottom: number; left: number; width: number };

/**
 * Where a popover centered on a button goes: on the preferred side if it fits there, else the
 * other side if it fits there, else whichever side has more room, kept within the window and
 * scrolling inside. Worked out from the button, so a popover already moved is placed the same.
 */
export function place(
  button: Box,
  popover: { width: number; height: number },
  window: { width: number; height: number },
  prefer: "above" | "below",
): Placement {
  const left = button.left + button.width / 2 - popover.width / 2;
  const right = left + popover.width;
  const shift = left < edge ? edge - left : right > window.width - edge ? window.width - edge - right : 0;
  const above = button.top - 2 * edge;
  const below = window.height - button.bottom - 2 * edge;
  const [preferred, other] = prefer === "above" ? [above, below] : [below, above];
  const flipped = popover.height > preferred && (popover.height <= other || other > preferred);
  return { shift, flipped, room: Math.max(0, Math.floor(flipped ? other : preferred)) };
}

/**
 * Places a popover rendered inside the element that wraps its button (see {@link place}), and
 * places it again whenever its size or the window's changes, as when a disclosure inside it opens.
 */
export function usePlacement(open: boolean, popover: RefObject<HTMLElement | null>, prefer: "above" | "below") {
  const [placement, setPlacement] = useState(unplaced);
  useLayoutEffect(() => {
    const element = popover.current;
    const button = element?.parentElement;
    if (!open || !element || !button) return setPlacement(unplaced);
    const measure = () => {
      const next = place(
        button.getBoundingClientRect(),
        { width: element.offsetWidth, height: element.scrollHeight },
        { width: window.innerWidth, height: window.innerHeight },
        prefer,
      );
      setPlacement((now) =>
        now.shift === next.shift && now.flipped === next.flipped && now.room === next.room ? now : next,
      );
    };
    measure();
    window.addEventListener("resize", measure);
    const observer = typeof ResizeObserver === "undefined" ? undefined : new ResizeObserver(measure);
    observer?.observe(element);
    return () => {
      window.removeEventListener("resize", measure);
      observer?.disconnect();
    };
  }, [open, popover, prefer]);
  return placement;
}
