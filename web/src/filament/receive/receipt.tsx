import { Banner } from "../../ui";
import { counted, day } from "../data/format";
import type { OnOrderSpool } from "../data/on-order";
import { MY_SPOOLS } from "../data/remembered-search";
import { WithPrinters } from "../frame";
import { Link } from "../link";
import { LabelLink } from "./label-link";

/** "P7Q3", or "3 spools". */
export const spoolsWord = (spools: OnOrderSpool[]) =>
  spools.length === 1 && spools[0] ? spools[0].code : counted(spools.length, "spool", "spools");

/** Where the spools were bought, as the order's first spool records it (Figma 729:283). */
export function Purchase({ spool, title }: { spool: OnOrderSpool; title: string }) {
  const fields: [string, string | null][] = [
    ["Purchased from", spool.seller],
    ["Order number", spool.order_number],
    ["Bought on", spool.bought_on && day(spool.bought_on)],
    ["Currency", spool.currency],
  ];
  return (
    <aside className="invoice-card" aria-label={title}>
      <h2>{title}</h2>
      <dl className="invoice-fields">
        {fields
          .filter((field): field is [string, string] => Boolean(field[1]))
          .map(([name, value]) => (
            <div key={name}>
              <dt>{name}</dt>
              <dd>{value}</dd>
            </div>
          ))}
      </dl>
    </aside>
  );
}

/**
 * Confirm receipt (Figma 729:283): the place chosen, and Receive without labels or with them. A
 * spool whose filament is still to be chosen joins stock, but AMS matching skips it until it is.
 */
export function Confirm({
  spools,
  place,
  busy,
  error,
  onReceive,
  onChange,
  back,
}: {
  spools: OnOrderSpool[];
  place: string;
  busy: boolean;
  error: string | null;
  onReceive: (labels: boolean) => void;
  onChange: () => void;
  back: () => void;
}) {
  const unknown = spools.some((spool) => spool.to_choose);
  return (
    <div className="invoice-columns">
      <section className="invoice-card" aria-labelledby="receive-confirm">
        <h2 id="receive-confirm">{`Receive ${spoolsWord(spools)}`}</h2>
        <p>{place}</p>
        <p className="invoice-note">
          {`Confirming moves ${spools.length === 1 ? "this roll" : "these rolls"} into stock.`}
          <WithPrinters>{unknown ? " If its filament is unknown, AMS still skips it." : null}</WithPrinters>
        </p>
        {error ? <Banner>{error}</Banner> : null}
        <div className="invoice-actions">
          <button type="button" className="pill secondary" disabled={busy} onClick={() => onReceive(false)}>
            Without labels
          </button>
          <button type="button" className="pill secondary" disabled={busy} onClick={() => onReceive(true)}>
            With labels
          </button>
        </div>
        <div className="invoice-actions">
          <button type="button" className="text-link" disabled={busy} onClick={onChange}>
            Change place
          </button>
          <button type="button" className="text-link" disabled={busy} onClick={back}>
            Cancel
          </button>
        </div>
      </section>
      {spools[0] ? <Purchase spool={spools[0]} title="Purchase details" /> : null}
    </div>
  );
}

/** "Only P7Q3 was received. 1 other roll on this order stays out of stock until you receive it." */
function waitingNote(word: string, received: number, waiting: number): string {
  const only = `Only ${word} ${received === 1 ? "was" : "were"} received.`;
  if (waiting === 1) return `${only} 1 other roll on this order stays out of stock until you receive it.`;
  return `${only} ${waiting} other rolls on this order stay out of stock until you receive them.`;
}

/** Each received spool's label, to print. */
function Labels({ spools }: { spools: OnOrderSpool[] }) {
  return (
    <ul className="receive-labels">
      {spools.map((spool) => (
        <li key={spool.code}>
          <LabelLink code={spool.code} />
        </li>
      ))}
    </ul>
  );
}

/** Choose filament, for a single spool received whose filament is still to be chosen. */
function ChooseLink({ spools }: { spools: OnOrderSpool[] }) {
  const [spool] = spools;
  if (spools.length !== 1 || !spool?.to_choose) return null;
  return (
    <Link className="pill secondary" href={`/filament/spools/${spool.code}?choose`}>
      Choose filament
    </Link>
  );
}

/**
 * Spool received (Figma 729:285): what is now in stock and where, the rest of the order still on
 * order, the labels when they were asked for, and Choose filament for a single spool to be chosen.
 */
export function Received({
  spools,
  place,
  waiting,
  labels,
}: {
  spools: OnOrderSpool[];
  place: string;
  waiting: number;
  labels: boolean;
}) {
  const word = spoolsWord(spools);
  return (
    <div className="invoice-columns">
      <section className="invoice-card" aria-labelledby="receive-done">
        <h2 id="receive-done">{`${word} ${spools.length === 1 ? "is" : "are"} now in stock`}</h2>
        <p>{place}</p>
        {waiting > 0 ? <p className="invoice-note">{waitingNote(word, spools.length, waiting)}</p> : null}
        {labels ? <Labels spools={spools} /> : null}
        <div className="invoice-actions">
          <Link className="pill primary" href={MY_SPOOLS}>
            View My spools
          </Link>
          <ChooseLink spools={spools} />
        </div>
      </section>
      {spools[0] ? <Purchase spool={spools[0]} title="Purchase" /> : null}
    </div>
  );
}
