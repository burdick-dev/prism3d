import { useRef } from "react";
import { useMasonry } from "../../masonry";
import { materialName } from "../../material";
import { counted, grams, weight } from "../data/format";
import { type Group, groupKey, HOLDING, type ListedSpool } from "../data/spools";
import { StockChange } from "../frame";
import { useFilamentCapabilities } from "../host";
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

/** A group's heading and the line under it. */
function heading(group: Group): [string, string] {
  const filament = group.filament;
  if (filament) {
    const diameters = filament.diameters.length ? [`${filament.diameters.join(" / ")} mm`] : [];
    return [`${filament.brand} ${filament.name}`, [materialName(filament.material), ...diameters].join(" · ")];
  }
  if (group.to_choose) return ["Filament to be chosen", "AMS matching skips these until you choose their filament"];
  return ["Not in the catalog", "Their color has left the Open Filament Database"];
}

/** One filament's spools on My spools (Figma 729:267 for spools whose filament is to be chosen). */
export function SpoolGroup({ group }: { group: Group }) {
  const [name, meta] = heading(group);
  const hideMatching = !useFilamentCapabilities().printers && group.to_choose;
  return (
    <section className="spool-group" aria-label={name}>
      <header>
        <div>
          <h2>{name}</h2>
          {hideMatching ? null : <p>{meta}</p>}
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

/**
 * A spool on a list: its color, code and place, and how much is left. One whose filament is to be
 * chosen is named by what the seller called it, and links to Choose filament.
 */
export function SpoolRow({ spool }: { spool: ListedSpool }) {
  const color = spool.color?.name ?? spool.to_choose ?? "Unknown color";
  return (
    <li>
      <Swatch hex={spool.color?.hex ?? null} hexes={spool.color?.hexes} size={20} />
      <div className="spool-name">
        <p className="spool-title">
          <Link href={`/filament/spools/${spool.code}`}>{color}</Link>
          <ListedCode code={spool.code} />
        </p>
        <p>{spool.place?.path ?? HOLDING}</p>
        {spool.to_choose ? (
          <p>
            {weight(spool.starting_grams)} ·{" "}
            <StockChange>
              <Link href={`/filament/spools/${spool.code}?choose`}>Choose a match →</Link>
            </StockChange>
          </p>
        ) : null}
      </div>
      <div className="spool-left">
        <p>{grams(spool.remaining_grams)} left</p>
        <Meter remaining={spool.remaining_grams} starting={spool.starting_grams} low={spool.running_low} />
      </div>
    </li>
  );
}
