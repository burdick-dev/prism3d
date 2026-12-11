import { useState } from "react";
import { Banner } from "../../ui";
import { day, money } from "../data/format";
import { returnSpool, whereLines } from "../data/places";
import type { Spool } from "../data/spools";

/** Where the spool is, and the way back to its storage (Figma 143:2311, 150:2532, 154:2601). */
export function WhereItIs({
  spool,
  onMove,
  onChanged,
}: {
  spool: Spool;
  onMove: () => void;
  onChanged: (spool: Spool) => void;
}) {
  const where = whereLines(spool);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const goHome = async () => {
    setBusy(true);
    const back = await returnSpool(spool.number);
    setBusy(false);
    if (!back.ok) return setError(back.error);
    setError(null);
    onChanged(back.value);
  };
  return (
    <section className="spool-panel" aria-labelledby="where-title">
      <h2 id="where-title">Where it is</h2>
      <p className="spool-where">{where.line}</p>
      {where.explain ? <p className="spool-note">{where.explain}</p> : null}
      {error ? <Banner>{error}</Banner> : null}
      {spool.archived_at ? null : (
        <div className="spool-where-actions">
          <button type="button" className="pill secondary" onClick={onMove}>
            Move
          </button>
          {where.home ? (
            <button type="button" className="pill secondary" disabled={busy} onClick={goHome}>
              Return to {where.home}
            </button>
          ) : null}
        </div>
      )}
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
