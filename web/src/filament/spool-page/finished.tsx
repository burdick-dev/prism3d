import { useState } from "react";
import { ConfirmDialog } from "../../confirm-dialog";
import { Banner } from "../../ui";
import { Chip } from "../catalog/filters";
import { grams } from "../data/format";
import { type ArchiveReason, archiveSpool, type Changed, deleteSpool, useUpSpool } from "../data/spool-changes";
import { nameOf } from "../data/spool-names";
import type { Spool } from "../data/spools";
import "./finished.css";

const reasons: [ArchiveReason, string][] = [
  ["given_away", "Given away"],
  ["damaged", "Damaged"],
  ["other", "Other"],
];

/**
 * Finished with it, in Edit spool (Figma 159:2652): mark as used up, archive with filament left
 * for a reason, or delete a mistake after asking. Folded under Save until opened, so a change of
 * purchase does not walk past them.
 */
export function FinishedWithIt({
  spool,
  onChanged,
  onDeleted,
  onClose,
}: {
  spool: Spool;
  onChanged: (spool: Spool) => void;
  onDeleted: () => void;
  onClose: () => void;
}) {
  const [reason, setReason] = useState<ArchiveReason | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [confirming, setConfirming] = useState(false);
  const [deleteError, setDeleteError] = useState<string | null>(null);
  const finish = async (change: () => Promise<Changed<Spool>>) => {
    setBusy(true);
    const saved = await change();
    setBusy(false);
    if (!saved.ok) return setError(saved.error);
    onChanged(saved.value);
    onClose();
  };
  const archive = () => {
    if (!reason) return setError("Choose why it is leaving: given away, damaged or other.");
    return finish(() => archiveSpool(spool.code, reason));
  };
  const remove = async () => {
    setBusy(true);
    const deleted = await deleteSpool(spool.code);
    setBusy(false);
    if (!deleted.ok) return setDeleteError(deleted.error);
    onDeleted();
  };
  const inUse = spool.archived_at === null;
  return (
    <>
      <details className="spool-finished">
        <summary>
          Finished with it
          <svg viewBox="0 0 16 16" width="16" height="16" aria-hidden="true">
            <path d="M4 6l4 4 4-4" />
          </svg>
        </summary>
        {inUse ? (
          <div className="spool-finish-row">
            <div>
              <h4>Mark as used up</h4>
              <p>Sets it to 0 g and archives it, whatever the scale says. Its NFC and RFID tags are released.</p>
            </div>
            <button
              type="button"
              className="pill secondary"
              disabled={busy}
              onClick={() => finish(() => useUpSpool(spool.code))}
            >
              Mark as used up
            </button>
          </div>
        ) : null}
        {inUse && spool.remaining_grams > 0 ? (
          <div className="spool-finish-row archive">
            <div>
              <h4>Archive with {grams(spool.remaining_grams)} left</h4>
              <p>For a spool that leaves while it still has filament. It is kept, like a used-up spool.</p>
            </div>
            <button type="button" className="pill secondary" disabled={busy} onClick={archive}>
              Archive
            </button>
            {/* biome-ignore lint/a11y/useSemanticElements: a fieldset's legend cannot sit beside its controls in a row. */}
            <div className="spool-reason" role="group" aria-label="Why">
              <span>Why</span>
              {reasons.map(([value, label]) => (
                <Chip key={value} on={reason === value} onClick={() => setReason(value)}>
                  {label}
                </Chip>
              ))}
            </div>
          </div>
        ) : null}
        <div className="spool-finish-row">
          <div>
            <h4 className="danger">Delete</h4>
            <p>Only for a mistake, such as a spool added twice. Removes it for good.</p>
          </div>
          <button type="button" className="pill secondary danger" onClick={() => setConfirming(true)}>
            Delete…
          </button>
        </div>
      </details>
      {/* Outside the fold, so an outcome stays in sight even if it was folded while waiting. */}
      {error ? <Banner>{error}</Banner> : null}
      {confirming ? (
        <ConfirmDialog
          title={`Delete spool ${nameOf(spool)}?`}
          confirm="Delete spool"
          busyConfirm="Deleting…"
          notice={deleteError}
          busy={busy}
          onCancel={() => {
            setConfirming(false);
            setDeleteError(null);
          }}
          onConfirm={remove}
        >
          It is removed for good. If it was used, archive it instead.
        </ConfirmDialog>
      ) : null}
    </>
  );
}
