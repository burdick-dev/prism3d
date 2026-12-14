import { Banner } from "../../ui";
import { day, money } from "../data/format";
import { getUsedUp, type UsedUpSpool } from "../data/spool-changes";
import { useLoad } from "../data/use-catalog";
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

/** Used up and archived spools, newest first (Figma 155:2520, phone 161:3002). */
export function UsedUp({ narrow }: { narrow: boolean }) {
  const { value: spools, error } = useLoad<UsedUpSpool[]>("used up", getUsedUp);
  if (error) return <Banner>{unreadSpools}</Banner>;
  if (!spools) {
    return (
      <p className="quiet" aria-live="polite">
        Loading…
      </p>
    );
  }
  return (
    <section className="used-up" aria-labelledby="used-up-title">
      <header>
        <h2 id="used-up-title">Used up</h2>
        {narrow ? null : <p>Archived spools, newest first</p>}
      </header>
      {spools.length === 0 ? <p className="quiet">No spool is used up yet.</p> : null}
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
  );
}
