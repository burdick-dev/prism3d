import { useState } from "react";
import { changed, type Target } from "../data/assignment";
import type { Chip, PlaceCard } from "../data/places";
import { listedText } from "../data/spool-names";
import { StockChange } from "../frame";
import { SpoolDialog } from "../spool-page/dialog";
import { Confirm } from "./assign-spool";
import { SpoolChip } from "./place-grid";

/** A re-added printer gets a new ID. Only a person can say which holder now has the spool. */
export function FormerHolder({ place, holders }: { place: PlaceCard; holders: PlaceCard[] }) {
  const [spool, select] = useState<Chip | null>(null);
  return (
    <>
      {place.spools.map((chip) => (
        <div className="place-chips" key={chip.id}>
          <SpoolChip chip={chip} />
          {holders.length ? (
            <StockChange>
              <button
                type="button"
                className="text-link"
                aria-label={`Move to printer… ${chip.code}`}
                onClick={() => select(chip)}
              >
                Move to printer…
              </button>
            </StockChange>
          ) : null}
        </div>
      ))}
      <p className="place-note">
        This holder is no longer connected. Spools stay here until you move them, even if another printer has the same
        name.
      </p>
      <StockChange>
        {spool ? <PickHolder place={place} holders={holders} spool={spool} close={() => select(null)} /> : null}
      </StockChange>
    </>
  );
}

function PickHolder({
  place,
  holders,
  spool,
  close,
}: {
  place: PlaceCard;
  holders: PlaceCard[];
  spool: Chip;
  close: () => void;
}) {
  const [target, choose] = useState<Target | null>(null);
  if (target) {
    return (
      <Confirm
        target={target}
        chosen={{ chip: spool, from: `${place.name} (former holder)`, fromPlace: place.code }}
        stale={changed(target, holders) || !place.spools.some((chip) => chip.id === spool.id)}
        back={() => choose(null)}
        close={close}
      />
    );
  }
  return (
    <SpoolDialog
      title={`Move ${listedText(spool.color?.name, spool.code)} to a printer`}
      detail="Choose the holder the spool is on now. Only printers whose holders you set by hand are listed. Nothing is sent to the printer."
      onClose={close}
    >
      <div className="place-chips assign-results">
        {holders.map((holder) => (
          <button
            type="button"
            className="place-chip"
            key={holder.code}
            onClick={() => choose({ place: holder, position: null })}
          >
            <span>
              <strong>{holder.name}</strong>
              <small>
                {holder.code} · {holder.printer?.offline ? "Offline · " : ""}
                {holder.spools.map((s) => listedText(s.color?.name, s.code)).join(", ") || "No spool assigned"}
              </small>
            </span>
          </button>
        ))}
        {!holders.length ? <p className="place-note">No manual holders available.</p> : null}
      </div>
      <div className="spool-actions">
        <button type="button" className="pill secondary" onClick={close}>
          Cancel
        </button>
      </div>
    </SpoolDialog>
  );
}
