import { useState } from "react";
import { counted } from "../data/format";
import { type InvoiceLine, money } from "../data/invoice";
import { spoolsOf, totalOf } from "./edits";
import { Columns } from "./intake";
import { identity, twoDigits } from "./line-card";
import type { LineScreenProps } from "./line-screens";
import { shared } from "./money";
import { countFrom, MAX_SPOOLS, Stepper, spoolsUpTo } from "./stepper";

type Draft = { pack: number; quantity: number };

const TOO_MANY = `Enter whole numbers from 1, for at most ${MAX_SPOOLS.toLocaleString("en")} spools.`;

/** The counts typed so far, or null while either is not a count or they make too many spools. */
function draftOf(pack: string, quantity: string): Draft | null {
  const counts = { pack: countFrom(pack) ?? 0, quantity: countFrom(quantity) ?? 0 };
  return spoolsUpTo(counts.pack, counts.quantity) ? counts : null;
}

/** The review's spools with the line's draft in place of its spools. */
const spoolsWith = (lines: InvoiceLine[], line: InvoiceLine, draft: Draft | null) =>
  spoolsOf(lines) - (line.spools ?? 0) + (draft ? draft.pack * draft.quantity : 0);

/** "USD 72.00 net ÷ 4 = USD 18.00 each", or the gift it is. */
function eachText(line: InvoiceLine, spools: number, currency: string | null): string {
  if (line.gift) return `${counted(spools, "spool", "spools")} · Gift`;
  return `${money(line.total, currency)} net ÷ ${spools} = ${money(shared(line.total, spools), currency)} each`;
}

function Worked({ line, draft, currency }: { line: InvoiceLine; draft: Draft | null; currency: string | null }) {
  if (!draft) return <p>{TOO_MANY}</p>;
  const spools = draft.pack * draft.quantity;
  return (
    <>
      {draft.pack > 1 ? <p>{`${draft.pack} × ${draft.quantity} = ${counted(spools, "spool", "spools")}`}</p> : null}
      <p>{eachText(line, spools, currency)}</p>
    </>
  );
}

type QuantitiesProps = LineScreenProps & { lines: InvoiceLine[] };

/**
 * Check quantities (Figma 729:246): a line's pack size and quantity, the spools they make and what
 * each costs. The line's total does not change. A multipack shows its pack size; single rolls only
 * their quantity.
 */
export function CheckQuantities({ at, line, original, lines, currency, onApply, onClose }: QuantitiesProps) {
  const multipack = (original.pack ?? 1) > 1;
  const [pack, setPack] = useState(String(line.pack ?? 1));
  const [quantity, setQuantity] = useState(String(line.quantity));
  const draft = draftOf(pack, quantity);
  return (
    <Columns
      main={
        <section className="invoice-card" aria-labelledby="invoice-quantities">
          <h2 id="invoice-quantities">{`${multipack ? "Multipack" : "Single rolls"} · Line ${twoDigits(at)}`}</h2>
          <p>{identity(line)}</p>
          {multipack ? <Stepper label="Pack size" value={pack} onChange={setPack} /> : null}
          <Stepper label="Quantity" value={quantity} onChange={setQuantity} />
          <Worked line={line} draft={draft} currency={currency} />
        </section>
      }
      context={
        <Totals
          spools={spoolsWith(lines, line, draft)}
          total={money(totalOf(lines), currency)}
          onDone={draft && (() => onApply(draft))}
          onClose={onClose}
        />
      }
    />
  );
}

type TotalsProps = { spools: number; total: string; onDone: (() => void) | null; onClose: () => void };

function Totals({ spools, total, onDone, onClose }: TotalsProps) {
  return (
    <section className="invoice-card" aria-labelledby="invoice-totals">
      <h2 id="invoice-totals">Calculated totals</h2>
      <dl className="invoice-fields">
        <div>
          <dt>Spools to add</dt>
          <dd>{counted(spools, "spool", "spools")}</dd>
        </div>
        <div>
          <dt>Net merchandise</dt>
          <dd>{total}</dd>
        </div>
      </dl>
      <p className="invoice-note">Promotions included. No tax or shipping.</p>
      <p className="invoice-note">Changes apply to this review, not to saved stock.</p>
      <div className="invoice-actions">
        <button type="button" className="pill primary" disabled={!onDone} onClick={onDone ?? undefined}>
          Done
        </button>
        <button type="button" className="link" onClick={onClose}>
          Cancel
        </button>
      </div>
    </section>
  );
}

type CountProps = LineScreenProps & { onCount: (pack: number | null) => void };

const packsText = (line: InvoiceLine) => (line.quantity === 1 ? "One pack" : `${line.quantity} packs`);

/** A count entered for a bundle whose receipt gave none can be cleared again. */
const clearable = (line: InvoiceLine, original: InvoiceLine) => original.pack === null && line.pack !== null;

/** The count typed; "too many" when the line would add more than `MAX_SPOOLS`; null when it is no count. */
function typedCount(value: string, line: InvoiceLine): number | "too many" | null {
  const count = countFrom(value);
  if (count === null) return null;
  return spoolsUpTo(count, line.quantity) === null ? "too many" : count;
}

/** Save, when the typed count can be saved, and Clear, when there is an entered count to clear. */
function countChoices(typed: ReturnType<typeof typedCount>, clear: boolean, onCount: CountProps["onCount"]) {
  return {
    onSave: typeof typed === "number" ? () => onCount(typed) : null,
    onClear: clear ? () => onCount(null) : null,
  };
}

const currentCount = (line: InvoiceLine) =>
  line.pack === null ? "How many spools?" : counted(line.pack, "spool", "spools");

/**
 * How many spools? (Figma 785:6583, 785:6584): a bundle's spools, from its name or entered. Fewer
 * spools remove rows from the end; a count the receipt did not give can be cleared again.
 */
export function HowManySpools({ line, original, currency, onCount, onClose }: CountProps) {
  const [value, setValue] = useState(String(line.pack ?? ""));
  const typed = typedCount(value, line);
  return (
    <Columns
      main={
        <section className="invoice-card" aria-labelledby="invoice-count">
          <p className="invoice-eyebrow">Quantity / {packsText(line)}</p>
          <h2 id="invoice-count">{line.name}</h2>
          <dl className="invoice-fields">
            <div>
              <dt>Current count</dt>
              <dd>{currentCount(line)}</dd>
            </div>
          </dl>
          <p>Enter the number of rolls in the pack. Reducing the count removes rows from the end.</p>
          <Stepper label="Spools" value={value} onChange={setValue} />
          {typed === "too many" ? <p>{TOO_MANY}</p> : null}
          <CountActions {...countChoices(typed, clearable(line, original), onCount)} onClose={onClose} />
        </section>
      }
      context={
        <section className="invoice-card" aria-labelledby="invoice-each">
          <h2 id="invoice-each">Price per spool</h2>
          <p>
            {`${money(line.total, currency)} ÷ the number of spools. Every roll shares the discount. `}
            {`Only a line priced at ${money(0, currency)} is a gift.`}
          </p>
        </section>
      }
    />
  );
}

type CountActionsProps = { onSave: (() => void) | null; onClear: (() => void) | null; onClose: () => void };

function CountActions({ onSave, onClear, onClose }: CountActionsProps) {
  return (
    <div className="invoice-actions">
      <button type="button" className="pill primary" disabled={!onSave} onClick={onSave ?? undefined}>
        Save count
      </button>
      {onClear ? (
        <button type="button" className="link" onClick={onClear}>
          Clear count
        </button>
      ) : null}
      <button type="button" className="link" onClick={onClose}>
        Cancel
      </button>
    </div>
  );
}
