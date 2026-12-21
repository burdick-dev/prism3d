import { Banner } from "../../ui";
import { counted } from "../data/format";
import { MY_SPOOLS } from "../data/remembered-search";
import { ProductName, WithPrinters } from "../frame";
import { useFilamentCapabilities } from "../host";
import { Link } from "../link";
import { LabelLink } from "../receive/label-link";
import { Discard, type Order, OrderAside } from "./arrival";
import { TO_BE_CHOSEN } from "./purchase";

/** Where the spools go: a place's words, or null for spools on order. */
type Where = { place: string | null };

/** The spools each line adds, one row a name. */
function Counted({ counted }: { counted: string[] }) {
  return (
    <ul className="invoice-counted">
      {counted.map((line) => (
        <li key={line}>{line}</li>
      ))}
    </ul>
  );
}

type CheckProps = Order &
  Where & {
    labels: boolean;
    counted: string[];
    busy: boolean;
    onImport: () => void;
    onBack: () => void;
  };

/** What arrived says: its place and whether labels open; on order says it has no place yet. */
function Arrival({ place, labels }: Where & { labels: boolean }) {
  if (place === null) {
    return (
      <p className="invoice-note">
        No place. Excluded from stock, <WithPrinters>AMS matching, </WithPrinters>usage and drying until received.
      </p>
    );
  }
  return (
    <>
      <p>{place}</p>
      <p className="invoice-note">{labels ? "Labels open after import" : "No labels requested"}</p>
    </>
  );
}

/** Check and import (Figma 729:256, 729:258): what will be added, and where, before it is. */
export function CheckStep({ place, labels, counted: names, busy, onImport, onBack, ...order }: CheckProps) {
  return (
    <div className="invoice-columns">
      <section className="invoice-card" aria-labelledby="invoice-check">
        <h2 id="invoice-check">{place === null ? "On order" : "Arrived"}</h2>
        <Arrival place={place} labels={labels} />
        <Counted counted={names} />
        <div className="invoice-actions">
          <button type="button" className="pill primary" disabled={busy} onClick={onImport}>
            {place === null ? "Import on order" : "Import spools"}
          </button>
          <button type="button" className="link" disabled={busy} onClick={onBack}>
            Back
          </button>
          <Discard />
        </div>
      </section>
      <aside className="invoice-card" aria-label="Order details">
        <h2>Order details</h2>
        <p>{`${counted(order.spools, "spool", "spools")} from ${order.order.seller}`}</p>
        <p className="invoice-note">
          All included spools are saved together. Nothing is written if the import fails. The file is not kept.
        </p>
      </aside>
    </div>
  );
}

type FailedProps = { error: string; counted: string[]; onAgain: () => void };

/** Import was not saved (Figma 729:260): nothing was added, and the review is still there. */
export function Failed({ error, counted: names, onAgain }: FailedProps) {
  return (
    <div className="invoice-columns">
      <section className="invoice-card" aria-labelledby="invoice-failed">
        <h2 id="invoice-failed">No spools added</h2>
        <Banner>{error}</Banner>
        <p className="invoice-note">
          The purchase could not be stored. Check the review and try again. No partial stock was created.
        </p>
        <div className="invoice-actions">
          <button type="button" className="pill primary" onClick={onAgain}>
            Review again
          </button>
          <Discard label="Discard" />
        </div>
      </section>
      <aside className="invoice-card" aria-label="Selected lines">
        <h2>Selected lines</h2>
        <Counted counted={names} />
      </aside>
    </div>
  );
}

/**
 * The import was sent but no answer came, so it may have been stored. Importing again could add
 * every spool twice, so this offers the lists to check instead.
 */
export function Unknown() {
  return (
    <section className="invoice-card" aria-labelledby="invoice-unknown">
      <h2 id="invoice-unknown">The spools may have been added</h2>
      <p>
        <ProductName /> did not answer. Check My spools and On order before you import this invoice again.
      </p>
      <div className="invoice-actions">
        <Link className="pill primary" href={MY_SPOOLS}>
          View My spools
        </Link>
        <Link className="pill secondary" href={`${MY_SPOOLS}?ordered=true`}>
          View on order
        </Link>
      </div>
    </section>
  );
}

/** What was added: each spool's code and name in line order, and their place, or null on order. */
export type Added = { codes: string[]; names: string[]; labels: boolean; place: string | null };

/** Each new spool's label, to print. */
function Labels({ codes }: { codes: string[] }) {
  return (
    <ul className="receive-labels">
      {codes.map((code) => (
        <li key={code}>
          <LabelLink code={code} />
        </li>
      ))}
    </ul>
  );
}

/** Choose filament, for the first new spool whose filament is still to be chosen. */
function ChooseLink({ codes, names }: Added) {
  const code = codes[names.indexOf(TO_BE_CHOSEN)];
  if (code === undefined) return null;
  return (
    <Link className="pill secondary" href={`/filament/spools/${code}?choose`}>
      Choose filament
    </Link>
  );
}

const DISCARDED = "Only the purchase fields were saved. The invoice was discarded.";

/** Spools imported (Figma 729:263): what is now in stock and where, and the labels when asked for. */
function InStock({ added, place }: { added: Added; place: string }) {
  return (
    <section className="invoice-card" aria-labelledby="invoice-added">
      <h2 id="invoice-added">Added to My spools</h2>
      <p>{`${counted(added.codes.length, "roll", "rolls")} added · ${place}`}</p>
      <p className="invoice-note">{DISCARDED}</p>
      {added.labels ? <Labels codes={added.codes} /> : null}
      <div className="invoice-actions">
        <Link className="pill primary" href={MY_SPOOLS}>
          View My spools
        </Link>
        <ChooseLink {...added} />
      </div>
    </section>
  );
}

/** Added on order (Figma 729:275): waiting for delivery, out of stock until received. */
function Waiting({ added }: { added: Added }) {
  const note = useFilamentCapabilities().printers
    ? "No place, stock, drying, usage or AMS matching until receipt."
    : "No place, stock, drying or usage until receipt.";
  return (
    <section className="invoice-card" aria-labelledby="invoice-added">
      <h2 id="invoice-added">Waiting for delivery</h2>
      <p>{`${counted(added.codes.length, "roll", "rolls")} added`}</p>
      <p className="invoice-note">{note}</p>
      <p className="invoice-note">{DISCARDED}</p>
      <div className="invoice-actions">
        <Link className="pill primary" href={`${MY_SPOOLS}?ordered=true`}>
          View on order
        </Link>
      </div>
    </section>
  );
}

/** The import's outcome: in stock at the place, or on order. */
export function Done({ added, ...order }: Order & { added: Added }) {
  return (
    <div className="invoice-columns">
      {added.place === null ? <Waiting added={added} /> : <InStock added={added} place={added.place} />}
      <OrderAside {...order} title="Purchase" />
    </div>
  );
}
