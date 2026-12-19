import { useState } from "react";
import type { Start } from "../add-spool/custom-form";
import { FilamentCombobox } from "../add-spool/filament-combobox";
import type { InvoiceColor } from "../data/invoice";
import { type Choices, choiceName } from "../data/to-choose";
import { useFilament } from "../data/use-catalog";
import { Attribution } from "../frame";
import { Swatch } from "../swatch";
import { Colors } from "./link-search";

// Choose filament's options (Figma 729:271): the likely colors, and a search of the catalog.

/**
 * The matches and the search once the matches are read; the search alone when they could not be,
 * and nothing while they load.
 */
export function Options({
  choices,
  failed,
  busy,
  onChoose,
}: {
  choices: Choices | null;
  failed: boolean;
  busy: boolean;
  onChoose: (color: string) => void;
}) {
  if (choices) return <Found choices={choices} busy={busy} onChoose={onChoose} />;
  return failed ? <Search busy={busy} credit onChoose={onChoose} /> : null;
}

/** The matches, and the search: open at once when there are none, else on Find another. */
function Found({ choices, busy, onChoose }: { choices: Choices; busy: boolean; onChoose: (color: string) => void }) {
  const [searching, setSearching] = useState(false);
  return (
    <>
      <Matches candidates={choices.candidates} busy={busy} onChoose={onChoose} />
      {searching || !choices.candidates.length ? (
        <Search busy={busy} onChoose={onChoose} />
      ) : (
        <button type="button" className="link" onClick={() => setSearching(true)}>
          Find another in the catalog
        </button>
      )}
      <Attribution text={choices.attribution} />
    </>
  );
}

/** Catalog matches: each likely color, chosen with one click. */
function Matches({
  candidates,
  busy,
  onChoose,
}: {
  candidates: InvoiceColor[];
  busy: boolean;
  onChoose: (color: string) => void;
}) {
  return (
    <section className="choose-matches" aria-label="Catalog matches">
      <h3>Catalog matches</h3>
      {candidates.length ? null : <p className="spool-note">The catalog has no likely match.</p>}
      {candidates.map((color) => (
        <button
          key={color.id}
          type="button"
          className="choose-match"
          disabled={busy}
          aria-label={`Select ${choiceName(color)}`}
          onClick={() => onChoose(color.id)}
        >
          <Swatch hex={color.hex} size={28} />
          <span>
            <span className="choose-match-name">{choiceName(color)}</span>
            <span className="spool-note">{[color.material, "Select →"].filter(Boolean).join(" · ")}</span>
          </span>
        </button>
      ))}
    </section>
  );
}

/**
 * Any color in the catalog: find its filament, choose its color, then Choose. Without the matches,
 * whose credit the dialog would show, it shows the catalog's credit for the filament found.
 */
function Search({
  busy,
  credit = false,
  onChoose,
}: {
  busy: boolean;
  credit?: boolean;
  onChoose: (color: string) => void;
}) {
  const [filament, setFilament] = useState("");
  const [color, setColor] = useState<string | null>(null);
  // The search offers no blank start, so each start is a filament.
  const pick = (start: Start) => {
    setFilament(start.kind === "filament" ? start.id : "");
    setColor(null);
  };
  return (
    <section className="choose-search" aria-label="Find in the catalog">
      {/* Until a filament is picked, its matches carry the credit; then its colors do. */}
      <FilamentCombobox chosen={filament} name={null} offerBlank={false} credit={credit && !filament} onStart={pick} />
      {filament ? <Picked filament={filament} credit={credit} color={color} onColor={setColor} /> : null}
      <ChooseButton color={color} busy={busy} onChoose={onChoose} />
    </section>
  );
}

/** The found filament's colors, and the catalog's credit for them when the dialog shows none. */
function Picked({
  filament,
  credit,
  color,
  onColor,
}: {
  filament: string;
  credit: boolean;
  color: string | null;
  onColor: (color: string) => void;
}) {
  return (
    <>
      <Colors filament={filament} chosen={color} onChoose={onColor} />
      {credit ? <FilamentCredit filament={filament} /> : null}
    </>
  );
}

/** The credit of the catalog answer the filament's colors came from. */
function FilamentCredit({ filament }: { filament: string }) {
  const { page } = useFilament(filament);
  return <Attribution text={page?.attribution ?? null} />;
}

/** Choose, once a color is picked and while nothing is saving. */
function ChooseButton({
  color,
  busy,
  onChoose,
}: {
  color: string | null;
  busy: boolean;
  onChoose: (color: string) => void;
}) {
  return (
    <div>
      <button type="button" className="pill primary" disabled={!color || busy} onClick={() => color && onChoose(color)}>
        Choose
      </button>
    </div>
  );
}
