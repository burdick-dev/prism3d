import { useRef } from "react";
import { useMasonry } from "../../masonry";
import { materialName } from "../../material";
import { counted, grams } from "../data/format";
import { type Group, groupKey, type ListedSpool } from "../data/spools";
import { Link } from "../link";
import { ListedCode } from "../listed-code";
import { Meter } from "../meter";
import { Swatch } from "../swatch";
import "./spool-groups.css";

/**
 * Filaments' spools as masonry cards: each card goes under the shortest column, so a long card
 * leaves no gap beside it. The cards stay in list order in the page.
 */
export function SpoolGroups({ groups }: { groups: Group[] }) {
  const grid = useRef<HTMLDivElement>(null);
  useMasonry(grid, groups.map((group) => `${groupKey(group)}:${group.spools.length}`).join(" "));
  return (
    <div className="spool-shelf">
      <div ref={grid} className="spool-groups">
        {groups.map((group) => (
          <SpoolGroup key={groupKey(group)} group={group} />
        ))}
      </div>
    </div>
  );
}

/** One filament's spools on My spools. */
export function SpoolGroup({ group }: { group: Group }) {
  const filament = group.filament;
  const name = filament ? `${filament.brand} ${filament.name}` : "Not in the catalog";
  const meta = filament
    ? [
        materialName(filament.material),
        ...(filament.diameters.length ? [`${filament.diameters.join(" / ")} mm`] : []),
      ].join(" · ")
    : "Their color has left the Open Filament Database";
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

/** A spool on a list: its color, code and place, and how much is left. */
export function SpoolRow({ spool }: { spool: ListedSpool }) {
  const color = spool.color?.name ?? "Unknown color";
  return (
    <li>
      <Swatch hex={spool.color?.hex ?? null} hexes={spool.color?.hexes} size={20} />
      <div className="spool-name">
        <p className="spool-title">
          <Link href={`/filament/spools/${spool.code}`}>{color}</Link>
          <ListedCode code={spool.code} />
        </p>
        {spool.place ? <p>{spool.place.path}</p> : null}
      </div>
      <div className="spool-left">
        <p>{grams(spool.remaining_grams)} left</p>
        <Meter remaining={spool.remaining_grams} starting={spool.starting_grams} low={spool.running_low} />
      </div>
    </li>
  );
}
