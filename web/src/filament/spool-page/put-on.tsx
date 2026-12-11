import { type FormEvent, useState } from "react";
import { Banner } from "../../ui";
import { amount } from "../add-spool/form";
import { grams } from "../data/format";
import { addReusableSpool, getReusableSpools, putOnSpool, type ReusableSpool } from "../data/spool-changes";
import type { Spool } from "../data/spools";
import { useLoad } from "../data/use-catalogue";
import { SpoolDialog } from "./dialog";

const boughtAs = { spool: "bought as a spool", cardboard: "bought on cardboard", refill: "bought as a refill" };

/**
 * Put on a reusable spool, or Move to another spool (Figma 148:2241, phone sheet 150:2722). Only
 * the empty weight changes; the filament left stays the same.
 */
export function PutOn({
  spool,
  onChanged,
  onClose,
}: {
  spool: Spool;
  onChanged: (spool: Spool) => void;
  onClose: () => void;
}) {
  const { value: loaded, error: unread } = useLoad<ReusableSpool[]>("reusable spools", getReusableSpools);
  const [added, setAdded] = useState<ReusableSpool[]>([]);
  const current = spool.holder?.kind === "reusable" ? spool.holder.id : null;
  const [chosen, setChosen] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const types = [...(loaded ?? []), ...added];
  const pick = types.find((type) => type.id === (chosen ?? current)) ?? null;
  const moving = spool.holder !== null;
  const name = spool.colour?.name ?? "Unknown colour";
  const filament = spool.filament ? `${spool.filament.brand} ${spool.filament.name} · ` : "";
  const submit = async (event: FormEvent) => {
    event.preventDefault();
    if (!pick) return setError("Choose a reusable spool.");
    setBusy(true);
    const saved = await putOnSpool(spool.number, pick.id);
    setBusy(false);
    if (!saved.ok) return setError(saved.error);
    onChanged(saved.value);
    onClose();
  };
  return (
    <SpoolDialog
      title={moving ? `Move #${spool.number} to another spool` : `Put #${spool.number} on a reusable spool`}
      detail={`${filament}${name} · ${boughtAs[spool.bought_as]} · ${grams(spool.remaining_grams)} of filament`}
      className="put-on"
      onClose={onClose}
    >
      <form className="spool-form" onSubmit={submit} noValidate>
        <fieldset className="reusable-spools">
          <legend className="visually-hidden">Reusable spools</legend>
          {types.map((type) => (
            <label key={type.id} className="reusable-option">
              <input
                type="radio"
                name="reusable-spool"
                value={type.id}
                checked={pick?.id === type.id}
                onChange={() => setChosen(type.id)}
              />
              <span>
                <strong>{type.name}</strong>
                <small>{grams(type.empty_grams)} empty</small>
              </span>
            </label>
          ))}
          <AddType
            onAdded={(type) => {
              setAdded((list) => [...list, type]);
              setChosen(type.id);
            }}
          />
        </fieldset>
        {unread ? <Banner>The reusable spools could not be read. Reload the page to try again.</Banner> : null}
        {pick ? (
          <div className="spool-after">
            <h3>After this</h3>
            <p>
              Empty spool {grams(pick.empty_grams)} · filament left {grams(spool.remaining_grams)} · on the scale{" "}
              {grams(pick.empty_grams + spool.remaining_grams)}
            </p>
            <p className="spool-note">
              The filament left doesn’t change. Weighing uses the new empty weight, and the change goes into the spool’s
              history.
            </p>
          </div>
        ) : null}
        {error ? <Banner>{error}</Banner> : null}
        <div className="spool-actions">
          <button type="button" className="pill secondary" onClick={onClose}>
            Cancel
          </button>
          <button type="submit" className="pill primary" disabled={busy}>
            {busy ? "Saving…" : moving ? "Move" : "Put on spool"}
          </button>
        </div>
      </form>
    </SpoolDialog>
  );
}

/** + Add a reusable spool type: a name and an empty weight. */
export function AddType({
  onAdded,
  label = "+ Add a reusable spool type",
  className = "reusable-add",
}: {
  onAdded: (type: ReusableSpool) => void;
  label?: string;
  className?: string;
}) {
  const [open, setOpen] = useState(false);
  const [name, setName] = useState("");
  const [empty, setEmpty] = useState("");
  const [error, setError] = useState<string | null>(null);
  if (!open) {
    return (
      <button type="button" className={className} onClick={() => setOpen(true)}>
        {label}
      </button>
    );
  }
  const add = async () => {
    const weight = amount(empty, "g");
    if (!name.trim()) return setError("Name the reusable spool.");
    if (weight === null || Number.isNaN(weight)) return setError("Enter its empty weight in grams.");
    const saved = await addReusableSpool(name.trim(), weight);
    if (!saved.ok) return setError(saved.error);
    onAdded(saved.value);
    setOpen(false);
    setName("");
    setEmpty("");
    setError(null);
  };
  return (
    <div className="reusable-new">
      <label>
        <span>Name</span>
        <input value={name} onChange={(event) => setName(event.target.value)} />
      </label>
      <label>
        <span>Empty weight</span>
        <input inputMode="decimal" value={empty} onChange={(event) => setEmpty(event.target.value)} />
      </label>
      <button type="button" className="pill secondary" onClick={add}>
        Add
      </button>
      {error ? <Banner>{error}</Banner> : null}
    </div>
  );
}
