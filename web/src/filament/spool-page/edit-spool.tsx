import { type FormEvent, useState } from "react";
import { Banner } from "../../ui";
import { amount, CURRENCY } from "../add-spool/form";
import { editSpool, type SpoolEdit } from "../data/spool-changes";
import type { Spool } from "../data/spools";
import { SpoolDialog } from "./dialog";
import { FinishedWithIt } from "./finished";

const boughtAs = { spool: "Spool", cardboard: "Cardboard spool", refill: "Refill" };

type Form = {
  starting: string;
  empty: string;
  bought: string;
  seller: string;
  orderNumber: string;
  price: string;
  lot: string;
  notes: string;
};

/** A spool on the spool it came on, whose empty weight Edit sets or corrects. */
const onOwnSpool = (spool: Spool) => spool.holder?.kind === "own" || (!spool.holder && spool.bought_as !== "refill");

const formOf = (spool: Spool): Form => ({
  starting: String(spool.starting_grams),
  empty: spool.holder?.kind === "own" ? String(spool.holder.empty_grams) : "",
  bought: spool.bought_on ?? "",
  seller: spool.seller ?? "",
  orderNumber: spool.order_number ?? "",
  price: spool.price ?? "",
  lot: spool.lot ?? "",
  notes: spool.notes ?? "",
});

const filled = (text: string) => text.trim() || null;

/** What to send, or the words to show. A spool not on its own spool has no empty weight here. */
export function editOf(form: Form, spool: Spool): { ok: true; edit: SpoolEdit } | { ok: false; error: string } {
  const starting = amount(form.starting, "g");
  if (starting === null || Number.isNaN(starting)) return { ok: false, error: "Enter the starting weight in grams." };
  const empty = onOwnSpool(spool) ? amount(form.empty, "g") : null;
  if (Number.isNaN(empty)) return { ok: false, error: "Enter the empty spool's weight in grams." };
  const price = amount(form.price, "$");
  if (Number.isNaN(price)) return { ok: false, error: "Enter the price as a number, such as 24.99." };
  return {
    ok: true,
    edit: {
      starting_weight_grams: starting,
      ...(empty !== null ? { empty_spool_weight_grams: empty } : {}),
      bought_on: filled(form.bought),
      seller: filled(form.seller),
      order_number: filled(form.orderNumber),
      price,
      currency: price === null ? null : (spool.currency ?? CURRENCY),
      lot: filled(form.lot),
      notes: filled(form.notes),
    },
  };
}

/** Edit spool (Figma 159:2652). How it was bought is shown, never changed. */
export function EditSpool({
  spool,
  subtitle,
  onChanged,
  onDeleted,
  onClose,
}: {
  spool: Spool;
  subtitle: string;
  onChanged: (spool: Spool) => void;
  onDeleted: () => void;
  onClose: () => void;
}) {
  const [form, setForm] = useState(() => formOf(spool));
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const set = (key: keyof Form) => (event: { target: { value: string } }) =>
    setForm((current) => ({ ...current, [key]: event.target.value }));
  const submit = async (event: FormEvent) => {
    event.preventDefault();
    const checked = editOf(form, spool);
    if (!checked.ok) return setError(checked.error);
    setBusy(true);
    const saved = await editSpool(spool.code, checked.edit);
    setBusy(false);
    if (!saved.ok) return setError(saved.error);
    onChanged(saved.value);
    onClose();
  };
  const field = (key: keyof Form, label: string, type = "text") => (
    <label>
      <span>{label}</span>
      <input type={type} inputMode={type === "text" ? undefined : "decimal"} value={form[key]} onChange={set(key)} />
    </label>
  );
  const ownSpool = onOwnSpool(spool);
  if (!spool.bought_as) return null;
  return (
    <SpoolDialog
      title={`Edit purchase · ${spool.color?.name ?? "Unknown color"}`}
      detail={subtitle}
      className="edit-spool"
      onClose={onClose}
    >
      <form className="spool-form" onSubmit={submit} noValidate>
        <p className="spool-bought-as">
          Purchased as <span className="chip on">{boughtAs[spool.bought_as]}</span>
        </p>
        <div className="spool-form-row">
          {field("starting", "Starting weight")}
          {ownSpool ? field("empty", "Empty spool") : null}
        </div>
        <div className="spool-form-row">
          {field("seller", "Purchased from")}
          {field("orderNumber", "Purchase order number")}
        </div>
        <div className="spool-form-row">
          {field("price", "Price")}
          {field("bought", "Purchased on", "date")}
        </div>
        {field("lot", "Lot")}
        {field("notes", "Notes")}
        <p className="spool-note">Weight, place, print settings and tags are changed on the spool page.</p>
        {error ? <Banner>{error}</Banner> : null}
        <div className="spool-actions">
          <button type="button" className="pill secondary" onClick={onClose}>
            Cancel
          </button>
          <button type="submit" className="pill primary" disabled={busy}>
            {busy ? "Saving…" : "Save"}
          </button>
        </div>
      </form>
      <FinishedWithIt spool={spool} onChanged={onChanged} onDeleted={onDeleted} onClose={onClose} />
    </SpoolDialog>
  );
}
