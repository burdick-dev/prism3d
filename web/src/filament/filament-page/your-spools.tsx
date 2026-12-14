import { Banner } from "../../ui";
import { counted } from "../data/format";
import type { Group, ListedSpool } from "../data/spools";
import { useShelf } from "../data/use-spools";
import { SpoolRow } from "../my-spools/group";
import "../my-spools/my-spools.css";

/** Your spools of a filament, or of one of its colors when `color` is given. */
export function spoolsOf(groups: Group[], filament: string, color?: string): ListedSpool[] {
  return groups
    .filter((group) => group.filament?.id === filament)
    .flatMap((group) => group.spools)
    .filter((spool) => color === undefined || spool.color?.id === color);
}

type YourSpoolsProps = { title: string; filament: string; color?: string };

/** The spools you have of this filament or color (Figma 175:3366, 177:3415). None, no card. */
export function YourSpools({ title, filament, color }: YourSpoolsProps) {
  const { shelf, error } = useShelf();
  const banner = error ? <Banner>{error}</Banner> : null;
  const spools = shelf ? spoolsOf(shelf.groups, filament, color) : [];
  if (spools.length === 0) return banner;
  return (
    <>
      {banner}
      <section className="spool-group your-spools" aria-labelledby="your-spools-title">
        <header>
          <h2 id="your-spools-title">{title}</h2>
          <p>{counted(spools.length, "spool", "spools")}</p>
        </header>
        <ul>
          {spools.map((spool) => (
            <SpoolRow key={spool.id} spool={spool} />
          ))}
        </ul>
      </section>
    </>
  );
}
