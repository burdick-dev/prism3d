import { useState } from "react";
import { counted } from "../data/format";
import { dayOf, type InvoiceLine, type InvoiceReview, money } from "../data/invoice";
import { mySpoolsAddress } from "../data/remembered-search";
import { Link } from "../link";
import { type Counts, countOf, isBundle, spoolsToAdd, uncounted } from "./bundle";
import { BundleCard } from "./bundle-card";
import { Columns } from "./intake";
import { LineCard } from "./line-card";

const readers: Record<InvoiceReview["vendor"], string> = {
  bambu_lab: "Bambu Lab parser · No AI",
  prusa: "Prusa parser · No AI",
};

/**
 * 02 Review (Figma 729:235–729:239): what the file would add, line by line, with the order's
 * details and the spools and money it comes to. A repeat of an order already added is said once.
 * A bundle's count, once entered or changed, counts in the summary.
 */
export function Review({ name, review, onAgain }: { name: string; review: InvoiceReview; onAgain: () => void }) {
  const [counts, setCounts] = useState<Counts>({});
  const card = (line: InvoiceLine, at: number) => {
    const currency = review.order.currency;
    if (!isBundle(line)) return <LineCard key={at} at={at} line={line} currency={currency} />;
    const onCount = (count: number) => setCounts((was) => ({ ...was, [at]: count }));
    return (
      <BundleCard
        key={at}
        at={at}
        line={line}
        currency={currency}
        count={countOf(counts, at, line)}
        onCount={onCount}
      />
    );
  };
  return (
    <>
      {review.repeat ? <Repeat added={review.repeat.added_on} /> : null}
      <Columns
        main={
          <section className="invoice-lines" aria-labelledby="invoice-lines">
            <h2 id="invoice-lines" className="invoice-eyebrow">
              {readers[review.vendor]} · {name}
            </h2>
            {/* The lines never change while shown, so their place identifies them. */}
            {review.lines.map(card)}
          </section>
        }
        context={
          <>
            <OrderDetails order={review.order} />
            <Summary review={review} counts={counts} onAgain={onAgain} />
          </>
        }
      />
    </>
  );
}

function Repeat({ added }: { added: string }) {
  return (
    <section className="invoice-repeat" role="note" aria-label="Already imported">
      <strong>This order was imported on {dayOf(added)}.</strong>
      <span>Same seller and order number. Nothing was skipped. Check the lines before importing again.</span>
    </section>
  );
}

function OrderDetails({ order }: { order: InvoiceReview["order"] }) {
  const fields: [string, string | null][] = [
    ["Purchased from", order.seller],
    ["Order number", order.order_number],
    ["Bought on", order.bought_on ? dayOf(order.bought_on) : null],
    ["Currency", order.currency],
  ];
  return (
    <section className="invoice-card" aria-labelledby="invoice-order">
      <h2 id="invoice-order">Order details</h2>
      <dl className="invoice-fields">
        {fields.map(([term, value]) => (
          <div key={term}>
            <dt>{term}</dt>
            <dd>{value ?? "—"}</dd>
          </div>
        ))}
      </dl>
    </section>
  );
}

type SummaryProps = { review: InvoiceReview; counts: Counts; onAgain: () => void };

function Summary({ review, counts, onAgain }: SummaryProps) {
  return (
    <section className="invoice-card" aria-labelledby="invoice-summary">
      <h2 id="invoice-summary">Import summary</h2>
      <dl className="invoice-fields">
        <div>
          <dt>Spools to add</dt>
          <dd>{counted(spoolsToAdd(review, counts), "spool", "spools")}</dd>
        </div>
        <div>
          <dt>Net merchandise</dt>
          <dd>{money(review.total, review.order.currency)}</dd>
        </div>
      </dl>
      <p className="invoice-note">Promotions included. No tax or shipping.</p>
      {uncounted(review, counts).map((at) => (
        // Two bundles can share a name; the line's place tells them apart.
        <p key={at}>{review.lines[at].name} isn’t counted until you enter the quantity.</p>
      ))}
      <p className="invoice-note">You can import unmatched rolls and choose the filament later.</p>
      <div className="invoice-actions">
        <button type="button" className="pill secondary" onClick={onAgain}>
          Choose another file
        </button>
        <Link className="pill secondary" href={mySpoolsAddress()}>
          Cancel
        </Link>
      </div>
    </section>
  );
}
