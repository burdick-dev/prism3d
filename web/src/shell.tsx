import { type KeyboardEvent, type ReactNode, useId, useRef, useState } from "react";
import { Mark } from "./brand/mark";
import "./shell.css";

const destinations = [
  { label: "Printers", href: "/" },
  { label: "Filament", href: "/filament" },
  { label: "Projects" },
  { label: "Settings", href: "/settings" },
];

/**
 * The page frame: the side navigation, or below 900px a top bar whose menu button shows the
 * navigation under it. Escape closes the menu and returns focus to the button.
 */
export function Shell({ current, children }: { current: string; children: ReactNode }) {
  const [open, setOpen] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  const navId = useId();
  function onKey(event: KeyboardEvent) {
    if (event.key === "Escape" && open) {
      setOpen(false);
      button.current?.focus();
    }
  }
  return (
    <div className="shell">
      <aside className="sidebar" onKeyDown={onKey}>
        <div className="sidebar-top">
          <div className="brand">
            <Mark className="mark" />
            <span>Prism3D</span>
          </div>
          <button
            ref={button}
            type="button"
            className="menu-button"
            aria-label="Menu"
            aria-expanded={open}
            aria-controls={navId}
            onClick={() => setOpen(!open)}
          >
            <svg viewBox="0 0 16 16" aria-hidden="true">
              <path d="M2.5 4.5h11M2.5 8h11M2.5 11.5h11" />
            </svg>
          </button>
        </div>
        <nav id={navId} className={open ? "open" : undefined}>
          {destinations.map((item) =>
            item.href ? (
              <a
                key={item.label}
                className={item.label === current ? "current" : undefined}
                aria-current={item.label === current ? "page" : undefined}
                href={item.href}
              >
                {item.label}
              </a>
            ) : (
              <span key={item.label}>{item.label}</span>
            ),
          )}
        </nav>
      </aside>
      <main>{children}</main>
    </div>
  );
}
