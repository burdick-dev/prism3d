import { useEffect, useId, useRef, useState } from "react";
import { ConfirmDialog } from "../../confirm-dialog";
import { Banner, Button } from "../../ui";
import {
  getMoving,
  leftAfter,
  type Moving,
  movingRows,
  needsReplacement,
  type Replacement,
  replacements,
} from "../data/deleting";
import { grams } from "../data/format";
import { keys, useRead } from "../data/query";
import { deleteSpool, getUsedUp, type UsedUpSpool } from "../data/spool-changes";
import { nameOf } from "../data/spool-names";
import { getShelf, type Shelf, type Spool } from "../data/spools";
import "./delete-spool.css";

type Props = { spool: Spool; onDeleted: () => void; onCancel: () => void };

/**
 * Delete… in Finished with it. A spool with nothing recorded is deleted after a plain confirm; one
 * with prints or drying runs moves them, and its tags, to a replacement first (Figma 410:4147,
 * ADR 0021), so no print is ever removed.
 */
export function DeleteSpool({ spool, onDeleted, onCancel }: Props) {
  const [moving, setMoving] = useState<Moving | "unknown" | null>(null);
  useEffect(() => {
    let live = true;
    getMoving(spool.code).then(
      (found) => live && setMoving(found),
      () => live && setMoving("unknown"),
    );
    return () => {
      live = false;
    };
  }, [spool.code]);
  if (moving === null) return null;
  if (moving !== "unknown" && needsReplacement(moving))
    return <ReplaceAndDelete spool={spool} moving={moving} onDeleted={onDeleted} onCancel={onCancel} />;
  return <PlainDelete spool={spool} onDeleted={onDeleted} onCancel={onCancel} />;
}

function PlainDelete({ spool, onDeleted, onCancel }: Props) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const remove = async () => {
    setBusy(true);
    const deleted = await deleteSpool(spool.code);
    setBusy(false);
    if (!deleted.ok) return setError(deleted.error);
    onDeleted();
  };
  return (
    <ConfirmDialog
      title={`Delete spool ${nameOf(spool)}?`}
      confirm="Delete spool"
      busyConfirm="Deleting…"
      notice={error}
      busy={busy}
      onCancel={onCancel}
      onConfirm={remove}
    >
      It is removed for good. If it was used, mark it used up instead.
    </ConfirmDialog>
  );
}

/** Opens a native modal dialog while mounted, and gives focus back to its opener after. */
function useModal() {
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const opener = document.activeElement as HTMLElement | null;
    const node = dialog.current;
    if (node && !node.open) node.showModal?.();
    return () => {
      if (node?.open) node.close();
      opener?.focus();
    };
  }, []);
  return dialog;
}

/** Deletes `spool` into the replacement chosen, if one is. */
function useReplaceDelete(spool: Spool, onDeleted: () => void) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const remove = async (replacement: Replacement | null, takeUsage: boolean) => {
    if (!replacement) return setError("Choose the spool its prints and drying runs move to.");
    setBusy(true);
    const deleted = await deleteSpool(spool.code, { code: replacement.code, takeUsage });
    setBusy(false);
    if (!deleted.ok) return setError(deleted.error);
    onDeleted();
  };
  return { busy, error, remove };
}

function ReplaceAndDelete({ spool, moving, onDeleted, onCancel }: Props & { moving: Moving }) {
  const shelf = useRead<Shelf>(keys.shelf, getShelf).value;
  const usedUp = useRead<UsedUpSpool[]>(keys.usedUp, getUsedUp).value;
  const options = replacements(shelf, usedUp, spool.code);
  const [chosen, setChosen] = useState("");
  const [takeUsage, setTakeUsage] = useState(true);
  const { busy, error, remove } = useReplaceDelete(spool, onDeleted);
  const dialog = useModal();
  const titleId = useId();
  const pickerId = useId();
  const replacement = options.find((option) => option.code === chosen) ?? null;
  return (
    <dialog
      ref={dialog}
      aria-modal="true"
      aria-labelledby={titleId}
      className="dialog delete-spool"
      onCancel={(event) => {
        event.preventDefault();
        onCancel();
      }}
    >
      <div className="dialog-body">
        <h2 id={titleId}>Delete spool {nameOf(spool)}</h2>
        <p>
          Prints and drying are recorded for this spool, so it is deleted only by moving them to another spool. No print
          is removed.
        </p>
        <dl className="delete-spool-moves" aria-label="What moves">
          {movingRows(moving).map(([what, how]) => (
            <div key={what}>
              <dt>{what}</dt>
              <dd>{how}</dd>
            </div>
          ))}
        </dl>
        <label className="delete-spool-field" htmlFor={pickerId}>
          <span>Move them to</span>
          <select id={pickerId} value={chosen} onChange={(event) => setChosen(event.target.value)}>
            <option value="">Choose a spool</option>
            {options.map((option) => (
              <option key={option.code} value={option.code}>
                {option.text}
              </option>
            ))}
          </select>
        </label>
        {replacement && moving.grams > 0 ? (
          <TakeUsage replacement={replacement} moved={moving.grams} take={takeUsage} onTake={setTakeUsage} />
        ) : null}
        <p className="delete-spool-hint">
          Any spool you have can take them, in stock or used up, but not a removed one. Its history records what it took
          over.
        </p>
        {error ? <Banner>{error}</Banner> : null}
        <div className="actions">
          <Button type="button" variant="secondary" autoFocus onClick={onCancel}>
            Cancel
          </Button>
          <Button type="button" className="danger" disabled={busy} onClick={() => remove(replacement, takeUsage)}>
            {busy ? "Deleting…" : "Delete and move"}
          </Button>
        </div>
      </div>
    </dialog>
  );
}

/** Whether the grams the moved prints took come off the replacement too, and what it is left with. */
function TakeUsage({
  replacement,
  moved,
  take,
  onTake,
}: {
  replacement: Replacement;
  moved: number;
  take: boolean;
  onTake: (take: boolean) => void;
}) {
  const after = take
    ? `${replacement.code} would have ${grams(leftAfter(replacement, moved))} left.`
    : `${replacement.code} keeps ${grams(replacement.remaining)}.`;
  return (
    <div className="delete-spool-take">
      <label>
        <input type="checkbox" checked={take} onChange={(event) => onTake(event.target.checked)} />
        Take the {grams(moved)} off {replacement.code} too
      </label>
      <p>{after} Untick it when its weight already counts these prints, such as after weighing it.</p>
    </div>
  );
}
