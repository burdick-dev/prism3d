import "./panel.css";
import { type CSSProperties, type ReactNode, useEffect, useLayoutEffect, useRef, useState } from "react";
import type { PanelReading } from "../data/panel-text";
import { usePlacement } from "./placement";

/** Below this width a panel opens as a bottom sheet over the page, as on phones. */
const sheet = "(max-width: 599.98px)";

/** The panel open now, on any card: opening another closes it, so one is open at a time. */
let current: { close: () => void } | null = null;

/** Whether the window is phone-width now, following it as it changes. */
function useSheet() {
  const query = () => (typeof window.matchMedia === "function" ? window.matchMedia(sheet) : null);
  const [matches, setMatches] = useState(() => query()?.matches ?? false);
  useEffect(() => {
    const list = query();
    if (!list) return;
    const change = () => setMatches(list.matches);
    list.addEventListener("change", change);
    return () => list.removeEventListener("change", change);
  }, []);
  return matches;
}

/**
 * A temperature or fan tile's panel (Figma, Temperature panel): its title, the reading, then
 * whatever the tile has to say. Beside its tile it opens under it, or over it when there is more
 * room there; on a phone it is a sheet along the bottom of the window, and it becomes one or the
 * other as the window crosses that width. Escape, the close button, pressing outside it, or
 * opening another panel closes it. Escape and the close button give focus back to the tile.
 */
export function Panel({
  title,
  badge,
  onClose,
  children,
}: {
  title: string;
  /** "Active", for the toolhead in use when there are several. */
  badge?: string | undefined;
  onClose: () => void;
  /** The panel's content, given what closes the panel and gives focus back to its tile. */
  children: (close: () => void) => ReactNode;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const modal = useSheet();
  // Shown before usePlacement measures it below: a dialog not yet shown measures nothing, so it
  // would be placed as if it had no height and only flipped over its tile a moment later.
  useLayoutEffect(() => {
    const element = dialog.current;
    if (!element) return;
    // A sheet goes in the top layer, over everything; beside its tile it stays in the card. Shown
    // the other way already, as when the window crosses the width, it is closed first.
    if (element.open && typeof element.close === "function") element.close();
    // Beside its tile it is opened by its attribute, not show(): show() focuses the close button
    // with scrolling, which moves the page before the panel is placed.
    if (modal && typeof element.showModal === "function") element.showModal();
    else element.setAttribute("open", "");
    // Without scrolling: beside its tile it may hang past the window until it is placed.
    if (!modal) element.focus({ preventScroll: true });
  }, [modal]);
  const { shift, flipped, room } = usePlacement(!modal, dialog, "below");
  /** What had focus when the panel opened: its tile, which gets it back. */
  const [opener] = useState(() => (document.activeElement instanceof HTMLElement ? document.activeElement : null));
  const done = useRef(onClose);
  done.current = () => {
    // While a phone sheet is modal the browser cannot focus its opener.
    if (modal) dialog.current?.close?.();
    onClose();
    opener?.focus();
  };
  const closing = useRef(onClose);
  closing.current = onClose;
  useEffect(() => {
    current?.close();
    const self = { close: () => closing.current() };
    current = self;
    return () => {
      if (current === self) current = null;
    };
  }, []);
  useEffect(() => {
    const closeOnEscape = (event: KeyboardEvent) => {
      if (event.key === "Escape") done.current();
    };
    const elsewhere = (event: MouseEvent) => {
      const element = dialog.current;
      const target = event.target;
      if (!(target instanceof Node) || !element) return;
      // A sheet's backdrop is the dialog itself, since its content fills the rest. Pressing the
      // panel's own tile, beside it in the same wrapper, is left to the tile, which closes it.
      if (target === element || !element.parentElement?.contains(target)) onClose();
    };
    document.addEventListener("keydown", closeOnEscape);
    document.addEventListener("mousedown", elsewhere);
    return () => {
      document.removeEventListener("keydown", closeOnEscape);
      document.removeEventListener("mousedown", elsewhere);
    };
  }, [onClose]);
  return (
    <dialog
      ref={dialog}
      aria-label={title}
      tabIndex={-1}
      className={[modal ? "panel sheet" : "panel", flipped ? "above" : ""].join(" ").trim()}
      style={{ "--shift": `${shift}px`, "--room": room === undefined ? undefined : `${room}px` } as CSSProperties}
      onCancel={(event) => event.preventDefault()}
    >
      <div className="panel-body">
        <header className="panel-head">
          <h4 title={title}>{title}</h4>
          {badge ? (
            <span className="panel-badge">
              <i aria-hidden="true" />
              {badge}
            </span>
          ) : null}
          <button type="button" className="panel-close" aria-label="Close" onClick={() => done.current()}>
            <svg viewBox="0 0 16 16" width="16" height="16" aria-hidden="true">
              <path d="M4 4l8 8M12 4l-8 8" />
            </svg>
          </button>
        </header>
        {children(() => done.current())}
      </div>
    </dialog>
  );
}

/** "62° → 65°" with "Heating" under it: the reading first, large, then its target and state. */
export function PanelValue({ value, unit, reading }: { value: number; unit: "°" | "%"; reading?: PanelReading }) {
  return (
    <div className="panel-reading">
      <p>
        <strong>
          {Math.round(value)}
          {unit}
        </strong>
        {reading?.target != null ? (
          <>
            <span className="arrow" aria-hidden="true">
              →
            </span>
            <span className="visually-hidden">target</span>
            <span className={reading.tone ? `target ${reading.tone}` : "target"}>{reading.target}°</span>
          </>
        ) : null}
      </p>
      {reading?.caption ? <small className={reading.tone}>{reading.caption}</small> : null}
    </div>
  );
}
