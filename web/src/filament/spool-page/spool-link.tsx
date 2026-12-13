import { colorText, type Suggestion } from "../data/linking";
import type { Spool } from "../data/spools";
import { LinkDialog } from "./link-dialog";
import { NowInCatalog } from "./now-in-catalog";

/** A custom spool's Edit details, and Link to the catalog once the catalog has it (Figma 298:2970). */
export function CustomLinks({
  spool,
  suggestion,
  onDetails,
  onLink,
}: {
  spool: Spool;
  suggestion: Suggestion | null;
  onDetails: () => void;
  onLink: () => void;
}) {
  if (!spool.custom) return null;
  return (
    <p className="spool-meta-link">
      <button type="button" className="text-link" onClick={onDetails}>
        Edit details
      </button>
      {suggestion ? (
        <>
          {" · "}
          <button type="button" className="text-link" onClick={onLink}>
            Link to the catalog
          </button>
        </>
      ) : null}
    </p>
  );
}

/**
 * A custom spool the catalog now has (Figma 298:3353): what the catalog calls it, and Link to the
 * catalog while `linking`.
 */
export function SpoolLink({
  suggestion,
  linking,
  onReview,
  onLinked,
  onClose,
}: {
  suggestion: Suggestion | null;
  linking: boolean;
  onReview: () => void;
  onLinked: (spool: Spool) => void;
  onClose: () => void;
}) {
  if (!suggestion) return null;
  return (
    <>
      <NowInCatalog
        title={`Now in the catalog: ${colorText(suggestion)}`}
        detail="Linking shows each value that differs, so you choose which to keep."
        onReview={onReview}
      />
      {linking ? (
        <LinkDialog suggestion={suggestion} onLinked={([linked]) => linked && onLinked(linked)} onClose={onClose} />
      ) : null}
    </>
  );
}
