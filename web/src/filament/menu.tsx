import { type KeyboardEvent, type ReactNode, useEffect, useId, useRef, useState } from "react";
import "./menu.css";

export type MenuItem = { label: string; action: () => void };

/**
 * A button that opens a list of choices below it, as the spool page's More menu (Figma 300:2997)
 * does. It closes on a choice, on Escape, or on a click outside it. A choice or Escape puts focus
 * back on the button, since the item that had it is gone.
 */
export function Menu({ trigger, className, items }: { trigger: ReactNode; className: string; items: MenuItem[] }) {
  const [open, setOpen] = useState(false);
  const menu = useId();
  const root = useRef<HTMLDivElement>(null);
  const button = useRef<HTMLButtonElement>(null);
  const close = () => {
    setOpen(false);
    button.current?.focus();
  };
  useEffect(() => {
    if (!open) return;
    const outside = (event: MouseEvent) => {
      if (!root.current?.contains(event.target as Node)) setOpen(false);
    };
    document.addEventListener("mousedown", outside);
    return () => document.removeEventListener("mousedown", outside);
  }, [open]);
  const closeOnEscape = (event: KeyboardEvent) => {
    if (event.key === "Escape") close();
  };
  const choose = (action: () => void) => () => {
    close();
    action();
  };
  return (
    <div className="more-menu" ref={root}>
      <button
        ref={button}
        type="button"
        className={className}
        aria-haspopup="menu"
        aria-expanded={open}
        aria-controls={open ? menu : undefined}
        onClick={() => setOpen((current) => !current)}
        onKeyDown={closeOnEscape}
      >
        {trigger}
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
