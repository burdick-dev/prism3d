import { materialName } from "../../material";
import { grams } from "../data/format";
import type { Chip, PlaceCard } from "../data/places";
import {
  manualHolder,
  type PrinterReading,
  readingAt,
  reportedAt,
  reportedLine,
  slotState,
} from "../data/printer-places";
import { Link } from "../link";
import { Swatch } from "../swatch";
import { Chips } from "./place-grid";

type Props = {
  place: PlaceCard;
  position: number | null;
  name: string;
  spools: Chip[];
  choose: () => void;
};

/** Keep the printer's exact swatch and percentage distinct from the recorded spool and grams. */
function Reading({ reading, assigned = false }: { reading: PrinterReading; assigned?: boolean }) {
  const material = reading.material ? materialName(reading.material) : "Loaded";
  const percent = reading.remaining !== null ? ` · ${Math.round(reading.remaining)}%` : "";
  const rfid = reading.linked_code ? " · RFID" : "";
  return (
    <span className="slot-reading">
      <Swatch hex={reading.color} size={assigned ? 16 : 24} />
      <span>{`${assigned ? "Printer: " : ""}${material}${percent}${rfid}`}</span>
    </span>
  );
}

function ReportTile({ reading }: { reading: PrinterReading }) {
  if (!reading.loaded) return <span>Printer reports empty</span>;
  const details = reading.material || reading.color || reading.remaining !== null;
  return (
    <>
      <Reading reading={reading} />
      <small>{details ? "Reported by printer" : "Printer gave no details"}</small>
    </>
  );
}

/** A known RFID owner already here must be corrected on its spool, not linked to another roll. */
function Mismatch({ reading, spools, choose }: Props & { reading: PrinterReading }) {
  const owner = spools.find((spool) => spool.code === reading.linked_code);
  const review = owner ?? (!reading.loaded ? spools[0] : null);
  return (
    <>
      <div className="slot-loaded">
        <ReportTile reading={reading} />
      </div>
      {spools.map((spool) => (
        <Link className="slot-warning" key={spool.id} href={`/filament/spools/${spool.code}`}>
          Recorded here: {spool.color?.name ?? "Unknown color"} · {spool.code} · {grams(spool.remaining_grams)}
        </Link>
      ))}
      {review ? (
        <Link className="place-reported" href={`/filament/spools/${review.code}`}>
          Review mismatch →
        </Link>
      ) : (
        <button type="button" className="place-reported" onClick={choose}>
          {reading.linked_code ? `Use RFID spool ${reading.linked_code}` : "Review mismatch →"}
        </button>
      )}
    </>
  );
}

export function SlotContents(props: Props) {
  const { place, position, spools, choose } = props;
  if (manualHolder(place)) return <ManualHolder {...props} />;
  const reading = readingAt(place, position);
  if (reading && slotState(place, position) === "Mismatch") return <Mismatch {...props} reading={reading} />;
  if (reading?.loaded && !spools.length) {
    return (
      <button type="button" className="slot-loaded" onClick={choose}>
        <ReportTile reading={reading} />
        <span>{reading.linked_code ? `Use RFID spool ${reading.linked_code}` : "Assign spool"} →</span>
      </button>
    );
  }
  if (reading?.loaded) {
    return (
      <>
        <Chips spools={spools} />
        <Reading reading={reading} assigned />
      </>
    );
  }
  return <WithoutLoad {...props} />;
}

function ManualHolder({ spools, choose, name }: Props) {
  return (
    <>
      {spools.length ? (
        <>
          <Chips spools={spools} />
          <button type="button" className="text-link" onClick={choose}>
            Change spool
          </button>
        </>
      ) : (
        <button type="button" className="place-empty" aria-label={`Assign a spool to ${name}`} onClick={choose}>
          No spool assigned
        </button>
      )}
      <p className="place-note">
        This printer doesn’t report what’s on its holder. Its card shows the spool you assign here.
      </p>
    </>
  );
}

function WithoutLoad({ place, position, spools, choose, name }: Props) {
  const reported = reportedAt(place, position);
  const unknown = place.readings && !readingAt(place, position);
  return (
    <>
      {spools.length ? <Chips spools={spools} /> : null}
      {reported ? (
        <button type="button" className="place-reported" onClick={choose}>
          {reportedLine(reported)}
        </button>
      ) : null}
      {!spools.length && !reported ? (
        <button type="button" className="place-empty" aria-label={`Assign a spool to ${name}`} onClick={choose}>
          {unknown ? "Assign a spool" : "Empty"}
        </button>
      ) : null}
    </>
  );
}
