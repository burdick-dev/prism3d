import { useState } from "react";
import { counted } from "../data/format";
import { colorText, type Suggestion, useSuggestions } from "../data/linking";
import { codesText } from "../data/spool-names";
import { LinkDialog } from "../spool-page/link-dialog";
import { NowInCatalog } from "../spool-page/now-in-catalog";

/**
 * Custom spools the catalog now has (Figma 299:3089): one strip for each catalog colour, whose
 * Review and link links all of its spools at once. `onLinked` reads your spools again.
 */
export function Suggested({ onLinked }: { onLinked: () => void }) {
  const [revision, setRevision] = useState(0);
  const suggestions = useSuggestions(revision);
  const [open, setOpen] = useState<Suggestion | null>(null);
  const linked = () => {
    setRevision((current) => current + 1);
    onLinked();
  };
  return (
    <>
      {suggestions.map((suggestion) => (
        <NowInCatalog
          key={suggestion.color.id}
          title={`${counted(suggestion.spools.length, "custom spool is", "custom spools are")} now in the catalog`}
          detail={`${codesText(suggestion.spools)}, ${colorText(suggestion)}`}
          onReview={() => setOpen(suggestion)}
        />
      ))}
      {open ? <LinkDialog suggestion={open} onLinked={linked} onClose={() => setOpen(null)} /> : null}
    </>
  );
}
