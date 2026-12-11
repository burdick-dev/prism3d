import { Banner } from "../../ui";
import { useArrivalFocus } from "../data/location";
import type { Spool } from "../data/spools";
import { useNarrow } from "../data/use-narrow";
import { useSpool } from "../data/use-spools";
import { Link } from "../link";
import { MY_SPOOLS } from "../my-spools/my-spools";
import { Swatch } from "../swatch";
import { Details, WhereItIs } from "./details";
import { Weight } from "./weight";
import "./spool-page.css";

/** One spool, opened by the number on its label (#123 step 5.2). */
export function SpoolPage({ number }: { number: number }) {
  const { spool, missing, error } = useSpool(number);
  const heading = useArrivalFocus<HTMLHeadingElement>(spool !== null || missing);
  const narrow = useNarrow();
  const back = (
    <Link className="back" href={MY_SPOOLS}>
      ← My spools
    </Link>
  );
  if (!spool) {
    return (
      <>
        {back}
        {error ? <Banner>{error}</Banner> : null}
        {missing ? (
          <div className="empty">
            <h1 ref={heading} tabIndex={-1}>
              Spool not found
            </h1>
            <p>No spool has the number {number}.</p>
          </div>
        ) : null}
        {!missing && !error ? (
          <p className="quiet" aria-live="polite">
            Loading…
          </p>
        ) : null}
      </>
    );
  }
  return (
    <>
      {back}
      <header className="spool-title">
        <Swatch hex={spool.colour?.hex ?? null} hexes={spool.colour?.hexes} size={narrow ? 52 : 64} />
        <div>
          <p className="spool-number">
            Spool #{spool.number}
            <Status spool={spool} />
          </p>
          <h1 ref={heading} tabIndex={-1}>
            {spool.colour?.name ?? "Unknown colour"}
          </h1>
          <p className="spool-meta">{meta(spool, narrow)}</p>
        </div>
      </header>
      <div className="spool-columns">
        <div className="spool-main">
          <Weight spool={spool} narrow={narrow} />
        </div>
        <div className="spool-side">
          <WhereItIs spool={spool} />
          <Details spool={spool} />
        </div>
      </div>
    </>
  );
}

/** Where the spool is, when that is worth a badge. */
function Status({ spool }: { spool: Spool }) {
  const status = spool.archived_at
    ? { tone: "used", text: "Used up" }
    : spool.place?.kind === "printer"
      ? { tone: "printing", text: "In a printer" }
      : spool.place?.kind === "dryer"
        ? { tone: "drying", text: "Drying" }
        : null;
  if (!status) return null;
  return (
    <span className="status-pill">
      <span className={`status-dot ${status.tone}`} aria-hidden="true" />
      {status.text}
    </span>
  );
}

/** "Panchroma Basic PLA · PLA · 1.75 mm · #5EBDDB · TD 1.5"; shorter on a phone. */
function meta(spool: Spool, narrow: boolean): string {
  const filament = spool.filament;
  if (!filament) return "Its colour has left the Open Filament Database.";
  const parts = [`${filament.brand} ${filament.name}`];
  if (!narrow) {
    parts.push(filament.material);
    if (filament.diameters.length) parts.push(`${filament.diameters.join(" / ")} mm`);
  }
  const hex = spool.colour?.hex;
  if (hex) parts.push(`#${hex.replace(/^#/, "").toUpperCase()}`);
  const td = spool.colour?.transmission_distance;
  if (td != null) parts.push(`TD ${td}`);
  return parts.join(" · ");
}
