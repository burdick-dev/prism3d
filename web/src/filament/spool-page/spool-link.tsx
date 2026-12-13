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
  const [found, setFound] = useState<Suggestion | null>(null);
  // What this Link to the catalog started from, kept until it closes, so a suggestion that arrives
  // late never swaps the colour being reviewed or interrupts the search.
  const [started, setStarted] = useState<{ from: Suggestion | null } | null>(null);
  if (linking && !started) setStarted({ from: suggestion });
  if (!linking && started) setStarted(null);
  const close = () => {
    setFound(null);
    onClose();
  };
  const chosen = linking ? (found ?? (started ? started.from : suggestion)) : null;
  return (
    <>
      {suggestion ? (
        <NowInCatalog
          title={`Now in the catalog: ${colorText(suggestion)}`}
          detail="Linking shows each value that differs, so you choose which to keep."
          onReview={onReview}
        />
      ) : null}
      {linking && chosen ? (
        <LinkDialog
          key={chosen.color.id}
          suggestion={chosen}
          onLinked={([linked]) => linked && onLinked(linked)}
          onClose={close}
        />
      ) : null}
      {linking && !chosen ? <LinkSearch spool={spool} onNext={setFound} onClose={close} /> : null}
    </>
  );
}
