import type { ReactNode } from "react";

const destinations = [
  { label: "Printers", href: "/" },
  { label: "Filament" },
  { label: "Projects" },
  { label: "Settings" },
];

export function Shell({ children }: { children: ReactNode }) {
  return (
    <div className="shell">
      <aside className="sidebar">
        <div className="brand">
          <span className="mark" aria-hidden="true" />
          <span>Prism3D</span>
        </div>
        <nav>
          {destinations.map((item) =>
            item.href ? (
              <a key={item.label} className="current" href={item.href}>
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
