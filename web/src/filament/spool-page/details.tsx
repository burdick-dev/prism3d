import { useAccess } from "../../access";
import { Banner } from "../../ui";
import { shortDay } from "../data/drying";
import { day, money, weight } from "../data/format";
import { whereLines } from "../data/places";
import type { Spool } from "../data/spools";
import { StockChange } from "../frame";
import { useFilamentCapabilities } from "../host";

/**
 * Where the spool is, and the way back to its storage (Figma 143:2311, 150:2532, 154:2601). The
 * page owns Return, so Move waits while a Return is on its way.
 */
export function WhereItIs({
  spool,
  returning,
  error,
  onMove,
  onReturn,
}: {
  spool: Spool;
  returning: boolean;
  error: string | null;
  onMove: () => void;
  onReturn: () => void;
}) {
  const where = whereLines(spool, useFilamentCapabilities().printers);
  return (
    <section className="spool-panel" aria-labelledby="where-title">
      <h2 id="where-title">Where it is</h2>
      <p className="spool-where">{where.line}</p>
      {where.explain ? <p className="spool-note">{where.explain}</p> : null}
      {error ? <Banner>{error}</Banner> : null}
      {spool.archived_at ? null : (
        <StockChange>
          <div className="spool-where-actions">
            <button type="button" className="pill secondary" disabled={returning} onClick={onMove}>
              Move
            </button>
            {where.home ? (
              <button type="button" className="pill secondary" disabled={returning} onClick={onReturn}>
                Return to its home
              </button>
            ) : null}
          </div>
        </StockChange>
      )}
    </section>
  );
}

const boughtAs = { spool: "Spool", cardboard: "Cardboard spool", refill: "Refill" };

type Row = [label: string, value: string | null];

/** What was paid, when, where and for how much filament; the lot, and when it was last dried. */
export function Details({ spool, onEdit }: { spool: Spool; onEdit: () => void }) {
  if (useAccess().role === "guest" || !spool.bought_as) return null;
  const purchase: Row[] = [
    ["Price", price(spool)],
    ["Purchased on", spool.bought_on ? day(spool.bought_on) : null],
    ["Purchased from", spool.seller],
    ["Purchase order number", spool.order_number],
    ["Amount purchased", spool.starting_grams > 0 ? weight(spool.starting_grams) : null],
    ["Cost per kg", costPerKg(spool)],
    ["Purchased as", boughtAs[spool.bought_as]],
  ];
  const dried = spool.drying[0]?.started_at;
  const use: Row[] = [
    ["Lot", spool.lot],
    ["Last dried", dried ? `${shortDay(dried)}, ${new Date(dried).getFullYear()}` : null],
  ];
  return (
    <section className="spool-panel" aria-labelledby="details-title">
      <header>
        <h2 id="details-title">Purchase details</h2>
        <button type="button" className="text-link" onClick={onEdit}>
          Edit
        </button>
      </header>
      <Rows rows={purchase} />
      {use.some(([, value]) => value !== null) ? <Rows rows={use} /> : null}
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
function price(spool: Spool): string | null {
  if (spool.price === null || spool.currency === null) return null;
  return money(Number(spool.price), spool.currency);
}

function costPerKg(spool: Spool): string | null {
  if (spool.price === null || spool.currency === null || spool.starting_grams <= 0) return null;
  return money((Number(spool.price) * 1000) / spool.starting_grams, spool.currency);
}
