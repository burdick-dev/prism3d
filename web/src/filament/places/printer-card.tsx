import type { PlaceCard } from "../data/places";
import {
  amsDetail,
  detachedSummary,
  noPosition,
  type Position,
  type PrinterGroup,
  positionsOf,
  printerSummary,
  reportedAt,
  reportedLine,
} from "../data/printer-places";
import { Link } from "../link";
import { Head, placeHref } from "./place-card";
import { Chips } from "./place-grid";

/** What the printers column says under its cards (Figma 230:2625). */
const PRINTERS_NOTE =
  "Each AMS is a place of its own and keeps its spools when it is unplugged. A printer records only the moves it " +
  "sees: a spool it reads by its RFID tag is placed here by itself, and a spool taken out goes to Not placed.";

/**
 * One spot under a printer: an AMS position, or an external holder, which opens its place page.
 * Shows its spools or Empty, and what the printer reports there when that differs from its spool.
 */
function Cell({
  label,
  name,
  href,
  spools,
  reported,
}: {
  label: string;
  name: string;
  href?: string;
  spools: PlaceCard["spools"];
  reported?: string | null;
}) {
  return (
    <section className="place-spot" aria-label={name}>
      <h4 className="place-spot-label">{href ? <Link href={href}>{label}</Link> : label}</h4>
      {spools.length ? <Chips spools={spools} /> : <p className="place-empty">Empty</p>}
      {reported ? <p className="place-reported">{reportedLine(reported)}</p> : null}
    </section>
  );
}

function Positions({ place, cells }: { place: PlaceCard; cells: Position[] }) {
  const loose = noPosition(place);
  return (
    <>
      <div className="printer-cells">
        {cells.map((cell) => (
          <Cell
            key={cell.position}
            label={`Position ${cell.position}`}
            name={`${place.name}, position ${cell.position}`}
            spools={cell.spools}
            reported={reportedAt(place, cell.position)}
          />
        ))}
      </div>
      {loose.length ? <Cell label="No position yet" name={`${place.name}, no position yet`} spools={loose} /> : null}
    </>
  );
}

/** An AMS attached to its printer, drawn in a box with its positions (Figma 230:2576). */
function AmsBox({ place }: { place: PlaceCard }) {
  return (
    <section className="printer-box" aria-label={place.name}>
      <header className="printer-box-head">
        <Link href={placeHref(place.id)}>{place.name}</Link>
        {amsDetail(place) ? <small>{amsDetail(place)}</small> : null}
      </header>
      <Positions place={place} cells={positionsOf(place)} />
    </section>
  );
}

/** A printer's external holders: boxed beside its AMS units, or on their own (Figma 230:2593, 230:2604). */
function Holders({ holders, boxed }: { holders: PlaceCard[]; boxed: boolean }) {
  const cells = (
    <div className={holders.length > 1 ? "printer-cells" : "printer-cells one"}>
      {holders.map((holder) => (
        <Cell
          key={holder.id}
          label={holder.label ?? holder.name}
          name={holder.name}
          href={placeHref(holder.id)}
          spools={holder.spools}
          reported={reportedAt(holder, null)}
        />
      ))}
    </div>
  );
  if (!holders.length) return null;
  return boxed ? <div className="printer-box">{cells}</div> : cells;
}

/** A workshop printer with its AMS units and external holders (Figma 230:2570, 230:2598, 230:2618). */
export function PrinterCard({ group }: { group: PrinterGroup }) {
  return (
    <section className="place-card printer" aria-label={group.printer.name}>
      <Head name={group.printer.name} summary={printerSummary(group)} />
      {group.units.map((unit) => (
        <AmsBox key={unit.id} place={unit} />
      ))}
      <Holders holders={group.holders} boxed={group.units.length > 0} />
    </section>
  );
}

/**
 * An AMS no printer reports now, with the spools it keeps (Figma 232:2172); or an external holder
 * still holding spools after its printer was removed.
 */
export function DetachedCard({ place, onRename }: { place: PlaceCard; onRename: (place: PlaceCard) => void }) {
  const links =
    place.kind === "ams" ? (
      <p className="place-links">
        <button type="button" className="text-link" aria-label={`Rename ${place.name}`} onClick={() => onRename(place)}>
          Rename
        </button>
      </p>
    ) : null;
  return (
    <section className="place-card printer" aria-label={place.name}>
      <Head name={place.name} href={placeHref(place.id)} summary={detachedSummary(place)} links={links} />
      {place.kind === "ams" ? (
        <Positions place={place} cells={positionsOf(place, false)} />
      ) : (
        <Chips spools={place.spools} />
      )}
    </section>
  );
}

/**
 * The printers column: each printer, then AMS units no printer reports now, then what a printer
 * records, which a phone leaves out (Figma 237:2559).
 */
export function PrintersColumn({
  printers,
  detached,
  narrow,
  onRename,
}: {
  printers: PrinterGroup[];
  detached: PlaceCard[];
  narrow: boolean;
  onRename: (place: PlaceCard) => void;
}) {
  return (
    <div className="places-column">
      <h2 className="places-label">Printers</h2>
      {printers.map((group) => (
        <PrinterCard key={group.printer.id} group={group} />
      ))}
      {detached.map((place) => (
        <DetachedCard key={place.id} place={place} onRename={onRename} />
      ))}
      {narrow ? null : <p className="place-note">{PRINTERS_NOTE}</p>}
    </div>
  );
}
