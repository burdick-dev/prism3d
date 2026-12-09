import type { ReactNode } from "react";
import { Mark } from "./brand/mark";
import "./shell.css";

const destinations = [
  { label: "Printers", href: "/" },
  { label: "Filament" },
  { label: "Projects" },
  { label: "Settings", href: "/settings" },
];

export function Shell({ current, children }: { current: string; children: ReactNode }) {
  return (
    <div className="shell">
      <aside className="sidebar">
        <div className="brand">
          <Mark className="mark" />
          <span>Prism3D</span>
        </div>
        <nav>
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
