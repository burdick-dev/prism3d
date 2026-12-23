/** Keep the anchored panel clear of the viewport edge and its own trigger. */
const edge = 8;

export function followAnchor(
  popover: HTMLElement,
  anchor: HTMLElement,
  prefer: "above" | "below",
  flippedClass: string,
) {
  const view = popover.ownerDocument.defaultView;
  if (!view) return () => {};
  const measure = () => {
    const { top, bottom, left, width } = anchor.getBoundingClientRect();
    const popoverLeft = left + (width - popover.offsetWidth) / 2;
    const minimum = edge - popoverLeft;
    const maximum = view.innerWidth - edge - popover.offsetWidth - popoverLeft;
    const shift = minimum > 0 ? minimum : Math.min(maximum, 0);
    const above = top - 2 * edge;
    const below = view.innerHeight - bottom - 2 * edge;
    const [preferred, other] = prefer === "above" ? [above, below] : [below, above];
    const height = popover.scrollHeight;
    const flipped = height > preferred && (height <= other || other > preferred);
    popover.classList.toggle(flippedClass, flipped);
    popover.style.setProperty("--shift", `${shift}px`);
    popover.style.setProperty("--room", `${Math.max(0, Math.floor(flipped ? other : preferred))}px`);
  };
  measure();
  view.addEventListener("resize", measure);
  const observer = typeof ResizeObserver === "undefined" ? undefined : new ResizeObserver(measure);
  observer?.observe(popover);
  return () => {
    view.removeEventListener("resize", measure);
    observer?.disconnect();
  };
}
