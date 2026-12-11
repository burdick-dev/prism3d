import type { Card } from "../data/catalogue";
import { counted, degrees, drying, summary } from "../data/format";
import { Link } from "../link";
import { Swatch } from "../swatch";

/** One filament in the catalogue. The whole card opens the filament's page. */
export function FilamentCard({ filament }: { filament: Card }) {
  const hidden = filament.colour_count - filament.swatches.length;
  return (
    <li className="filament-card">
      <div className="swatches" aria-hidden="true">
        {filament.swatches.map((hex, index) => (
          // Two colours of a filament can share a hex, so the place in the row is the key.
          <Swatch key={index} hex={hex} />
        ))}
        {hidden > 0 ? <span className="more">+{hidden}</span> : null}
      </div>
      <div className="names">
        <p className="brand">{filament.brand}</p>
        <h2>
          <Link href={`/filament/catalogue/${encodeURIComponent(filament.id)}`}>{filament.name}</Link>
        </h2>
        <p className="meta">{summary(filament.material, filament.diameters, filament.colour_count)}</p>
      </div>
      <dl className="tiles">
        <Tile label="Nozzle" value={degrees(filament.nozzle)} />
        <Tile label="Bed" value={degrees(filament.bed)} />
        <Tile label="Dry" value={drying(filament.drying)} />
      </dl>
      {filament.owned > 0 ? <p className="owned">You own {counted(filament.owned, "spool", "spools")}</p> : null}
    </li>
  );
}

function Tile({ label, value }: { label: string; value: string }) {
  return (
    <div>
      <dt>{label}</dt>
      <dd>{value}</dd>
    </div>
  );
}
