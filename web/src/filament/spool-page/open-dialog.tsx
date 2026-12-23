import { placementReviewOf } from "../../placement-review";
import type { DryingRun } from "../data/drying";
import { navigate } from "../data/location";
import { mySpoolsAddress } from "../data/remembered-search";
import { linkRfidTag, tagOfSlot } from "../data/rfid-tags";
import type { Spool } from "../data/spools";
import { EditDrying } from "../drying/edit-drying";
import { RecordDrying } from "../drying/record-drying";
import { EditDetails } from "./edit-details";
import { EditSpool } from "./edit-spool";
import { LinkRfidTag } from "./link-rfid-tag";
import { Move, type useMoves } from "./move";
import { PutOn } from "./put-on";
import { AddTag } from "./tags";

/** A spool page dialog by name, or the drying run Edit drying is open on. */
export type Open = "edit" | "details" | "holder" | "move" | "tag" | "rfid" | "drying" | DryingRun | null;

/** The dialog the spool page has open, if any. `subtitle` is Edit spool's line under its title. */
export function OpenDialog({
  open,
  spool,
  subtitle,
  onChanged,
  onMoved,
  onDried,
  onClose,
}: {
  open: Open;
  spool: Spool;
  subtitle: string;
  onChanged: (spool: Spool) => void;
  onMoved: ReturnType<typeof useMoves>["moved"];
  /** Reads the spool again after a drying run is saved. */
  onDried: () => Promise<void>;
  onClose: () => void;
}) {
  if (open !== null && typeof open === "object") return <EditDrying run={open} onSaved={onDried} onClose={onClose} />;
  switch (open) {
    case "edit":
      return (
        <EditSpool
          spool={spool}
          subtitle={subtitle}
          onChanged={onChanged}
          onDeleted={() => navigate(mySpoolsAddress())}
          onClose={onClose}
        />
      );
    case "details":
      return <EditDetails spool={spool} onChanged={onChanged} onClose={onClose} />;
    case "holder":
      return <PutOn spool={spool} onChanged={onChanged} onClose={onClose} />;
    case "move":
      return <Move spool={spool} onMoved={onMoved} onClose={onClose} />;
    case "tag":
      return <AddTag spool={spool} onChanged={onChanged} onClose={onClose} />;
    case "rfid":
      return (
        <LinkRfidTag
          onLink={async (slot) => {
            const linked = await linkRfidTag(spool.code, tagOfSlot(slot), placementReviewOf(slot.placement_review));
            if (!linked.ok) return linked.error;
            onChanged(linked.value);
            onClose();
            return null;
          }}
          onClose={onClose}
        />
      );
    case "drying":
      return (
        <RecordDrying
          dryer={spool.place?.kind === "dryer" ? spool.place.code : null}
          spools={[spool]}
          onSaved={onDried}
          onClose={onClose}
        />
      );
    default:
      return null;
  }
}
