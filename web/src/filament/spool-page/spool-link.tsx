import { useState } from "react";
import { colorText, type Suggestion } from "../data/linking";
import type { Spool } from "../data/spools";
import { LinkDialog } from "./link-dialog";
import { LinkSearch } from "./link-search";
import { NowInCatalog } from "./now-in-catalog";

/** A custom spool's Edit details and Link to the catalog (Figma 298:2970). */
export function CustomLinks({ spool, onDetails, onLink }: { spool: Spool; onDetails: () => void; onLink: () => void }) {
  if (!spool.custom) return null;
  return (
    <p className="spool-meta-link">
      <button type="button" className="text-link" onClick={onDetails}>
        Edit details
      </button>
      {" · "}
      <button type="button" className="text-link" onClick={onLink}>
        Link to the catalog
      </button>
    </p>
  );
}

/**
 * Linking a custom spool: Now in the catalog (Figma 298:3353) when the catalog has a colour it
 * matches, and while `linking`, Link to the catalog (299:3038) for that colour. Without one, the
 * search (321:3152) finds a colour first.
 */
export function SpoolLink({
  spool,
  suggestion,
  linking,
  onReview,
  onLinked,
  onClose,
}: {
  spool: Spool;
  suggestion: Suggestion | null;
  linking: boolean;
  onReview: () => void;
  onLinked: (spool: Spool) => void;
  onClose: () => void;
}) {
  return (
    <>
      {suggestion ? (
        <NowInCatalog
          title={`Now in the catalog: ${colorText(suggestion)}`}
          detail="Linking shows each value that differs, so you choose which to keep."
          onReview={onReview}
        />
      ) : null}
      {linking ? <LinkFlow spool={spool} suggestion={suggestion} onLinked={onLinked} onClose={onClose} /> : null}
    </>
  );
}

/**
 * One Link to the catalog, mounted while it is open. It keeps the suggestion it opened with, so
 * one that arrives late never swaps the colour being reviewed or interrupts the search, and a
 * colour found in the search is forgotten when it closes.
 */
function LinkFlow({
  spool,
  suggestion,
  onLinked,
  onClose,
}: {
  spool: Spool;
  suggestion: Suggestion | null;
  onLinked: (spool: Spool) => void;
  onClose: () => void;
}) {
  const [opened] = useState(suggestion);
  const [found, setFound] = useState<Suggestion | null>(null);
  const chosen = found ?? opened;
  if (!chosen) return <LinkSearch spool={spool} onNext={setFound} onClose={onClose} />;
  return (
    <LinkDialog
      key={chosen.color.id}
      suggestion={chosen}
      onLinked={([linked]) => linked && onLinked(linked)}
      onClose={onClose}
    />
  );
}
