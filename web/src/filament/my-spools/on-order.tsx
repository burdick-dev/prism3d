import { useState } from "react";
import { Banner } from "../../ui";
import { counted } from "../data/format";
import { type OnOrderSpool, orderedName, orderLine, receiveHref } from "../data/on-order";
import { listFiltered, type SpoolFilters } from "../data/spool-filters";
import { unreadSpools } from "../data/use-spools";
import { StockChange, WithPrinters } from "../frame";
import { Link } from "../link";
import { Swatch } from "../swatch";
import "./on-order.css";

type Props = { spools: OnOrderSpool[] | null; error: string | null; filters: SpoolFilters };

/**
 * Spools bought but not yet received, the oldest order first, that the search, material and brand
 * let through (Figma 729:277). Receive one, or select several from an order to receive together.
 */
export function OnOrder({ spools: all, error, filters }: Props) {
  const banner = error ? <Banner>{unreadSpools}</Banner> : null;
  if (all) return <Ordered all={all} spools={listFiltered(all, filters)} banner={banner} />;
  return (
    banner ?? (
      <p className="quiet" aria-live="polite">
        Loading…
      </p>
    )
  );
}

function Ordered({ all, spools, banner }: { all: OnOrderSpool[]; spools: OnOrderSpool[]; banner: React.ReactNode }) {
  const [selected, setSelected] = useState<string[] | null>(null);
  const toggle = (code: string) =>
    setSelected((now) => (now?.includes(code) ? now.filter((one) => one !== code) : [...(now ?? []), code]));
  return (
    <>
      {banner}
      <section className="on-order" aria-labelledby="on-order-title">
        <header>
          <h2 id="on-order-title">On order</h2>
          <p>
            Awaiting delivery <strong>{all.length}</strong>
          </p>
        </header>
        <Empty all={all} spools={spools} />
        <ul>
          {spools.map((spool) => (
            <OrderedRow key={spool.id} spool={spool} selected={selected} onToggle={toggle} />
          ))}
        </ul>
        <StockChange>
          <Selecting spools={spools} selected={selected} onSelect={setSelected} />
        </StockChange>
        <p className="on-order-note">
          Not in stock: no place is assigned. Spools on order are not <WithPrinters>matched to an AMS, </WithPrinters>
          used or dried until you receive them.
        </p>
      </section>
    </>
  );
}

function Empty({ all, spools }: { all: OnOrderSpool[]; spools: OnOrderSpool[] }) {
  if (all.length === 0) return <p className="quiet">No spool is on order.</p>;
  return spools.length === 0 ? <p className="quiet">No spool matches. Try another search.</p> : null;
}

/** One spool on order: its name opens its page; Receive receives it alone, unless several are being selected. */
function OrderedRow({
  spool,
  selected,
  onToggle,
}: {
  spool: OnOrderSpool;
  selected: string[] | null;
  onToggle: (code: string) => void;
}) {
  const name = orderedName(spool);
  return (
    <li>
      {selected ? (
        <input
          type="checkbox"
          aria-label={`Select ${spool.code}, ${name}`}
          checked={selected.includes(spool.code)}
          onChange={() => onToggle(spool.code)}
        />
      ) : null}
      <Swatch hex={spool.color?.hex ?? null} hexes={spool.color?.hexes} size={36} />
      <div className="spool-name">
        <p className="spool-title">
          <Link href={`/filament/spools/${spool.code}`}>{name}</Link>
        </p>
        <p>{[spool.code, orderLine(spool), "Awaiting delivery"].filter(Boolean).join(" · ")}</p>
      </div>
      {selected ? null : (
        <StockChange>
          <Link className="pill secondary" href={receiveHref([spool.code])} aria-label={`Receive ${spool.code}`}>
            Receive
          </Link>
        </StockChange>
      )}
    </li>
  );
}

/** Select spools to receive, then Receive them together; Cancel goes back to one at a time. */
function Selecting({
  spools,
  selected,
  onSelect,
}: {
  spools: OnOrderSpool[];
  selected: string[] | null;
  onSelect: (selected: string[] | null) => void;
}) {
  if (!selected) {
    if (spools.length < 2) return null;
    return (
      <div className="on-order-actions">
        <button type="button" className="pill primary" onClick={() => onSelect([])}>
          Select spools to receive
        </button>
      </div>
    );
  }
  return (
    <div className="on-order-actions">
      {selected.length ? (
        <Link className="pill primary" href={receiveHref(selected)}>
          {`Receive ${counted(selected.length, "spool", "spools")}`}
        </Link>
      ) : (
        <span className="quiet">Select the spools that arrived.</span>
      )}
      <button type="button" className="pill secondary" onClick={() => onSelect(null)}>
        Cancel
      </button>
    </div>
  );
}
