import { useEffect, useState } from "react";
import { Banner } from "../../ui";
import type { Start } from "../add-spool/custom-form";
import { FilamentCombobox } from "../add-spool/filament-combobox";
import { weight } from "../data/format";
import type { InvoiceColor } from "../data/invoice";
import type { Spool } from "../data/spools";
import { type Choices, choiceName, chooseFilament, getChoices } from "../data/to-choose";
import { Attribution } from "../frame";
import { Swatch } from "../swatch";
import { SpoolDialog } from "./dialog";
import { Colors } from "./link-search";
import "./choose-filament.css";
import "./now-in-catalog.css";

/** Whether the page opens with Choose filament open, as My spools' Choose a match opens it. */
const opensChoosing = (search: string) => search.replace(/^\?/, "").split("&").includes("choose");

/**
 * A spool whose filament is to be chosen (Figma 729:269): what it is and why it matters, above the
 * rest of its page, and Choose filament. Once one is chosen, which filament it now is (729:273). A
 * removed spool offers only Restore.
 */
export function ToChoose({
  spool,
  search,
  onChosen,
}: {
  spool: Spool;
  search: string;
  onChosen: (spool: Spool) => void;
}) {
  const [chosen, setChosen] = useState(false);
  const linked = (linked: Spool) => {
    setChosen(true);
    onChosen(linked);
  };
  if (spool.to_choose) return spool.removed_at ? null : <Unchosen spool={spool} search={search} onChosen={linked} />;
  return chosen ? <Matched spool={spool} /> : null;
}

/** The strip saying the filament is to be chosen, and Choose filament while it is open. */
function Unchosen({ spool, search, onChosen }: { spool: Spool; search: string; onChosen: (spool: Spool) => void }) {
  const [choosing, setChoosing] = useState(() => opensChoosing(search));
  return (
    <>
      <section className="now-in-catalog" aria-label="Filament to be chosen">
        <div>
          <p className="now-in-catalog-title">Filament to be chosen</p>
          <p className="spool-note">AMS matching skips this roll until you choose its filament.</p>
        </div>
        <button type="button" className="pill primary" onClick={() => setChoosing(true)}>
          Choose filament
        </button>
      </section>
      {choosing ? <ChooseFilament spool={spool} onChosen={onChosen} onClose={() => setChoosing(false)} /> : null}
    </>
  );
}

/** The filament just chosen, and that AMS matching now uses the roll. */
function Matched({ spool }: { spool: Spool }) {
  const filament = spool.filament;
  if (!filament) return null;
  const name = [`${filament.brand} ${filament.name}`, spool.color?.name].filter(Boolean).join(" · ");
  return (
    <section className="now-in-catalog" aria-label="Filament matched">
      <div>
        <p className="now-in-catalog-title">Filament matched</p>
        <p className="spool-note">{name}. AMS matching can use this roll when it is in stock.</p>
      </div>
    </section>
  );
}

/** The link was saved, but the spool was gone by the time it was read back. */
const GONE = "This spool is no longer there. Go back to My spools.";

/** The spool's likely colors, read once, or why they could not be. */
function useChoices(code: string, setError: (error: string) => void) {
  const [choices, setChoices] = useState<Choices | null>(null);
  useEffect(() => {
    let open = true;
    getChoices(code).then((found) => {
      if (!open) return;
      if (found.ok) setChoices(found.value);
      else setError(found.error);
    });
    return () => {
      open = false;
    };
  }, [code, setError]);
  return choices;
}

/**
 * Choose filament (Figma 729:271): the catalog colors the spool likely is, each chosen at once, or
 * any color found in the catalog. Only this roll changes.
 */
function ChooseFilament({
  spool,
  onChosen,
  onClose,
}: {
  spool: Spool;
  onChosen: (spool: Spool) => void;
  onClose: () => void;
}) {
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const choices = useChoices(spool.code, setError);
  const choose = async (color: string) => {
    setError(null);
    setBusy(true);
    const chosen = await chooseFilament(spool.code, color);
    setBusy(false);
    if (!chosen.ok) return setError(chosen.error);
    const [linked] = chosen.value.spools;
    if (linked) onChosen(linked);
    else setError(GONE);
  };
  // While a choice is saving, the dialog stays open, so its answer never closes a later one.
  const close = () => {
    if (!busy) onClose();
  };
  return (
    <SpoolDialog
      title="Choose filament"
      detail={`${spool.to_choose} · ${weight(spool.starting_grams)} · spool ${spool.code}`}
      className="choose-filament"
      onClose={close}
    >
      <p className="spool-note">
        Only this roll changes. The purchase price, place, order and spool code stay the same.
      </p>
      <Options choices={choices} failed={error !== null} busy={busy} onChoose={choose} />
      {error ? <Banner>{error}</Banner> : null}
      <div className="spool-actions">
        <button type="button" className="pill secondary" disabled={busy} onClick={close}>
          Cancel
        </button>
      </div>
    </SpoolDialog>
  );
}

/**
 * The matches and the search once the matches are read; the search alone when they could not be,
 * and nothing while they load.
 */
function Options({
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
  return failed ? <Search busy={busy} onChoose={onChoose} /> : null;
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

/** Any color in the catalog: find its filament, choose its color, then Choose. */
function Search({ busy, onChoose }: { busy: boolean; onChoose: (color: string) => void }) {
  const [filament, setFilament] = useState("");
  const [color, setColor] = useState<string | null>(null);
  // The search offers no blank start, so each start is a filament.
  const pick = (start: Start) => {
    setFilament(start.kind === "filament" ? start.id : "");
    setColor(null);
  };
  return (
    <section className="choose-search" aria-label="Find in the catalog">
      <FilamentCombobox chosen={filament} name={null} offerBlank={false} onStart={pick} />
      {filament ? <Colors filament={filament} chosen={color} onChoose={setColor} /> : null}
      <ChooseButton color={color} busy={busy} onChoose={onChoose} />
    </section>
  );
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
