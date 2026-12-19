import { type KeyboardEvent, type ReactNode, useId, useRef, useState } from "react";
import { Mark } from "./brand/mark";
import { LIBRARY, WORKSPACE } from "./projects/paths";
import "./shell.css";

const projects = [
  { label: "Library", href: LIBRARY },
  { label: "Workspace", href: WORKSPACE },
  { label: "Settings", href: "/settings" },
];

const workshop = [{ label: "Printers", href: "/" }, { label: "Filament", href: "/filament" }, ...projects];

type Props = { current: string; children: ReactNode; standaloneProjects?: boolean };

/**
 * The page frame: the side navigation, or below 900px a top bar whose menu button shows the
 * navigation under it. Escape closes the menu and returns focus to the button.
 */
export function Shell({ current, children, standaloneProjects = false }: Props) {
  const destinations = standaloneProjects ? projects : workshop;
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
            <span>{standaloneProjects ? "Projects" : "Prism3D"}</span>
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
        <nav id={navId} aria-label="Main" className={open ? "open" : undefined}>
          {destinations.map((item) => (
            <a
              key={item.label}
              className={item.label === current ? "current" : undefined}
              aria-current={item.label === current ? "page" : undefined}
              href={item.href}
            >
              {item.label}
            </a>
          ))}
        </nav>
      </aside>
      <main>{children}</main>
    </div>
  );
}
