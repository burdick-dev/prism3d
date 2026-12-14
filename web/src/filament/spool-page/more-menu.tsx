import { type KeyboardEvent, useEffect, useId, useRef, useState } from "react";
import { navigate } from "../data/location";
import { likeHref } from "../data/spool-details";

/**
 * The spool page's More menu (Figma 300:2997): Add another like this, Edit purchase and Edit filament, and
 * Link to the catalog for a custom spool the catalog now has. It closes on a choice, on Escape, or
 * on a click outside it.
 */
export function MoreMenu({
  number,
  onEdit,
  onDetails,
  onLink,
}: {
  number: number;
  onEdit: () => void;
  onDetails: () => void;
  onLink?: () => void;
}) {
  const [open, setOpen] = useState(false);
  const menu = useId();
  const root = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!open) return;
    const outside = (event: MouseEvent) => {
      if (!root.current?.contains(event.target as Node)) setOpen(false);
    };
    document.addEventListener("mousedown", outside);
    return () => document.removeEventListener("mousedown", outside);
  }, [open]);
  const closeOnEscape = (event: KeyboardEvent) => {
    if (event.key === "Escape") setOpen(false);
  };
  const choose = (action: () => void) => () => {
    setOpen(false);
    action();
  };
  const items = [
    { label: "Add another like this", action: () => navigate(likeHref(number)) },
    { label: "Edit purchase", action: onEdit },
    { label: "Edit filament", action: onDetails },
    ...(onLink ? [{ label: "Link to the catalog", action: onLink }] : []),
  ];
  return (
    <div className="more-menu" ref={root}>
      <button
        type="button"
        className="pill secondary"
        aria-haspopup="menu"
        aria-expanded={open}
        aria-controls={open ? menu : undefined}
        onClick={() => setOpen((current) => !current)}
        onKeyDown={closeOnEscape}
      >
        More ▾
      </button>
      {open ? (
        <div id={menu} role="menu" className="more-menu-list" onKeyDown={closeOnEscape}>
          {items.map((item) => (
            <button key={item.label} type="button" role="menuitem" onClick={choose(item.action)}>
              {item.label}
            </button>
          ))}
        </div>
      ) : null}
    </div>
  );
}
