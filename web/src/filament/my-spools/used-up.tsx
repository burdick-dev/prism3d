import { Banner } from "../../ui";
import { day, money } from "../data/format";
import type { UsedUpSpool } from "../data/spool-changes";
import { type SpoolFilters, usedUpFiltered } from "../data/spool-filters";
import { unreadSpools } from "../data/use-spools";
import { Link } from "../link";
import { ListedCode } from "../listed-code";
import { Swatch } from "../swatch";
import "./used-up.css";

const reasons: Record<string, string> = { given_away: "given away", damaged: "damaged", other: "archived" };

/** "Bambu Lab PLA Basic · used up Nov 28 · $19.99"; a phone leaves out "used up". */
export function usedUpLine(spool: UsedUpSpool, narrow: boolean): string {
  const date = day(spool.archived_at).replace(/, \d{4}$/, "");
  const how = spool.reason ? reasons[spool.reason] : "used up";
  const parts = [
    spool.filament ? `${spool.filament.brand} ${spool.filament.name}` : "Not in the catalog",
    narrow && !spool.reason ? date : `${how} ${date}`,
  ];
  if (spool.price !== null && spool.currency) parts.push(money(spool.price, spool.currency));
  return parts.join(" · ");
}

type Props = { narrow: boolean; spools: UsedUpSpool[] | null; error: string | null; filters: SpoolFilters };

/**
 * Used up and archived spools, newest first, that the search, material and brand let through
 * (Figma 155:2520, phone 161:3002).
 */
export function UsedUp({ narrow, spools: all, error, filters }: Props) {
  const banner = error ? <Banner>{unreadSpools}</Banner> : null;
  if (!all) {
    if (banner) return banner;
    return (
      <p className="quiet" aria-live="polite">
        Loading…
      </p>
    );
  }
  const spools = usedUpFiltered(all, filters);
  return (
    <>
      {banner}
      <section className="used-up" aria-labelledby="used-up-title">
        <header>
          <h2 id="used-up-title">Used up</h2>
          {narrow ? null : <p>Archived spools, newest first</p>}
        </header>
        {all.length === 0 ? <p className="quiet">No spool is used up yet.</p> : null}
        {all.length > 0 && spools.length === 0 ? <p className="quiet">No spool matches. Try another search.</p> : null}
        <ul>
          {spools.map((spool) => (
            <li key={spool.id}>
              <Swatch hex={spool.color?.hex ?? null} hexes={spool.color?.hexes} size={20} />
              <div className="spool-name">
                <p className="spool-title">
                  <Link href={`/filament/spools/${spool.code}`}>{spool.color?.name ?? "Unknown color"}</Link>
                  <ListedCode code={spool.code} />
                </p>
                <p>{usedUpLine(spool, narrow)}</p>
              </div>
            </li>
          ))}
        </ul>
        <p className="used-up-note">
          {narrow
            ? "Kept with their prints and what you paid."
            : "Used-up spools are kept with their prints and what you paid."}
        </p>
      </section>
    </>
  );
}
