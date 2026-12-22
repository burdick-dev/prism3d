import { useArrivalFocus } from "../data/location";
import { catalogAddress, mySpoolsAddress } from "../data/remembered-search";
import { useFilamentCapabilities } from "../host";
import { ADD_FROM_INVOICE } from "../invoice/add-from-invoice";
import { Link } from "../link";
import "../invoice/invoice.css";

/**
 * Add a spool (#361, Figma 729:200): from an invoice, its spools added now or when they arrive,
 * or one color chosen from the catalog.
 */
export function ChooseStart() {
  const heading = useArrivalFocus<HTMLHeadingElement>();
  const { invoiceAi } = useFilamentCapabilities();
  const documents = invoiceAi ? "PDF, receipt image or order email" : "PDF or order email";
  return (
    <div className="add-from-invoice">
      <header className="filament-header">
        <h1 ref={heading} tabIndex={-1}>
          Add a spool
        </h1>
      </header>
      <div className="invoice-columns">
        <section className="invoice-card" aria-labelledby="add-start">
          <h2 id="add-start">How would you like to start?</h2>
          <ul className="invoice-options">
            <li>
              <Link
                className="invoice-option"
                href={ADD_FROM_INVOICE}
                data-accepts={invoiceAi ? "images" : "documents"}
              >
                <span className="invoice-identity">
                  <strong>
                    Add from invoice <span aria-hidden="true">›</span>
                  </strong>
                  <span>{documents} · Review every line</span>
                </span>
              </Link>
            </li>
            <li>
              <Link className="invoice-option" href={catalogAddress()}>
                <span className="invoice-identity">
                  <strong>
                    Choose from catalog <span aria-hidden="true">↗</span>
                  </strong>
                  <span>Find the filament and color, then add its spools.</span>
                </span>
              </Link>
            </li>
          </ul>
          <div className="invoice-actions">
            <Link className="link" href={mySpoolsAddress()}>
              Back to My spools
            </Link>
          </div>
        </section>
        <aside className="invoice-card" aria-label="Add now or when it arrives">
          <h2>Add now or when it arrives</h2>
          <p>Import a purchase when you order or after delivery. You decide whether it counts as stock.</p>
        </aside>
      </div>
    </div>
  );
}
