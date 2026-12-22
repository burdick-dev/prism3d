import type { Climate } from "../data/place-climate";
import type { PlaceCard } from "../data/places";
import {
  amsDetail,
  detachedSummary,
  manualHolder,
  noPosition,
  noteAt,
  type Position,
  type PrinterGroup,
  positionsOf,
  printerSummary,
  slotState,
} from "../data/printer-places";
import { StockChange } from "../frame";
import { Link } from "../link";
import { useAssign } from "./assign-spool";
import { PlaceClimate } from "./climate";
import { FormerHolder } from "./former-holder";
import { Head, placeHref } from "./place-card";
import { Chips } from "./place-grid";
import { SlotContents } from "./slot-contents";

/** What the printers column says under its cards (Figma 230:2625). */
const PRINTERS_NOTE =
  "Swatch, material and % come from the printer. Name, code and grams come from your inventory, once a spool is assigned. A reported color is not an assignment.";

type PlaceClimates = ReadonlyMap<string, Climate>;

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
  climate?: Climate | undefined;
  spools: PlaceCard["spools"];
  place?: PlaceCard;
  position?: number | null;
}) {
  const choose = useAssign(place, position);
  const note = place && noteAt(place, position);
  const state = place && slotState(place, position);
  return (
    <section className="place-spot" aria-label={name}>
      <h4 className="place-spot-label">
        {href ? <Link href={href}>{label}</Link> : label}
        {state ? <span className={state === "Mismatch" ? "slot-warning" : undefined}>{state}</span> : null}
      </h4>
      <PlaceClimate climate={climate} />
      {place ? (
        <SlotContents place={place} position={position} name={name} spools={spools} choose={choose} />
      ) : (
        <Chips spools={spools} />
      )}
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
function AmsBox({ place, climate }: { place: PlaceCard; climate?: Climate | undefined }) {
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
  holders,
}: {
  place: PlaceCard;
  climate?: Climate | undefined;
  onRename: (place: PlaceCard) => void;
  holders: PlaceCard[];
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
        <FormerHolder place={place} holders={holders} />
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
  const holders = printers.flatMap((group) => group.holders.filter(manualHolder));
  return (
    <div className="places-column">
      <h2 className="places-label">Printers</h2>
      {printers.map((group) => (
        <PrinterCard key={group.printer.id} group={group} climate={climate} />
      ))}
      {detached.map((place) => (
        <DetachedCard
          key={place.code}
          place={place}
          climate={climate.get(place.code)}
          onRename={onRename}
          holders={holders}
        />
      ))}
      {narrow ? null : <p className="place-note">{PRINTERS_NOTE}</p>}
    </div>
  );
}
