import type { Climate } from "../data/place-climate";
import type { PlaceCard } from "../data/places";
import {
  amsDetail,
  detachedSummary,
  noPosition,
  noteAt,
  type Position,
  type PrinterGroup,
  positionsOf,
  printerSummary,
  reportedAt,
  reportedLine,
} from "../data/printer-places";
import { StockChange } from "../frame";
import { Link } from "../link";
import { useAssign } from "./assign-spool";
import { PlaceClimate } from "./climate";
import { Head, placeHref } from "./place-card";
import { Chips } from "./place-grid";

/** What the printers column says under its cards (Figma 230:2625). */
const PRINTERS_NOTE =
  "Each AMS is a place of its own and keeps its spools when it is unplugged. A printer records only the moves it " +
  "sees: a spool it reads by its RFID tag is placed here by itself, and a spool taken out goes to Holding.";

type PlaceClimates = ReadonlyMap<string, Climate>;

/** An unassigned slot still reports its contents to a read-only visitor. */
function SlotLabel({ name, report, choose }: { name: string; report?: string; choose?: () => void }) {
  const className = report ? "place-reported" : "place-empty";
  const label = report ?? "Empty";
  if (!choose) return <span className={className}>{label}</span>;
  return (
    <button
      type="button"
      className={className}
      aria-label={report ? undefined : `Assign a spool to ${name}`}
      onClick={choose}
    >
      {label}
    </button>
  );
}

/**
 * One spot under a printer: an AMS position, or an external holder, which opens its place page.
 * Shows its spools or Empty, and what the printer reports there when that differs from its spool.
 */
function Cell({
  label,
  name,
  href,
  climate,
  spools,
  place,
  position = null,
}: {
  label: string;
  name: string;
  href?: string;
  climate?: Climate;
  spools: PlaceCard["spools"];
  place?: PlaceCard;
  position?: number | null;
}) {
  const choose = useAssign(place, position);
  const reported = place && reportedAt(place, position);
  const note = place && noteAt(place, position);
  return (
    <section className="place-spot" aria-label={name}>
      <h4 className="place-spot-label">{href ? <Link href={href}>{label}</Link> : label}</h4>
      <PlaceClimate climate={climate} />
      {spools.length ? <Chips spools={spools} /> : <SlotLabel name={name} choose={choose} />}
      {reported ? <SlotLabel name={name} report={reportedLine(reported)} choose={choose} /> : null}
      {note ? <p className="place-note">{note}</p> : null}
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
            place={place}
            position={cell.position}
          />
        ))}
      </div>
      {loose.length ? <Cell label="No position yet" name={`${place.name}, no position yet`} spools={loose} /> : null}
    </>
  );
}

/** An AMS attached to its printer, drawn in a box with its positions (Figma 230:2576). */
function AmsBox({ place, climate }: { place: PlaceCard; climate?: Climate }) {
  return (
    <section className="printer-box" aria-label={place.name}>
      <header className="printer-box-head">
        <Link href={placeHref(place.code)}>{place.name}</Link>
        {amsDetail(place) ? <small>{amsDetail(place)}</small> : null}
      </header>
      <PlaceClimate climate={climate} />
      <Positions place={place} cells={positionsOf(place)} />
    </section>
  );
}

/** A printer's external holders: boxed beside its AMS units, or on their own (Figma 230:2593, 230:2604). */
function Holders({ holders, boxed, climate }: { holders: PlaceCard[]; boxed: boolean; climate: PlaceClimates }) {
  const cells = (
    <div className={holders.length > 1 ? "printer-cells" : "printer-cells one"}>
      {holders.map((holder) => (
        <Cell
          key={holder.code}
          label={holder.label ?? holder.name}
          name={holder.name}
          href={placeHref(holder.code)}
          climate={climate.get(holder.code)}
          spools={holder.spools}
          place={holder}
        />
      ))}
    </div>
  );
  if (!holders.length) return null;
  return boxed ? <div className="printer-box">{cells}</div> : cells;
}

/** A workshop printer with its AMS units and external holders (Figma 230:2570, 230:2598, 230:2618). */
export function PrinterCard({ group, climate }: { group: PrinterGroup; climate: PlaceClimates }) {
  return (
    <section className="place-card printer" aria-label={group.printer.name}>
      <Head name={group.printer.name} summary={printerSummary(group)} />
      {group.units.map((unit) => (
        <AmsBox key={unit.code} place={unit} climate={climate.get(unit.code)} />
      ))}
      <Holders holders={group.holders} boxed={group.units.length > 0} climate={climate} />
    </section>
  );
}

/**
 * An AMS no printer reports now, with the spools it keeps (Figma 232:2172); or an external holder
 * still holding spools after its printer was removed.
 */
export function DetachedCard({
  place,
  climate,
  onRename,
}: {
  place: PlaceCard;
  climate?: Climate;
  onRename: (place: PlaceCard) => void;
}) {
  const links =
    place.kind === "ams" ? (
      <StockChange>
        <p className="place-links">
          <button
            type="button"
            className="text-link"
            aria-label={`Rename ${place.name}`}
            onClick={() => onRename(place)}
          >
            Rename
          </button>
        </p>
      </StockChange>
    ) : null;
  return (
    <section className="place-card printer" aria-label={place.name}>
      <Head name={place.name} href={placeHref(place.code)} summary={detachedSummary(place)} links={links} />
      <PlaceClimate climate={climate} />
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
  climate,
  narrow,
  onRename,
}: {
  printers: PrinterGroup[];
  detached: PlaceCard[];
  climate: PlaceClimates;
  narrow: boolean;
  onRename: (place: PlaceCard) => void;
}) {
  return (
    <div className="places-column">
      <h2 className="places-label">Printers</h2>
      {printers.map((group) => (
        <PrinterCard key={group.printer.id} group={group} climate={climate} />
      ))}
      {detached.map((place) => (
        <DetachedCard key={place.code} place={place} climate={climate.get(place.code)} onRename={onRename} />
      ))}
      {narrow ? null : <p className="place-note">{PRINTERS_NOTE}</p>}
    </div>
  );
}
