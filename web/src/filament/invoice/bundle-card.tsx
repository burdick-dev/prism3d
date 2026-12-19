import { type FormEvent, useEffect, useRef, useState } from "react";
import { counted } from "../data/format";
import { type InvoiceColor, type InvoiceLine, money } from "../data/invoice";
import { Swatch } from "../swatch";
import { MAX_BUNDLE, shared } from "./bundle";
import { twoDigits } from "./line-card";

type Props = {
  at: number;
  line: InvoiceLine;
  currency: string | null;
  /** Spools in each bundle, or null until the person enters it. */
  count: number | null;
  onCount: (count: number) => void;
};

/**
 * A bundle whose colors the receipt doesn't name (Figma 785:6581, 785:6582): one row per spool, each
 * with its color chosen from the bundle's brand and material, or left to be chosen. Its count comes
 * from the name, and when the name gives none the review asks for it.
 */
export function BundleCard({ at, line, currency, count, onCount }: Props) {
  const label = twoDigits(at);
  return (
    <article className="invoice-line invoice-bundle" data-kind="bundle" aria-label={`Line ${label}`}>
      <p className="invoice-eyebrow">
        {label} / Bundle · Qty {line.quantity}
      </p>
      <strong className="invoice-bundle-name">{line.name}</strong>
      <p className="invoice-bundle-total">
        <span>{count === null ? "How many spools?" : counted(line.quantity * count, "spool", "spools")}</span>
        <span>{money(line.total, currency)} total</span>
      </p>
      <p className="invoice-note">{explain(line, count)}</p>
      {count === null ? (
        <CountField count={null} onCount={onCount} />
      ) : (
        <Counted line={line} currency={currency} spools={line.quantity * count} count={count} onCount={onCount} />
      )}
    </article>
  );
}

function explain(line: InvoiceLine, count: number | null): string {
  if (count === null)
    return "No count was printed on the receipt. Enter the number in this pack before choosing colors.";
  const named = count === line.pack ? `The name suggests ${counted(count, "spool", "spools")}. ` : "";
  return `${named}The total is shared evenly, free spools included.`;
}

type CountedProps = Omit<Props, "at" | "count"> & { spools: number; count: number };

function Counted({ line, currency, spools, count, onCount }: CountedProps) {
  const candidates = line.match.kind === "bundle" ? line.match.candidates : [];
  return (
    <>
      <dl className="invoice-fields">
        <div>
          <dt>Price per spool</dt>
          <dd>{money(shared(line.total, spools), currency)}</dd>
        </div>
      </dl>
      <CountField count={count} onCount={onCount} />
      <Spools spools={spools} candidates={candidates} />
    </>
  );
}

const asks = {
  enter: { className: "pill primary", text: "Enter count" },
  change: { className: "pill secondary", text: "Change count" },
};

function CountField({ count, onCount }: { count: number | null; onCount: (count: number) => void }) {
  const [editing, setEditing] = useState(false);
  const ask = asks[count === null ? "enter" : "change"];
  if (editing) return <CountForm count={count} onCount={onCount} onClose={() => setEditing(false)} />;
  return (
    <button type="button" className={`${ask.className} invoice-count-button`} onClick={() => setEditing(true)}>
      {ask.text}
    </button>
  );
}

type CountFormProps = { count: number | null; onCount: (count: number) => void; onClose: () => void };

function CountForm({ count, onCount, onClose }: CountFormProps) {
  const [value, setValue] = useState(count === null ? "" : String(count));
  const field = useRef<HTMLInputElement>(null);
  useEffect(() => field.current?.focus(), []);

  function save(event: FormEvent) {
    event.preventDefault();
    // The field allows only a whole number from 1 to MAX_BUNDLE, so the form sends no other.
    onCount(Number(value));
    onClose();
  }

  return (
    <form className="invoice-count-form" onSubmit={save}>
      <label>
        Spools per bundle
        <input
          ref={field}
          type="number"
          min={1}
          max={MAX_BUNDLE}
          step={1}
          required
          value={value}
          onChange={(event) => setValue(event.target.value)}
        />
      </label>
      <button type="submit" className="pill primary">
        Save count
      </button>
      <button type="button" className="pill secondary" onClick={onClose}>
        Cancel
      </button>
    </form>
  );
}

function Spools({ spools, candidates }: { spools: number; candidates: InvoiceColor[] }) {
  const [chosen, setChosen] = useState<string[]>([]);
  const choose = (spot: number, id: string) => setChosen((was) => Object.assign([...was], { [spot]: id }));
  return (
    <>
      <ol className="invoice-bundle-spools">
        {Array.from({ length: spools }, (_, spot) => (
          <SpoolRow
            // A row is the spool in that place; its color is the person's choice for that place.
            key={spot}
            spot={spot}
            candidates={candidates}
            chosen={chosen[spot] ?? ""}
            onChoose={(id) => choose(spot, id)}
          />
        ))}
      </ol>
      <p className="invoice-note">
        Leave a color unchosen to match it later on the spool page. AMS skips it until then.
      </p>
    </>
  );
}

type RowProps = { spot: number; candidates: InvoiceColor[]; chosen: string; onChoose: (id: string) => void };

function SpoolRow({ spot, candidates, chosen, onChoose }: RowProps) {
  const color = candidates.find((candidate) => candidate.id === chosen);
  return (
    <li className="invoice-bundle-spool">
      <span className="invoice-bundle-spot">{spot + 1}</span>
      <Swatch hex={color?.hex ?? null} size={24} />
      <select aria-label={`Spool ${spot + 1} color`} value={chosen} onChange={(event) => onChoose(event.target.value)}>
        <option value="">To be chosen</option>
        {candidates.map((candidate) => (
          <option key={candidate.id} value={candidate.id}>
            {candidate.color ?? candidate.filament}
          </option>
        ))}
      </select>
    </li>
  );
}
