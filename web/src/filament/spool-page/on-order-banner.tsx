import { weight } from "../data/format";
import { receiveHref } from "../data/on-order";
import { MY_SPOOLS } from "../data/remembered-search";
import type { Spool } from "../data/spools";
import { WithPrinters } from "../frame";
import { Link } from "../link";

/**
 * A spool on order's banner (Figma 729:279): it has no place, and nothing that needs it in hand
 * until it is received.
 */
export function OnOrderBanner({ spool }: { spool: Spool }) {
  if (!spool.on_order) return null;
  return (
    <section className="spool-used-up" aria-label="On order">
      <div className="spool-used-up-row">
        <div>
          <p className="spool-used-up-title">{`On order · ${weight(spool.starting_grams)} · No place assigned`}</p>
          <p className="spool-note">
            Unavailable for <WithPrinters>AMS matching, </WithPrinters>usage and drying until received.
          </p>
        </div>
        <div className="spool-used-up-actions">
          <Link className="pill primary" href={receiveHref([spool.code])}>
            Receive
          </Link>
          <Link className="pill secondary" href={`${MY_SPOOLS}?ordered=true`}>
            Back to on order
          </Link>
        </div>
      </div>
    </section>
  );
}
