import { type FormEvent, useState } from "react";
import { Banner } from "../../ui";
import { day } from "../data/format";
import { type Changed, removeSpool, restoreSpool, unremoveSpool } from "../data/spool-changes";
import type { Spool } from "../data/spools";
import { weighingOf } from "./weigh";

const reasons: Record<string, string> = { given_away: "Given away", damaged: "Damaged", other: "Archived" };

/**
 * A used up or archived spool's banner (Figma 154:2698, 410:3637). Not used up after all asks what
 * it has left, by scale reading or directly; its released tags stay released. Remove takes it out
 * of Used up and every picker too; a removed spool's banner says so and offers Restore (410:3848).
 */
export function UsedUpBanner({ spool, onChanged }: { spool: Spool; onChanged: (spool: Spool) => void }) {
  const [asking, setAsking] = useState(false);
  const [scale, setScale] = useState("");
  const [left, setLeft] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  if (!spool.archived_at) return null;
  const change = async (send: () => Promise<Changed<Spool>>) => {
    setBusy(true);
    const saved = await send();
    setBusy(false);
    if (!saved.ok) return setError(saved.error);
    setError(null);
    onChanged(saved.value);
  };
  if (spool.removed_at) {
    return (
      <Removed spool={spool} busy={busy} error={error} onRestore={() => change(() => unremoveSpool(spool.code))} />
    );
  }
  const when = day(spool.archived_at);
  const title = spool.archive_reason
    ? `${reasons[spool.archive_reason] ?? "Archived"} on ${when}`
    : `Used up on ${when}`;
  const submit = async (event: FormEvent) => {
    event.preventDefault();
    const checked = weighingOf(scale, left);
    if (!checked.ok) return setError(checked.error);
    setBusy(true);
    const saved = await restoreSpool(spool.code, checked.weighing);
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
            Archived: it no longer shows in My spools, Places, totals or Spoolman’s lists. Remove it to take it out of
            Used up, search and spool pickers too.
          </p>
        </div>
        {asking ? null : (
          <div className="spool-used-up-actions">
            <button
              type="button"
              className="pill secondary"
              disabled={busy}
              onClick={() => change(() => removeSpool(spool.code))}
            >
              Remove
            </button>
            <button type="button" className="pill secondary" onClick={() => setAsking(true)}>
              Not used up after all
            </button>
          </div>
        )}
      </div>
      {!asking && error ? <Banner>{error}</Banner> : null}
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
          <p className="spool-note">Its NFC and RFID tags stay released; link them again if it keeps them.</p>
          {error ? <Banner>{error}</Banner> : null}
        </form>
      ) : null}
    </section>
  );
}

/** A removed spool's banner: when it was removed and used up, and Restore. */
function Removed({
  spool,
  busy,
  error,
  onRestore,
}: {
  spool: Spool;
  busy: boolean;
  error: string | null;
  onRestore: () => void;
}) {
  const used = spool.archived_at ? ` · used up on ${day(spool.archived_at)}` : "";
  return (
    <section className="spool-used-up" aria-label="Removed">
      <div className="spool-used-up-row">
        <div>
          <p className="spool-used-up-title">{`Removed on ${day(spool.removed_at ?? "")}${used}`}</p>
          <p className="spool-note">
            It no longer shows in My spools, Used up, search or any spool picker. Its prints still name it and open this
            page. Restore brings it back to Used up.
          </p>
        </div>
        <button type="button" className="pill secondary" disabled={busy} onClick={onRestore}>
          {busy ? "Restoring…" : "Restore"}
        </button>
      </div>
      {error ? <Banner>{error}</Banner> : null}
    </section>
  );
}
