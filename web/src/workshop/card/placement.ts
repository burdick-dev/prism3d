import { type RefObject, useLayoutEffect, useState } from "react";

/** Pixels a popover keeps from the edge of the window. */
const edge = 8;

/**
 * Where a popover anchored to a button sits: shifted sideways to stay inside the window, and
 * flipped to the button's other side when its preferred side has no room. Measured once it
 * renders.
 */
export function usePlacement(open: boolean, popover: RefObject<HTMLElement | null>, prefer: "above" | "below") {
  const [placement, setPlacement] = useState({ shift: 0, flipped: false });
  useLayoutEffect(() => {
    if (!open || !popover.current) return setPlacement({ shift: 0, flipped: false });
    const box = popover.current.getBoundingClientRect();
    const right = window.innerWidth - edge;
    const shift = box.left < edge ? edge - box.left : box.right > right ? right - box.right : 0;
    const flipped = prefer === "above" ? box.top < edge : box.bottom > window.innerHeight - edge;
    setPlacement({ shift, flipped });
  }, [open, popover, prefer]);
  return placement;
}
