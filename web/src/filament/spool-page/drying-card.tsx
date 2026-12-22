import { useRef, useState } from "react";
import { useAccess } from "../../access";
import { Banner } from "../../ui";
import { peakText, targetText } from "../data/assisted";
import { type DryingRun, measured, runSource, runTitle, runValue, shortDay, span } from "../data/drying";
import { getSpool, type Spool } from "../data/spools";
import { type HistoryEntry, HistorySession } from "../drying/history-session";
import "../drying/drying.css";

const UNREAD = "The drying was saved, but this spool could not be read again. Reload the page to see it.";

function AutomaticDetails({ run, correct }: { run: DryingRun; correct?: ((entry: HistoryEntry) => void) | undefined }) {
  const readings = measured(run.session_peak_watts, run.session_energy_kwh);
  const end = run.hours === null ? null : new Date(Date.parse(run.started_at) + run.hours * 3_600_000);
  const { place, automatic_session_id: id } = run;
  return (
    <>
      {end && <small>{span(run.started_at, end.toISOString())}</small>}
      {readings && <small>{readings}</small>}
      <small>Target: {targetText(run)}</small>
      {run.peak_temperature_celsius != null && (
        <small>Session peak temperature: {peakText(run.peak_temperature_celsius)}</small>
      )}
      {correct && place && id && (
        <button
          type="button"
          className="text-link"
          aria-label={`Correct session, ${shortDay(run.started_at)}, ${place.name}`}
          onClick={() => correct({ place, id })}
        >
          Correct session
        </button>
      )}
    </>
  );
}

/**
 * A drying run spans several spools, so saving one answers with no spool: `reread` reads this one
 * again, and `unread` says when that failed, so the card does not quietly show the old runs. Only
 * the latest read is shown, so a slow earlier one can't bring back a run as it was before an edit.
 */
export function useDryingReread(code: string, replace: (spool: Spool) => void) {
  const [unread, setUnread] = useState(false);
  const latest = useRef(0);
  const reread = async () => {
    const mine = ++latest.current;
    try {
      const again = await getSpool(code);
      if (mine !== latest.current) return;
      if (again) replace(again);
      setUnread(false);
    } catch {
      if (mine === latest.current) setUnread(true);
    }
  };
  return { reread, unread };
}

/**
 * The spool's drying runs, newest first (Figma Drying 143:2387, phone 144:2321; a run an AMS is
 * still drying 266:2636, phone 266:2668). This is its drying history; the changes made to the spool
 * are not listed anywhere. A used-up spool takes no new run. Edit is laptop only (decision of
 * 2026-12-11), and only for a run a person typed: what an AMS recorded cannot be edited.
 */
export function DryingCard({
  spool,
  narrow,
  unread,
  onRecord,
  onEdit,
}: {
  spool: Spool;
  narrow: boolean;
  unread: boolean;
  onRecord: () => void;
  onEdit: (run: DryingRun) => void;
}) {
  const archived = spool.archived_at !== null;
  const guest = useAccess().role === "guest";
  const [entry, setEntry] = useState<HistoryEntry | null>(null);
  const correct = guest || unread ? undefined : setEntry;
  if (archived && !spool.drying.length) return null;
  return (
    <section className="spool-panel spool-list spool-drying" aria-labelledby="drying-title">
      <header>
        <h2 id="drying-title">Drying</h2>
        {archived || guest ? null : (
          <button type="button" className="text-link" onClick={onRecord}>
            {narrow ? "Record" : "Record drying"}
          </button>
        )}
      </header>
      {unread ? <Banner>{UNREAD}</Banner> : null}
      {spool.drying.length ? (
        <ul>
          {spool.drying.map((run) => (
            <HistoryRow key={run.id} {...{ run, narrow, correct, onEdit }} />
          ))}
        </ul>
      ) : null}
      {entry && !guest && <HistorySession entry={entry} close={() => setEntry(null)} />}
    </section>
  );
}

type RowProps = {
  run: DryingRun;
  narrow: boolean;
  correct?: ((entry: HistoryEntry) => void) | undefined;
  onEdit: (run: DryingRun) => void;
};

function HistoryRow({ run, narrow, correct, onEdit }: RowProps) {
  const automatic = Boolean(run.automatic_session_id);
  return (
    <li className={automatic ? "automatic-run" : undefined}>
      <span>
        <strong>{runTitle(run)}</strong>
        <small>{runSource(run, narrow)}</small>
        {automatic && <AutomaticDetails run={run} correct={correct} />}
        {run.notes ? <small>{run.notes}</small> : null}
      </span>
      <span className="drying-value">{runValue(run)}</span>
      {correct && !narrow && !run.from_ams && !automatic && (
        <button
          type="button"
          className="text-link"
          aria-label={`Edit drying of ${runTitle(run)}`}
          onClick={() => onEdit(run)}
        >
          Edit
        </button>
      )}
    </li>
  );
}
