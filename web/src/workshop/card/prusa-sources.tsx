import { clockAt } from "../data/card-text";
import type { PrusaLink } from "../data/prusa-links";
import { enclosureReadings, toolheadReadings } from "../data/readings";
import { ConnectionPill } from "./connection-pill";
import { PrinterGlyph } from "./printer-glyph";

function SyncLabel({ link }: { link: PrusaLink }) {
  const checked = link.cloud.snapshot.checked_at;
  if (!checked) return <>PrusaLink · Prusa Connect not synced yet</>;
  const paired = link.local.status === "connected";
  const label = paired ? "PrusaLink + Prusa Connect" : "Prusa Connect only";
  return (
    <>
      {link.fresh ? `${label} · synced` : "PrusaLink · Prusa Connect last synced"}{" "}
      <time dateTime={checked} title={new Date(checked).toLocaleString()}>
        {clockAt(Date.parse(checked) / 1000)}
      </time>
    </>
  );
}

function localFields({ local, extra }: PrusaLink) {
  if (local.status !== "connected") return "Not answering";
  const fields = ["Printer status"];
  if (local.job_state === "printing" || local.job_state === "paused") {
    if (local.job_progress != null) fields.push("Progress");
    if (local.remaining_seconds != null) fields.push("Time left");
  }
  fields.push(...heaterFields({ local, extra }));
  if (local.toolheads.some((tool) => tool.nozzle?.diameter != null)) fields.push("Nozzle diameter");
  return fields.join(" · ");
}

function heaterFields({ local, extra }: Pick<PrusaLink, "local" | "extra">) {
  const fields: string[] = [];
  for (const reading of [...toolheadReadings(local), ...enclosureReadings(local)]) {
    fields.push(`${reading.label} temperature`);
    if (reading.target != null) fields.push(`${reading.label} target`);
  }
  // A cloud temperature tile can still be displaying a locally reported target.
  for (const reading of extra?.missing ?? []) {
    if (reading.target != null && !extra?.targets.has(reading.label)) fields.push(`${reading.label} target`);
  }
  return fields;
}

function cloudFields({ local, extra, fresh }: PrusaLink) {
  if (local.status !== "connected" && fresh) return "All current readings · Monitoring only";
  if (extra) return [...extra.fields, ...extra.hardware].join(" · ");
  return fresh ? "No additional readings" : "No current readings";
}

/** One disclosure for the complete card, including readings that change source during a print. */
export function PrusaSources({ link }: { link: PrusaLink }) {
  const fallback = link.local.status !== "connected" && link.fresh;
  return (
    <div className="prusa-route">
      <ConnectionPill
        title="Reading sources"
        state={fallback ? "fallback" : link.fresh ? "fresh" : "stale"}
        label={
          <>
            <PrinterGlyph name="cloud" />
            <span>
              <SyncLabel link={link} />
            </span>
          </>
        }
      >
        <dl className="connection-details">
          <dt>PrusaLink</dt>
          <dd>{localFields(link)}</dd>
          <dt>Prusa Connect</dt>
          <dd>{cloudFields(link)}</dd>
        </dl>
      </ConnectionPill>
      {fallback && (
        <p className="job-detail">
          PrusaLink isn't answering on your network. These readings come from Prusa Connect, and controls are off until
          the local connection is back.
        </p>
      )}
      {!!link.extra?.hardware.length && <p className="job-detail">{link.extra.hardware.join(" · ")}</p>}
    </div>
  );
}
