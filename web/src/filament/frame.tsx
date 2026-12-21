import type { ReactNode } from "react";
import { useAccess } from "../access";
import { appPath } from "../app-path";
import { catalogAddress, mySpoolsAddress } from "./data/remembered-search";
import { useFilamentCapabilities, useStandaloneFilament } from "./host";
import { Link } from "./link";

export function StockChange({ children }: { children: ReactNode }) {
  return useAccess().role === "guest" ? null : children;
}

/** Printer-specific instructions don't apply to an inventory without printer integration. */
export function WithPrinters({ children }: { children: ReactNode }) {
  return useFilamentCapabilities().printers ? children : null;
}

export function ProductName() {
  return useStandaloneFilament() ? "Filament by Prism3D" : "Prism3D";
}

const sections = () => [
  { label: "My spools", href: mySpoolsAddress() },
  { label: "Catalog", href: catalogAddress() },
  { label: "Places", href: "/filament/places" },
];

/**
 * The filament app's sections. A list's own chip keeps the address it shows now, since what it
 * remembers is saved only after it is drawn.
 */
export function Sections({ current }: { current?: string }) {
  return (
    <nav className="sections" aria-label="Filament">
      {sections().map((section) => (
        <Link
          key={section.label}
          className={section.label === current ? "chip on" : "chip"}
          aria-current={section.label === current ? "page" : undefined}
          href={section.label === current ? appPath() + window.location.search : section.href}
        >
          {section.label}
        </Link>
      ))}
    </nav>
  );
}

/** An address, without a closing bracket or the full stop or comma after it. */
const address = /(https?:\/\/[^\s)]*[^\s).,])/;

/** Where the catalog comes from, as the snapshot words it, with its addresses as links. */
export function Attribution({ text }: { text: string | null }) {
  if (!text) return null;
  const parts = text.split(address);
  return (
    <footer className="attribution">
      <p>
        {parts.map((part, index) =>
          // Split by a capturing pattern, so every odd part is an address.
          index % 2 ? (
            <a key={index} href={part} rel="noreferrer" target="_blank">
              {part}
            </a>
          ) : (
            part
          ),
        )}
      </p>
    </footer>
  );
}
