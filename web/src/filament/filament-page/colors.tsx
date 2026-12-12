import { type Color, colorHref } from "../data/catalog";
import { withFrom } from "../data/printer-slot";
import { Link } from "../link";
import { Swatch } from "../swatch";

type ColorsProps = { colors: Color[]; owned: Record<string, number>; from?: string };

/** "TD 1.5 · You own 1": a color's transmission distance and how many spools of it you own. */
export function colorNotes(color: Color, owned: number): string {
  return [
    color.transmission_distance !== null ? `TD ${color.transmission_distance}` : null,
    owned > 0 ? `You own ${owned}` : null,
  ]
    .filter(Boolean)
    .join(" · ");
}

/** Every color of the filament; each opens its color page (Figma 175:3295). */
export function Colors({ colors, owned, from = "" }: ColorsProps) {
  return (
    <section className="filament-panel colors" aria-labelledby="colors-title">
      <header className="panel-head">
        <h2 id="colors-title">Colors</h2>
        <p>Open a color for its codes, sizes and label · TD is transmission distance</p>
      </header>
      <ul>
        {colors.map((color) => {
          const count = owned[color.id] ?? 0;
          const notes = colorNotes(color, count);
          return (
            <li key={color.id} className={count > 0 ? "owned" : undefined}>
              <Swatch hex={color.hex} hexes={color.hexes} size={28} />
              <div>
                <Link className="name" href={withFrom(colorHref(color.id), from)}>
                  {color.name}
                </Link>
                {notes ? <p className="notes">{notes}</p> : null}
              </div>
            </li>
          );
        })}
      </ul>
    </section>
  );
}
