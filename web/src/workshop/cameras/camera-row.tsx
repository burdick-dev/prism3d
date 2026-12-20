import { reachLabel } from "../card/job-state";
import { clockAt } from "../data/card-text";
import { type FleetPrinter, type PersonalPrinter, snapshotTimeLeft } from "../data/fleet-printer";
import { formatLeft, type Printer, progressPercent, reach, secondsLeft } from "../data/printers";
import { CameraTileAction, CameraTileActions } from "./camera-tile-actions";

export function CameraNotice({ printer, open }: { printer: Printer; open: () => void }) {
  const count = printer.errors?.length ?? 0;
  if (!count) return null;
  const text = `${count} ${count === 1 ? "notice" : "notices"}`;
  return (
    <button type="button" className="camera-notice" aria-label={`${text}, ${printer.name}`} onClick={open}>
      <span aria-hidden="true">▲</span> {text}
    </button>
  );
}

function snapshotStatus({ reading, progress, remaining, snapshot }: PersonalPrinter) {
  return [
    reading.label,
    progress == null ? null : `${progress}%`,
    remaining == null ? null : snapshotTimeLeft(remaining),
    "Prusa Connect",
    `Last checked ${new Date(snapshot.checked_at).toLocaleString()}`,
  ]
    .filter(Boolean)
    .join(" · ");
}

function rowStatus(printer: Printer) {
  const state = reach(printer);
  if (state === "offline" && printer.offline_since != null) return `Offline since ${clockAt(printer.offline_since)}`;
  if (state === "finished") {
    const at = printer.job_ended_at != null ? ` ${clockAt(printer.job_ended_at)}` : "";
    return `Finished${at} · Clear the plate`;
  }
  if (state === "idle") return "Idle · Ready to print";
  const progress = progressPercent(printer);
  const left = secondsLeft(printer);
  return [reachLabel(state), progress == null ? null : `${progress}%`, left == null ? null : formatLeft(left)]
    .filter(Boolean)
    .join(" · ");
}

export function CameraRow({
  printer,
  open,
  showCard,
}: {
  printer: FleetPrinter;
  open: () => void;
  showCard: () => void;
}) {
  const { camera, name } = printer;
  const personal = "snapshot" in printer;
  return (
    <article className="camera-row" data-snapshot={personal || undefined} aria-label={name}>
      <h2 title={name}>
        <span className={`camera-row-dot ${personal ? printer.reading.tone : reach(printer)}`} aria-hidden="true" />
        {name}
      </h2>
      <p>{personal ? snapshotStatus(printer) : rowStatus(printer)}</p>
      <CameraTileActions>
        {!personal && <CameraNotice printer={printer} open={showCard} />}
        {camera ? (
          <CameraTileAction focusTarget="reopen" icon="reopen" label={`Open camera, ${name}`} onClick={open} />
        ) : (
          <>
            <span className="no-camera-label">No camera</span>
            <CameraTileAction focusTarget="card" icon="card" label={`Show full card, ${name}`} onClick={showCard} />
          </>
        )}
      </CameraTileActions>
    </article>
  );
}
