import "./hover-details.css";
import {
  type CSSProperties,
  type ReactNode,
  type RefObject,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
} from "react";

/** Milliseconds the details wait after the pointer leaves the trigger and the details. */
const closeDelay = 150;
/** Pixels the details keep from the edge of the window. */
const edge = 8;

/**
 * A button that shows details above it when hovered over, focused, or pressed: a filament slot,
 * a nozzle in the rack, or a nozzle's temperature tile. Pressing only opens them, since a mouse
 * has already opened them by hovering. Escape, or leaving both the button and the details,
 * closes them, and opening announces `summary` to screen readers.
 */
export function HoverDetails({
  className,
  summary,
  details,
  onPress,
  children,
}: {
  /** The button's class, so it keeps the look of the tile it replaces. */
  className: string;
  summary: string;
  /** The details, given the id the button points to. */
  details: (id: string) => ReactNode;
  /** What pressing does instead of opening the details, such as opening a setter. */
  onPress?: () => void;
  children: ReactNode;
}) {
  const [open, setOpen] = useState(false);
  const id = useId();
  const wrap = useRef<HTMLDivElement>(null);
  const button = useRef<HTMLButtonElement>(null);
  /** Leaving the button closes the details after a moment, so the pointer can cross onto them. */
  const leaving = useRef<ReturnType<typeof setTimeout>>(undefined);
  const stay = () => {
    clearTimeout(leaving.current);
    leaving.current = undefined;
  };
  const leave = () => {
    if (leaving.current !== undefined) return;
    leaving.current = setTimeout(() => {
      leaving.current = undefined;
      setOpen(false);
    }, closeDelay);
  };
  const popover = useRef<HTMLDivElement>(null);
  const { shift, below } = usePlacement(open, popover);
  const inside = (target: EventTarget | null) => target instanceof Node && !!wrap.current?.contains(target);
  useEffect(() => {
    if (!open) return;
    // While open, the pointer moving elsewhere closes the details after a moment, and focus
    // moving elsewhere or Escape closes them at once.
    const pointer = (event: Event) => {
      if (inside(event.target)) stay();
      else leave();
    };
    const focus = (event: Event) => {
      if (inside(event.target)) stay();
      else setOpen(false);
    };
    const closeOnEscape = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      // Focus returns to the button only when it was inside these details, and first: the button
      // opens on focus, and the close after it must be the last word.
      if (inside(document.activeElement)) button.current?.focus();
      setOpen(false);
    };
    document.addEventListener("mouseover", pointer);
    document.addEventListener("focusin", focus);
    document.addEventListener("keydown", closeOnEscape);
    return () => {
      document.removeEventListener("mouseover", pointer);
      document.removeEventListener("focusin", focus);
      document.removeEventListener("keydown", closeOnEscape);
      stay();
    };
  }, [open]);
  return (
    <div ref={wrap} className="hover-wrap">
      <button
        ref={button}
        type="button"
        className={className}
        aria-expanded={open}
        aria-controls={id}
        onMouseEnter={() => {
          stay();
          setOpen(true);
        }}
        onMouseLeave={leave}
        onFocus={() => setOpen(true)}
        onClick={() => {
          if (!onPress) return setOpen(true);
          setOpen(false);
          onPress();
        }}
      >
        {children}
      </button>
      {open ? (
        // The popover's padding bridges the gap above the button, so the pointer can reach it.
        <div
          ref={popover}
          className={below ? "hover-popover below" : "hover-popover"}
          style={{ "--shift": `${shift}px` } as CSSProperties}
        >
          {details(id)}
        </div>
      ) : null}
      <span className="visually-hidden" aria-live="polite">
        {open ? summary : ""}
      </span>
    </div>
  );
}

/** How far open details move sideways to stay inside the window, measured once they render. */
/**
 * Where open details sit: shifted sideways to stay inside the window, and below their button
 * when there is no room above. Measured once they render.
 */
function usePlacement(open: boolean, popover: RefObject<HTMLDivElement | null>) {
  const [placement, setPlacement] = useState({ shift: 0, below: false });
  useLayoutEffect(() => {
    if (!open || !popover.current) return setPlacement({ shift: 0, below: false });
    const box = popover.current.getBoundingClientRect();
    const room = window.innerWidth - edge;
    const shift = box.left < edge ? edge - box.left : box.right > room ? room - box.right : 0;
    setPlacement({ shift, below: box.top < edge });
  }, [open, popover]);
  return placement;
}
