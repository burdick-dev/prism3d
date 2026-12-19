import { counted } from "../data/format";
import { dayOf, type InvoiceReview, money } from "../data/invoice";
import { mySpoolsAddress } from "../data/remembered-search";
import { Link } from "../link";

/** What the import adds and from which order, beside each of its steps (Figma 729:250–729:275). */
export type Order = { order: InvoiceReview["order"]; spools: number; total: number };

/** The order's spools, money and details, under `title`. */
export function OrderAside({ order, spools, total, title }: Order & { title: string }) {
  const fields: [string, string | null][] = [
    ["Spools to add", counted(spools, "spool", "spools")],
    ["Net merchandise", money(total, order.currency)],
    ["Purchased from", order.seller],
    ["Order number", order.order_number],
    ["Bought on", order.bought_on && dayOf(order.bought_on)],
    ["Currency", order.currency],
  ];
  return (
    <aside className="invoice-card" aria-label={title}>
      <h2>{title}</h2>
      <dl className="invoice-fields">
        {fields.map(([term, value]) => (
          <div key={term}>
            <dt>{term}</dt>
            <dd>{value ?? "—"}</dd>
          </div>
        ))}
      </dl>
    </aside>
  );
}

/** Back to My spools, leaving the purchase unstored. */
export function Discard({ label = "Cancel" }: { label?: string }) {
  return (
    <Link className="link" href={mySpoolsAddress()}>
      {label}
    </Link>
  );
}

type ArrivalProps = Order & { onArrived: () => void; onOrdered: () => void; onBack: () => void };

/** Have the spools arrived? (Figma 729:250): what is true today decides whether they get a place. */
export function ArrivalStep({ onArrived, onOrdered, onBack, ...order }: ArrivalProps) {
  return (
    <div className="invoice-columns">
      <section className="invoice-card" aria-labelledby="invoice-arrival">
        <h2 id="invoice-arrival">Choose what is true today</h2>
        <ul className="invoice-options">
          <li>
            <button type="button" className="invoice-option" onClick={onArrived}>
              <span className="invoice-identity">
                <strong>Arrived</strong>
                <span>Choose a place. Labels are optional.</span>
              </span>
            </button>
          </li>
          <li>
            <button type="button" className="invoice-option" onClick={onOrdered}>
              <span className="invoice-identity">
                <strong>On order</strong>
                <span>No place or stock until you receive them.</span>
              </span>
            </button>
          </li>
        </ul>
        <div className="invoice-actions">
          <button type="button" className="link" onClick={onBack}>
            Back to review
          </button>
        </div>
      </section>
      <OrderAside {...order} title="Purchase" />
    </div>
  );
}

type LabelsProps = Order & { place: string; onLabels: (labels: boolean) => void; onChange: () => void };

/** Print labels? (Figma 729:254): whether to open the labels once the spools are added. */
export function LabelsStep({ place, onLabels, onChange, ...order }: LabelsProps) {
  return (
    <div className="invoice-columns">
      <section className="invoice-card" aria-labelledby="invoice-labels">
        <h2 id="invoice-labels">Labels are optional</h2>
        <p>{place}</p>
        <p className="invoice-note">
          Choose whether to open the labels after import. You can print later from a spool.
        </p>
        <div className="invoice-actions">
          <button type="button" className="pill secondary" onClick={() => onLabels(false)}>
            Without labels
          </button>
          <button type="button" className="pill secondary" onClick={() => onLabels(true)}>
            With labels
          </button>
        </div>
        <div className="invoice-actions">
          <button type="button" className="link" onClick={onChange}>
            Change place
          </button>
          <Discard />
        </div>
      </section>
      <OrderAside {...order} title="Purchase details" />
    </div>
  );
}
