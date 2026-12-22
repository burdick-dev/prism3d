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
  choose?: (() => void) | undefined;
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
      ) : choose ? (
        <button type="button" className="place-reported" onClick={choose}>
          {reading.linked_code ? `Use RFID spool ${reading.linked_code}` : "Review mismatch →"}
        </button>
      ) : null}
    </>
  );
}

export function SlotContents(props: Props) {
  const { place, position, spools, choose } = props;
  if (manualHolder(place)) return <ManualHolder {...props} />;
  const reading = readingAt(place, position);
  if (reading && slotState(place, position) === "Mismatch") return <Mismatch {...props} reading={reading} />;
  if (!reading?.loaded) return <WithoutLoad {...props} />;
  if (!spools.length) return <UnassignedLoad reading={reading} choose={choose} />;
  return (
    <>
      <Chips spools={spools} />
      <Reading reading={reading} assigned />
    </>
  );
}

function UnassignedLoad({ reading, choose }: { reading: PrinterReading; choose?: (() => void) | undefined }) {
  if (!choose) {
    return (
      <div className="slot-loaded">
        <ReportTile reading={reading} />
      </div>
    );
  }
  return (
    <button type="button" className="slot-loaded" onClick={choose}>
      <ReportTile reading={reading} />
      <span>{reading.linked_code ? `Use RFID spool ${reading.linked_code}` : "Assign spool"} →</span>
    </button>
  );
}

function ManualHolder({ spools, choose, name }: Props) {
  return (
    <>
      {spools.length ? (
        <>
          <Chips spools={spools} />
          {choose ? (
            <button type="button" className="text-link" onClick={choose}>
              Change spool
            </button>
          ) : null}
        </>
      ) : choose ? (
        <button type="button" className="place-empty" aria-label={`Assign a spool to ${name}`} onClick={choose}>
          No spool assigned
        </button>
      ) : (
        <span className="place-empty">No spool assigned</span>
      )}
      <p className="place-note">
        This printer doesn’t report what’s on its holder. Its card shows the spool assigned here.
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
      {reported && choose ? (
        <button type="button" className="place-reported" onClick={choose}>
          {reportedLine(reported)}
        </button>
      ) : reported ? (
        <span className="place-reported">{reportedLine(reported)}</span>
      ) : null}
      {!spools.length && !reported ? <EmptySlot choose={choose} name={name} unknown={!!unknown} /> : null}
    </>
  );
}

function EmptySlot({ choose, name, unknown }: Pick<Props, "choose" | "name"> & { unknown: boolean }) {
  if (!choose) return <span className="place-empty">{unknown ? "Not reported" : "Empty"}</span>;
  return (
    <button type="button" className="place-empty" aria-label={`Assign a spool to ${name}`} onClick={choose}>
      {unknown ? "Assign a spool" : "Empty"}
    </button>
  );
}
