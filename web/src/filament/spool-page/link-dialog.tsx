import { type FormEvent, useState } from "react";
import { Banner } from "../../ui";
import { colorText, type Keep, type LinkRow, linkSpools, type Suggestion } from "../data/linking";
import { spoolsTitle } from "../data/spool-names";
import type { Spool } from "../data/spools";
import { SpoolDialog } from "./dialog";
import { labelOf, valueText } from "./link-values";
import "./link-dialog.css";

/**
 * Link to the catalog (Figma 299:3038): each value the spools have differently from the catalog,
 * the catalog's chosen until the person picks the spool's. Linking several spools lists each way
 * their values differ once, with the spools that have it.
 */
export function LinkDialog({
  suggestion,
  onLinked,
  onClose,
}: {
  suggestion: Suggestion;
  onLinked: (spools: Spool[]) => void;
  onClose: () => void;
}) {
  const [keeps, setKeeps] = useState<Keep[]>(() => suggestion.rows.map(() => "catalog"));
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const several = suggestion.spools.length > 1;
  const submit = async (event: FormEvent) => {
    event.preventDefault();
    setBusy(true);
    const linked = await linkSpools(suggestion, keeps);
    setBusy(false);
    if (!linked.ok) return setError(linked.error);
    onLinked(linked.value.spools);
    onClose();
  };
  const keep = (at: number, side: Keep) => setKeeps((current) => current.map((each, i) => (i === at ? side : each)));
  return (
    <SpoolDialog
      title={`Link ${spoolsTitle(suggestion.spools, suggestion.filament, suggestion.color.name)} to the catalog`}
      detail={`${colorText(suggestion)}, now in the catalog`}
      className="link-dialog"
      onClose={onClose}
    >
      <form className="link-form" onSubmit={submit} noValidate>
        {suggestion.rows.length ? (
          <>
            <p className="spool-note">
              These values differ. Choose which to keep for each. A value you keep from{" "}
              {several ? "these spools" : "this spool"} is yours and stays when the catalog changes.
            </p>
            <div className="link-head" aria-hidden="true">
              <span>Value</span>
              <span>{several ? "These spools" : "This spool"}</span>
              <span>Catalog</span>
            </div>
            {suggestion.rows.map((row, at) => (
              <Choice
                key={`${row.key} ${at}`}
                row={row}
                at={at}
                several={several}
                keep={keeps[at] ?? "catalog"}
                onKeep={(side) => keep(at, side)}
              />
            ))}
          </>
        ) : null}
        <p className="spool-note">Values that are the same, and values only the catalog has, come from the catalog.</p>
        {error ? <Banner>{error}</Banner> : null}
        <div className="spool-actions">
          <button type="button" className="pill secondary" onClick={onClose}>
            Cancel
          </button>
          <button type="submit" className="pill primary" disabled={busy}>
            {busy ? "Linking…" : "Link"}
          </button>
        </div>
      </form>
    </SpoolDialog>
  );
}

/** One value: its name, the spools' value and the catalog's, one of them chosen. */
function Choice({
  row,
  at,
  several,
  keep,
  onKeep,
}: {
  row: LinkRow;
  at: number;
  several: boolean;
  keep: Keep;
  onKeep: (side: Keep) => void;
}) {
  const label = labelOf(row.key);
  const theirs = valueText(row.key, row.spool) + (several ? ` on ${row.spools.join(", ")}` : "");
  const sides: [Keep, string][] = [
    ["spool", theirs],
    ["catalog", valueText(row.key, row.catalog)],
  ];
  return (
    <div className="link-row" role="radiogroup" aria-label={label}>
      <span className="link-label">{label}</span>
      {sides.map(([side, text]) => (
        <label key={side}>
          <input type="radio" name={`link-${at}`} checked={keep === side} onChange={() => onKeep(side)} />
          <span>{text}</span>
        </label>
      ))}
    </div>
  );
}
