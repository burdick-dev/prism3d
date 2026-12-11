import { type FormEvent, useState } from "react";
import { Banner } from "../../ui";
import { day } from "../data/format";
import { historyLines } from "../data/history";
import { restoreSpool } from "../data/spool-changes";
import type { Spool } from "../data/spools";
import { weighingOf } from "./weigh";

const reasons: Record<string, string> = { given_away: "Given away", damaged: "Damaged", other: "Archived" };

/**
 * A used up or archived spool's banner (Figma 154:2698). Not used up after all asks what it has
 * left, by scale reading or directly; its released tags stay released.
 */
export function UsedUpBanner({ spool, onChanged }: { spool: Spool; onChanged: (spool: Spool) => void }) {
  const [asking, setAsking] = useState(false);
  const [scale, setScale] = useState("");
  const [left, setLeft] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  if (!spool.archived_at) return null;
  const when = day(spool.archived_at);
  const title = spool.archive_reason
    ? `${reasons[spool.archive_reason] ?? "Archived"} on ${when}`
    : `Used up on ${when}`;
  const submit = async (event: FormEvent) => {
    event.preventDefault();
    const checked = weighingOf(scale, left);
    if (!checked.ok) return setError(checked.error);
    setBusy(true);
    const saved = await restoreSpool(spool.number, checked.weighing);
    setBusy(false);
    if (!saved.ok) return setError(saved.error);
    onChanged(saved.value);
  };
  return (
    <section className="spool-used-up" aria-label="Used up">
      <div className="spool-used-up-row">
        <div>
          <p className="spool-used-up-title">{title}</p>
          <p className="spool-note">
            Archived: it no longer shows in My spools, Places, totals or Spoolman’s lists. Its history and what you paid
            are kept.
          </p>
        </div>
        {asking ? null : (
          <button type="button" className="pill secondary" onClick={() => setAsking(true)}>
            Not used up after all
          </button>
        )}
      </div>
      {asking ? (
        <form className="spool-weigh" aria-label="Not used up after all" onSubmit={submit} noValidate>
          <div className="spool-weigh-fields">
            <label>
              <span>{spool.holder ? "Scale reading, with the spool" : "Scale reading, filament only"}</span>
              <input inputMode="decimal" value={scale} onChange={(event) => setScale(event.target.value)} />
            </label>
            <label>
              <span>Or set what is left</span>
              <input inputMode="decimal" value={left} onChange={(event) => setLeft(event.target.value)} />
            </label>
            <button type="submit" className="pill primary" disabled={busy}>
              {busy ? "Putting back…" : "Put back"}
            </button>
          </div>
          <p className="spool-note">Its NFC and Bambu RFID tags stay released; link them again if it keeps them.</p>
          {error ? <Banner>{error}</Banner> : null}
        </form>
      ) : null}
    </section>
  );
}

/** History, newest first (Figma: History card on One spool). */
export function History({ spool }: { spool: Spool }) {
  const lines = historyLines(spool.history);
  return (
    <section className="spool-panel" aria-labelledby="history-title">
      <h2 id="history-title">History</h2>
      <ol className="spool-history">
        {lines.map((line, index) => (
          // Counted from the oldest, so an entry keeps its key as newer ones are added above it.
          <li key={lines.length - index}>
            <strong>{line.title}</strong>
            <span>{line.detail}</span>
          </li>
        ))}
      </ol>
    </section>
  );
}
