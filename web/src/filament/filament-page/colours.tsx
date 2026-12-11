import type { Colour } from "../data/catalogue";
import { Swatch } from "../swatch";

/** Every colour of the filament, with its transmission distance and how many spools you own. */
export function Colours({ colours, owned }: { colours: Colour[]; owned: Record<string, number> }) {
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
            </li>
          );
        })}
      </ul>
    </section>
  );
}
