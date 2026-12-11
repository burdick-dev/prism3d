import { addSpoolHref } from "../add-spool/add-spool";
import type { Colour } from "../data/catalogue";
import { Link } from "../link";
import { Swatch } from "../swatch";

type ColoursProps = { filament: string; colours: Colour[]; owned: Record<string, number> };

/**
 * Every colour of the filament, with its transmission distance, how many spools you own, and a
 * link to add a spool of it.
 */
export function Colours({ filament, colours, owned }: ColoursProps) {
  return (
    <section className="filament-panel colours" aria-labelledby="colours-title">
      <header>
        <h2 id="colours-title">Colours</h2>
        <p>TD is transmission distance, for HueForge</p>
      </header>
      <ul>
        {colours.map((colour) => {
          const count = owned[colour.id] ?? 0;
          const notes = [
            colour.transmission_distance !== null ? `TD ${colour.transmission_distance}` : null,
            count > 0 ? `You own ${count}` : null,
          ].filter(Boolean);
          return (
            <li key={colour.id} className={count > 0 ? "owned" : undefined}>
              <Swatch hex={colour.hex} hexes={colour.hexes} size={28} />
              <div>
                <p className="name">{colour.name}</p>
                {notes.length ? <p className="notes">{notes.join(" · ")}</p> : null}
              </div>
              <Link
                className="add"
                href={addSpoolHref(filament, colour.id)}
                aria-label={`Add a spool of ${colour.name}`}
              >
                Add
              </Link>
            </li>
          );
        })}
      </ul>
    </section>
  );
}
