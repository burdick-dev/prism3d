import { addSpoolHref } from "../add-spool/add-spool";
import type { Color } from "../data/catalog";
import { Link } from "../link";
import { Swatch } from "../swatch";

type ColorsProps = { filament: string; colors: Color[]; owned: Record<string, number> };

/**
 * Every color of the filament, with its transmission distance, how many spools you own, and a
 * link to add a spool of it.
 */
export function Colors({ filament, colors, owned }: ColorsProps) {
  return (
    <section className="filament-panel colors" aria-labelledby="colors-title">
      <header>
        <h2 id="colors-title">Colors</h2>
        <p>TD is transmission distance, for HueForge</p>
      </header>
      <ul>
        {colors.map((color) => {
          const count = owned[color.id] ?? 0;
          const notes = [
            color.transmission_distance !== null ? `TD ${color.transmission_distance}` : null,
            count > 0 ? `You own ${count}` : null,
          ].filter(Boolean);
          return (
            <li key={color.id} className={count > 0 ? "owned" : undefined}>
              <Swatch hex={color.hex} hexes={color.hexes} size={28} />
              <div>
                <p className="name">{color.name}</p>
                {notes.length ? <p className="notes">{notes.join(" · ")}</p> : null}
              </div>
              <Link className="add" href={addSpoolHref(filament, color.id)} aria-label={`Add a spool of ${color.name}`}>
                Add
              </Link>
            </li>
          );
        })}
      </ul>
    </section>
  );
}
