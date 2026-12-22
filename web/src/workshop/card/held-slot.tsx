import { materialName } from "../../material";
import { filamentTitle } from "../data/filament";
import { useHolderChanges } from "../data/holder-changes";
import type { Slot } from "../data/printers";
import { slotAnswer, type TaggedSpool, useSlotSpool } from "../data/slot-spool";
import { SlotWithDetails } from "./filament-details";
import { CardSection } from "./section";

export function manualHolder(slot: Slot) {
  return Boolean(slot.external && slot.unreported && slot.holder && !slot.loaded && !slot.tag);
}

const defaultHolder: Slot = {
  index: 1,
  external: true,
  holder: "external",
  unreported: true,
  loaded: false,
  material: null,
  color: null,
};

/** Inventory provides a weight, not a sensor reading or an RFID tag. */
function heldAs(holder: Slot, spool: TaggedSpool | null): Slot {
  return {
    ...defaultHolder,
    index: holder.index,
    holder: holder.holder,
    loaded: !!spool,
    material: spool?.material ?? null,
    color: spool?.hex ?? null,
    filament: spool
      ? { color_name: spool.color_name, name: null, id: null, nozzle_min: null, nozzle_max: null, k: null }
      : undefined,
  };
}

type Props = { printerId: string; slot?: Slot | undefined; standalone?: boolean };

/** With no slot report at all, only Places can confirm that a holder exists (ADR 0019). */
export function HeldSlot({ slot, printerId, standalone }: Props) {
  useHolderChanges();
  const holder = slot ?? defaultHolder;
  const lookup = useSlotSpool(holder, printerId);
  if (!slot && !lookup.query.data?.place) return null;
  const tile = <HeldTile holder={holder} printerId={printerId} lookup={lookup} />;
  if (!standalone) return <div className="manual-holder">{tile}</div>;
  return (
    <CardSection title="Filament">
      <section className="slots manual-holder" aria-label="External">
        {tile}
      </section>
    </CardSection>
  );
}

function HeldTile({
  holder,
  printerId,
  lookup,
}: {
  holder: Slot;
  printerId: string;
  lookup: ReturnType<typeof useSlotSpool>;
}) {
  const answer = slotAnswer(lookup);
  const {
    query: { isError: failed },
    reload,
  } = lookup;
  const spool = answer.spool.state === "found" ? answer.spool.spool : null;
  if (answer.spool.state === "not-installed") {
    return (
      <p className="holder-status" role="status" aria-label="Filament not installed">
        Filament is not installed.
      </p>
    );
  }
  if (!answer.place || (failed && !spool)) {
    return <UnreadHolder index={holder.index} checking={answer.spool.state === "reading"} reload={reload} />;
  }
  const shown = heldAs(holder, spool);
  return (
    <>
      <SlotWithDetails slot={shown} printerId={printerId} onAssigned={reload}>
        <HolderContent shown={shown} spool={spool} />
      </SlotWithDetails>
      <p className="holder-status">
        {failed ? (
          <>
            Spool may be out of date. <Retry reload={reload} />
          </>
        ) : (
          `${spool ? "From your inventory." : "Assign a spool in Filament → Places."} This printer does not report its filament.`
        )}
      </p>
    </>
  );
}

function UnreadHolder({ index, checking, reload }: { index: number; checking: boolean; reload: () => void }) {
  return (
    <>
      <p className="slot">
        <span>Ext {index}</span>
        <strong>{checking ? "Checking…" : "Spool unavailable"}</strong>
      </p>
      <p className="holder-status">{checking ? "Reading your inventory." : <Retry reload={reload} />}</p>
    </>
  );
}

function HolderContent({ shown, spool }: { shown: Slot; spool: TaggedSpool | null }) {
  const material = shown.material ? materialName(shown.material) : null;
  const title = filamentTitle(shown);
  return (
    <>
      <span>
        {shown.color && <i style={{ background: shown.color }} aria-hidden="true" />}
        Ext {shown.index}
      </span>
      <strong title={title}>{title}</strong>
      {spool && (
        <small className="held-spool">
          {[spool.color_name && material, `${Math.round(spool.remaining_weight_grams)} g`, spool.code]
            .filter(Boolean)
            .join(" · ")}
        </small>
      )}
    </>
  );
}

function Retry({ reload }: { reload: () => void }) {
  return (
    <button type="button" className="text-link" onClick={reload}>
      Try again
    </button>
  );
}
