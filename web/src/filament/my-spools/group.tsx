import { counted, grams } from "../data/format";
import type { Group, ListedSpool } from "../data/spools";
import { Link } from "../link";
import { Meter } from "../meter";
import { Swatch } from "../swatch";

/** One filament's spools on My spools. */
export function SpoolGroup({ group }: { group: Group }) {
  const filament = group.filament;
  const name = filament ? `${filament.brand} ${filament.name}` : "Not in the catalogue";
  const meta = filament
    ? [filament.material, ...(filament.diameters.length ? [`${filament.diameters.join(" / ")} mm`] : [])].join(" · ")
    : "Their colour has left the Open Filament Database";
  return (
    <section className="spool-group" aria-label={name}>
      <header>
        <div>
          <h2>{name}</h2>
          <p>{meta}</p>
        </div>
        <p>{counted(group.spools.length, "spool", "spools")}</p>
      </header>
      <ul>
        {group.spools.map((spool) => (
          <SpoolRow key={spool.id} spool={spool} />
        ))}
      </ul>
    </section>
  );
}

function SpoolRow({ spool }: { spool: ListedSpool }) {
  const colour = spool.colour?.name ?? "Unknown colour";
  const detail = [`#${spool.number}`, spool.place?.name].filter(Boolean).join(" · ");
  return (
    <li>
      <Swatch hex={spool.colour?.hex ?? null} hexes={spool.colour?.hexes} size={20} />
      <div className="spool-name">
        <Link href={`/filament/spools/${spool.number}`}>{colour}</Link>
        <p>{detail}</p>
      </div>
      <div className="spool-left">
        <p>{grams(spool.remaining_grams)} left</p>
        <Meter remaining={spool.remaining_grams} starting={spool.starting_grams} low={spool.running_low} />
      </div>
    </li>
  );
}
