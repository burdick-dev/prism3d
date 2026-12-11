import { Link } from "./link";

const sections = [
  { label: "My spools", href: "/filament/spools" },
  { label: "Catalogue", href: "/filament/catalogue" },
  { label: "Places" },
];

/**
 * The filament app's sections. Places is listed by the design but is not built yet (#123 step
 * 5.4), so it is not a link.
 */
export function Sections({ current }: { current: string }) {
  return (
    <nav className="sections" aria-label="Filament">
      {sections.map((section) =>
        section.href ? (
          <Link
            key={section.label}
            className={section.label === current ? "chip on" : "chip"}
            aria-current={section.label === current ? "page" : undefined}
            href={section.href}
          >
            {section.label}
          </Link>
        ) : (
          <span key={section.label} className="chip">
            {section.label}
          </span>
        ),
      )}
    </nav>
  );
}

/** An address, without a closing bracket or the full stop or comma after it. */
const address = /(https?:\/\/[^\s)]*[^\s).,])/;

/** Where the catalogue comes from, as the snapshot words it, with its addresses as links. */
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
