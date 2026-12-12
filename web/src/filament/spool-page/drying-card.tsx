import { type DryingRun, runTitle, runValue } from "../data/drying";
import type { Spool } from "../data/spools";
import "../drying/drying.css";

/**
 * The spool's drying runs, newest first (Figma Drying 143:2387, phone 144:2321). This is its drying
 * history; the changes made to the spool are not listed anywhere. A used-up spool takes no new run.
 * Edit is laptop only (decision of 2026-12-11).
 */
export function DryingCard({
  spool,
  narrow,
  onRecord,
  onEdit,
}: {
  spool: Spool;
  narrow: boolean;
  onRecord: () => void;
  onEdit: (run: DryingRun) => void;
}) {
  const archived = spool.archived_at !== null;
  if (archived && !spool.drying.length) return null;
  return (
    <section className="spool-panel spool-list spool-drying" aria-labelledby="drying-title">
      <header>
        <h2 id="drying-title">Drying</h2>
        {archived ? null : (
          <button type="button" className="text-link" onClick={onRecord}>
            {narrow ? "Record" : "Record drying"}
          </button>
        )}
      </header>
      {spool.drying.length ? (
        <ul>
          {spool.drying.map((run) => (
            <li key={run.id}>
              <span>
                <strong>{runTitle(run)}</strong>
                <small>Typed by a person</small>
                {run.notes ? <small>{run.notes}</small> : null}
              </span>
              <span className="drying-value">{runValue(run)}</span>
              {narrow ? null : (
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
          ))}
        </ul>
      ) : null}
    </section>
  );
}
