import { useState } from "react";
import type { PlacementReview } from "../../placement-review";
import { Banner } from "../../ui";
import { FROM_PRINTERS, navigate } from "../data/location";
import { candidates, getUntaggedSpools, linkRfidTag, type RfidTag, type UntaggedSpool } from "../data/rfid-tags";
import { HOLDING } from "../data/spools";
import { useLoad } from "../data/use-catalog";
import { ListedCode } from "../listed-code";
import { SpoolDialog } from "../spool-page/dialog";
import "../spool-page/spool-changes.css";
import "../spool-page/rfid-choices.css";

type Asked = {
  /** The slot's catalog color, whose untagged spools come first. */
  colorId: string;
  /** The slot's tag, with the slot it is read in. */
  tag: RfidTag;
  placementReview: PlacementReview | null;
  /** "h3c A · Position 3". */
  where: string;
  placed?: string | undefined;
};

/**
 * Before adding the spool in a printer's slot (#12), whether to ask if it is one of your spools
 * without an RFID tag: a spool added by hand has none, so the slot's tag is linked to it instead of
 * adding it twice. It asks when you have any of the slot's catalog color (`colorId`, `null` when
 * there is nothing to ask), and the form is `ready` once your spools are read and any choice made.
 */
export function useWhichSpool(colorId: string | null) {
  const { value: spools, error } = useLoad<UntaggedSpool[]>("untagged spools", getUntaggedSpools);
  const [answered, setAnswered] = useState(false);
  const asking = !answered && spools !== null && colorId !== null && candidates(spools, colorId, false).length > 0;
  return {
    spools,
    asking,
    ready: spools !== null && !asking,
    unread: error !== null,
    answer: () => setAnswered(true),
  };
}

/** Which of your spools is this? (Figma 267:2683, phone sheet 271:2643). */
export function WhichSpool({
  colorId,
  tag,
  placementReview,
  where,
  placed,
  spools,
  onNew,
}: Asked & { spools: UntaggedSpool[]; onNew: () => void }) {
  const [all, setAll] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const pick = async (spool: UntaggedSpool) => {
    setBusy(true);
    const linked = await linkRfidTag(spool.code, tag, placementReview);
    setBusy(false);
    if (!linked.ok) return setError(linked.error);
    navigate(`/filament/spools/${spool.code}?${FROM_PRINTERS}`);
  };
  // Cancel leaves Add this spool for Printers, where it was opened.
  const cancel = () => window.location.assign("/");
  return (
    <SpoolDialog
      title="Which of your spools is this?"
      detail={`${where} reads an unlinked RFID tag. Picking a spool links the tag and places it here.`}
      className="rfid-dialog"
      onClose={cancel}
    >
      {placed ? <p>Picking a different spool moves {placed} to Holding.</p> : null}
      <ul className="rfid-choices">
        {candidates(spools, colorId, all).map((spool) => {
          return (
            <li key={spool.code}>
              <span>
                <strong>
                  {spool.name ?? "Unknown color"}
                  <ListedCode code={spool.code} />
                </strong>
                <small>
                  {spool.place ?? HOLDING} · about {Math.round(spool.remaining_grams)} g left
                </small>
              </span>
              <button
                type="button"
                className="text-link"
                disabled={busy}
                aria-label={`This one, spool ${spool.code}`}
                onClick={() => void pick(spool)}
              >
                This one
              </button>
            </li>
          );
        })}
        {all ? null : (
          <li>
            <button type="button" className="rfid-more" onClick={() => setAll(true)}>
              <strong>Show all untagged spools</strong>
              <small>When the slot's color was matched wrongly</small>
            </button>
          </li>
        )}
      </ul>
      <p className="rfid-note">Only spools without an RFID tag are listed, the slot's catalog color first.</p>
      {error ? <Banner>{error}</Banner> : null}
      <div className="spool-actions">
        <button type="button" className="pill secondary" onClick={cancel}>
          Cancel
        </button>
        <button type="button" className="pill primary" disabled={busy} onClick={onNew}>
          Add as a new spool
        </button>
      </div>
    </SpoolDialog>
  );
}
