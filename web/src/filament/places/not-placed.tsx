import { useState } from "react";
import { Banner } from "../../ui";
import { counted } from "../data/format";
import { type Chip, notPlacedDetail } from "../data/places";
import { returnSpool } from "../data/spool-changes";
import { HOLDING } from "../data/spools";
import { StockChange } from "../frame";
import { Head } from "./place-card";
import { SpoolChip } from "./place-grid";

/**
 * A spool in no place, with where it was taken out of; one with a home says where that is and can
 * go back (Figma 230:2545).
 */
function NotPlacedSpool({ chip, onReturned }: { chip: Chip; onReturned: () => void }) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const back = async () => {
    setBusy(true);
    const returned = await returnSpool(chip.code);
    setBusy(false);
    if (!returned.ok) return setError(returned.error);
    onReturned();
  };
  return (
    <>
      <SpoolChip chip={chip} detail={notPlacedDetail(chip)} />
      {chip.home ? (
        <p className="place-return">
          <span>Its home is {chip.home}.</span>
          <StockChange>
            <button
              type="button"
              className="text-link"
              aria-label={`Return spool ${chip.code} to ${chip.home}`}
              disabled={busy}
              onClick={back}
            >
              Return
            </button>
          </StockChange>
        </p>
      ) : null}
      {error ? <Banner>{error}</Banner> : null}
    </>
  );
}

/** Spools in no place (Figma 230:2545); Return puts one back on its home's spot. */
export function NotPlacedCard({ spools, onReturned }: { spools: Chip[]; onReturned: () => void }) {
  return (
    <section className="place-card" aria-label={HOLDING}>
      <Head name={HOLDING} summary={spools.length ? counted(spools.length, "spool", "spools") : "No spools"} />
      <p className="place-note">New, imported, unloaded and displaced spools wait here until you give them a place.</p>
      {spools.map((chip) => (
        <NotPlacedSpool key={chip.id} chip={chip} onReturned={onReturned} />
      ))}
    </section>
  );
}
