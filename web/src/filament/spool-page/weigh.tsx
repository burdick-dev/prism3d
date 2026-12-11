import { type FormEvent, useState } from "react";
import { Banner } from "../../ui";
import { amount } from "../add-spool/form";
import { grams } from "../data/format";
import { type Weighing, weighSpool } from "../data/spool-changes";
import type { Spool } from "../data/spools";

/** The scale field's id, so Update weight in the header can bring it into view. */
export const SCALE_FIELD = "spool-scale-reading";

/** The holder as the Weight card reads it: "Its own spool · 145 g empty". */
export function holderText(spool: Spool): string {
  const holder = spool.holder;
  if (!holder) return "None yet: bought as a refill";
  const name = holder.kind === "own" ? "Its own spool" : holder.name;
  return `${name} · ${grams(holder.empty_grams)} empty`;
}

/** What the filament sits on, with Move to another spool (Figma 146:2243). Not on a phone. */
export function HolderRow({ spool, onMove }: { spool: Spool; onMove?: () => void }) {
  return (
    <div className="spool-holder">
      <div>
        <h3>Holder</h3>
        <p className="spool-holder-value">{holderText(spool)}</p>
        {spool.holder ? null : (
          <p className="spool-note">
            Weigh the filament on its own until it goes on a spool. Put it on a reusable spool before loading it into a
            printer.
          </p>
        )}
      </div>
      {spool.holder && onMove ? (
        <button type="button" className="pill secondary" onClick={onMove}>
          Move to another spool
        </button>
      ) : null}
    </div>
  );
}

/** What the two fields send, or the words to show. Only one of the two may be filled. */
export function weighingOf(
  scale: string,
  left: string,
): { ok: true; weighing: Weighing } | { ok: false; error: string } {
  const reading = amount(scale, "g");
  const remaining = amount(left, "g");
  if (reading !== null && remaining !== null) {
    return { ok: false, error: "Give the scale reading or what is left, not both." };
  }
  if (reading === null && remaining === null) return { ok: false, error: "Enter a scale reading or what is left." };
  const value = reading ?? remaining ?? Number.NaN;
  if (Number.isNaN(value)) return { ok: false, error: "Enter the weight in grams, such as 785." };
  return { ok: true, weighing: reading !== null ? { scale_grams: value } : { remaining_grams: value } };
}

/** Update weight: a scale reading, or what is left (Figma 143:2210; a phone has the reading only). */
export function WeighRow({
  spool,
  narrow,
  onChanged,
}: {
  spool: Spool;
  narrow: boolean;
  onChanged: (spool: Spool) => void;
}) {
  const [scale, setScale] = useState("");
  const [left, setLeft] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const submit = async (event: FormEvent) => {
    event.preventDefault();
    const checked = weighingOf(scale, narrow ? "" : left);
    if (!checked.ok) return setError(checked.error);
    setBusy(true);
    const saved = await weighSpool(spool.number, checked.weighing);
    setBusy(false);
    if (!saved.ok) return setError(saved.error);
    setError(null);
    setScale("");
    setLeft("");
    onChanged(saved.value);
  };
  const scaleLabel = spool.holder ? "Scale reading, with the spool" : "Scale reading, filament only";
  const holderGrams = spool.holder?.empty_grams ?? 0;
  return (
    <form className="spool-weigh" aria-label="Update weight" onSubmit={submit} noValidate>
      <div className="spool-weigh-fields">
        <label>
          <span>{scaleLabel}</span>
          <input
            id={SCALE_FIELD}
            inputMode="decimal"
            placeholder={grams(spool.remaining_grams + holderGrams)}
            value={scale}
            onChange={(event) => setScale(event.target.value)}
          />
        </label>
        {narrow ? null : (
          <label>
            <span>Or set what is left</span>
            <input
              inputMode="decimal"
              placeholder={grams(spool.remaining_grams)}
              value={left}
              onChange={(event) => setLeft(event.target.value)}
            />
          </label>
        )}
        <button type="submit" className="pill secondary" disabled={busy}>
          {busy ? "Saving…" : "Save"}
        </button>
      </div>
      {error ? <Banner>{error}</Banner> : null}
    </form>
  );
}
