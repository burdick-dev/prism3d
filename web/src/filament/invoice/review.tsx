import { useState } from "react";
import { counted } from "../data/format";
import { dayOf, type InvoiceLine, type InvoiceReview, money } from "../data/invoice";
import { mySpoolsAddress } from "../data/remembered-search";
import { useFilamentCapabilities } from "../host";
import { Link } from "../link";
import { BundleCard } from "./bundle-card";
import { type Edit, type Edits, editedLines, isBundle, type Screen, spoolsOf, totalOf, withCount } from "./edits";
import { ARRIVAL_TITLE, Importing } from "./importing";
import { Columns } from "./intake";
import { LineCard } from "./line-card";
import { type ScreenContext, ScreenView, titles } from "./review-screens";

const readers: Record<NonNullable<InvoiceReview["vendor"]>, string> = {
  bambu_lab: "Bambu Lab parser",
  prusa: "Prusa parser",
};

/** Who read the file: a vendor's parser, or the person's model. */
function readerOf(vendor: InvoiceReview["vendor"], invoiceAi: boolean) {
  if (!vendor) return "Read with AI";
  return invoiceAi ? `${readers[vendor]} · No AI` : readers[vendor];
}

type Props = {
  name: string;
  review: InvoiceReview;
  /** Said above the review, such as that the backup model read the file. */
  note?: string | null;
  onAgain: () => void;
  /** Names the page for a screen the review opens, or back to the review with null. */
  onTitle: (title: string | null) => void;
};

/**
 * 02 Review (Figma 729:235–729:249 and the bundle review): what the file would add, line by line,
 * with the order's details and the spools and money it comes to. A line's match, counts and kind,
 * and each bundle spool's color, are changed on a screen of their own. A repeat of an order already
 * added is said once. Choose arrival goes on to import the spools; nothing is stored until then.
 */
export function Review({ name, review, note = null, onAgain, onTitle }: Props) {
  const [edits, setEdits] = useState<Edits>({});
  const [screen, setScreen] = useState<Screen | null>(null);
  // The bundle shown open; it stays open while its screens come and go.
  const [open, setOpen] = useState(() => review.lines.findIndex(isBundle));
  const [importing, setImporting] = useState(false);
  const lines = editedLines(review, edits);
  const go = (next: Screen | null) => {
    setScreen(next);
    onTitle(next && titles[next.kind]);
  };
  const save = (at: number, edit: (was: Edit | undefined) => Edit) => {
    setEdits((was) => ({ ...was, [at]: edit(was[at]) }));
    go(null);
  };
  const context: ScreenContext = {
    review,
    lines,
    edits,
    change: (at, edit) => save(at, (was) => ({ ...was, ...edit })),
    count: (at, pack) => save(at, (was) => withCount(was, pack, lines[at]?.quantity ?? 0)),
    close: () => go(null),
  };
  const back = () => {
    setImporting(false);
    onTitle(null);
  };
  if (importing) return <Importing {...{ review, lines, edits, onTitle }} onBack={back} />;
  if (screen) return <ScreenView screen={screen} context={context} />;
  return (
    <Lines
      {...{ name, review, note, lines, edits, open, onAgain }}
      onOpen={setOpen}
      onScreen={go}
      onImport={() => {
        setImporting(true);
        onTitle(ARRIVAL_TITLE);
      }}
    />
  );
}

type LinesProps = {
  name: string;
  review: InvoiceReview;
  note: string | null;
  lines: InvoiceLine[];
  edits: Edits;
  open: number;
  onAgain: () => void;
  onOpen: (at: number) => void;
  onScreen: (screen: Screen) => void;
  onImport: () => void;
};

function Lines({ name, review, note, lines, edits, open, onAgain, onOpen, onScreen, onImport }: LinesProps) {
  const reader = readerOf(review.vendor, useFilamentCapabilities().invoiceAi);
  const currency = review.order.currency;
  const card = (line: InvoiceLine, at: number) =>
    isBundle(line) ? (
      <BundleCard
        key={at}
        {...{ at, line, currency, onScreen }}
        edit={edits[at]}
        open={open === at}
        onOpen={() => onOpen(at)}
      />
    ) : (
      <LineCard key={at} at={at} line={line} currency={currency} onScreen={onScreen} />
    );
  return (
    <>
      {note ? <p className="invoice-read-note">{note}</p> : null}
      {review.repeat ? <Repeat added={review.repeat.added_on} /> : null}
      <Columns
        main={
          <section className="invoice-lines" aria-labelledby="invoice-lines">
            <h2 id="invoice-lines" className="invoice-eyebrow">
              {reader} · {name}
            </h2>
            {/* The file's lines never change while shown, so their place identifies them. */}
            {lines.map(card)}
          </section>
        }
        context={
          <>
            <OrderDetails order={review.order} />
            <Summary lines={lines} currency={currency} onAgain={onAgain} onImport={onImport} />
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

type SummaryProps = { lines: InvoiceLine[]; currency: string | null; onAgain: () => void; onImport: () => void };

function Summary({ lines, currency, onAgain, onImport }: SummaryProps) {
  const uncounted = lines.flatMap((line, at) =>
    isBundle(line) && line.pack === null ? [{ at, name: line.name }] : [],
  );
  return (
    <section className="invoice-card" aria-labelledby="invoice-summary">
      <h2 id="invoice-summary">Import summary</h2>
      <dl className="invoice-fields">
        <div>
          <dt>Spools to add</dt>
          <dd>{counted(spoolsOf(lines), "spool", "spools")}</dd>
        </div>
        <div>
          <dt>Net merchandise</dt>
          <dd>{money(totalOf(lines), currency)}</dd>
        </div>
      </dl>
      <p className="invoice-note">Promotions included. No tax or shipping.</p>
      {uncounted.map(({ at, name }) => (
        // Two bundles can share a name; the line's place tells them apart.
        <p key={at}>{name} isn’t counted until you enter the quantity.</p>
      ))}
      <p className="invoice-note">You can import unmatched rolls and choose the filament later.</p>
      <div className="invoice-actions">
        <button type="button" className="pill primary" disabled={spoolsOf(lines) === 0} onClick={onImport}>
          Choose arrival
        </button>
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
