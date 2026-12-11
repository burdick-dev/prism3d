import { day, money } from "../data/format";
import type { Spool } from "../data/spools";

/** Where the spool is kept now. */
export function WhereItIs({ spool }: { spool: Spool }) {
  return (
    <section className="spool-panel" aria-labelledby="where-title">
      <h2 id="where-title">Where it is</h2>
      <p className="spool-where">
        {spool.archived_at
          ? `Nowhere: ${spool.archive_reason ? "archived" : "used up"}`
          : (spool.place?.name ?? "No place yet")}
      </p>
    </section>
  );
}

const boughtAs = { spool: "Spool", cardboard: "Cardboard spool", refill: "Refill" };

type Row = [label: string, value: string | null];

/** What was paid and where, what that is worth now, and the lot. */
export function Details({ spool, onEdit }: { spool: Spool; onEdit: () => void }) {
  const purchase: Row[] = [
    ["Bought", spool.bought_on ? day(spool.bought_on) : null],
    ["Bought as", boughtAs[spool.bought_as]],
    ["Seller", spool.seller],
    ...prices(spool),
  ];
  const lot: Row[] = [["Lot", spool.lot]];
  return (
    <section className="spool-panel" aria-labelledby="details-title">
      <header>
        <h2 id="details-title">Details</h2>
        <button type="button" className="text-link" onClick={onEdit}>
          Edit
        </button>
      </header>
      <Rows rows={purchase} />
      {spool.lot ? <Rows rows={lot} /> : null}
      {spool.notes ? (
        <div className="spool-notes">
          <h3>Notes</h3>
          <p>{spool.notes}</p>
        </div>
      ) : null}
    </section>
  );
}

function Rows({ rows }: { rows: Row[] }) {
  return (
    <dl className="spool-rows">
      {rows
        .filter((row): row is [string, string] => row[1] !== null)
        .map(([label, value]) => (
          <div key={label}>
            <dt>{label}</dt>
            <dd>{value}</dd>
          </div>
        ))}
    </dl>
  );
}

/** The price, the cost per kilogram, and the value of what is left. */
function prices(spool: Spool): Row[] {
  if (spool.price === null || spool.currency === null) return [];
  const price = Number(spool.price);
  const currency = spool.currency;
  const rows: Row[] = [["Price", money(price, currency)]];
  if (spool.starting_grams > 0) {
    rows.push(["Cost per kg", money((price * 1000) / spool.starting_grams, currency)]);
    rows.push(["Value left", money((price * spool.remaining_grams) / spool.starting_grams, currency)]);
  }
  return rows;
}
