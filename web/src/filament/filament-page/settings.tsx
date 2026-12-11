import type { Filament, SizeSummary, StoreLink } from "../data/catalogue";
import { span, weight } from "../data/format";

/** Nozzle, bed and drying temperatures, and density, as the maker gives them. */
export function PrintSettings({ filament }: { filament: Filament }) {
  const dry = filament.drying;
  const dryFor = dry?.hours != null ? `°C for ${dry.hours} h` : "°C";
  return (
    <section className="filament-panel" aria-labelledby="settings-title">
      <h2 id="settings-title">Print settings</h2>
      <dl className="setting-tiles">
        <Setting label="Nozzle" value={span(filament.nozzle)} unit="°C" />
        <Setting label="Bed" value={span(filament.bed)} unit="°C" />
        <Setting label="Dry" value={dry?.temperature != null ? String(dry.temperature) : "—"} unit={dryFor} />
        <Setting label="Density" value={filament.density !== null ? String(filament.density) : "—"} unit="g/cm³" />
      </dl>
    </section>
  );
}

function Setting({ label, value, unit }: { label: string; value: string; unit: string }) {
  return (
    <div>
      <dt>{label}</dt>
      <dd>
        <span className="value">{value}</span>
        {value === "—" ? null : <span className="unit"> {unit}</span>}
      </dd>
    </div>
  );
}

/** The sizes the filament is sold in, the empty spool's weight, and where to buy each. */
export function Sizes({ filament }: { filament: Filament }) {
  if (filament.sizes.length === 0) return null;
  const several = filament.diameters.length > 1;
  return (
    <section className="filament-panel sizes" aria-labelledby="sizes-title">
      <h2 id="sizes-title">Sizes</h2>
      <ul>
        {filament.sizes.map((size) => (
          <li key={`${size.weight}-${size.diameter}-${size.refill}`}>
            <div>
              <p className="name">
                {weight(size.weight)} {size.refill ? "refill" : "spool"}
                {several ? ` · ${size.diameter} mm` : ""}
              </p>
              {size.empty_spool_weight !== null ? (
                <p className="notes">Empty spool weighs {weight(size.empty_spool_weight)}</p>
              ) : null}
            </div>
            {storesFor(filament, size).map((store) => (
              <a key={store.store} className="buy" href={store.url} rel="noreferrer" target="_blank">
                Buy at {store.store} ↗
              </a>
            ))}
          </li>
        ))}
      </ul>
    </section>
  );
}

/** A link for each store selling the size, from the first colour that names it there. */
export function storesFor(filament: Filament, size: SizeSummary): StoreLink[] {
  const links = new Map<string, StoreLink>();
  for (const colour of filament.colours) {
    for (const offered of colour.sizes) {
      const same =
        offered.weight === size.weight && offered.diameter === size.diameter && offered.refill === size.refill;
      if (!same) continue;
      for (const store of offered.stores) {
        if (size.stores.includes(store.store) && !links.has(store.store)) links.set(store.store, store);
      }
    }
  }
  return [...links.values()];
}
