import { useEffect, useState } from "react";
import { Banner } from "../../ui";
import { weight } from "../data/format";
import type { Spool } from "../data/spools";
import { type Choices, chooseFilament, getChoices } from "../data/to-choose";
import { WithPrinters } from "../frame";
import { Options } from "./choose-options";
import { SpoolDialog } from "./dialog";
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
          <WithPrinters>
            <p className="spool-note">AMS matching skips this roll until you choose its filament.</p>
          </WithPrinters>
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
        <p className="spool-note">
          {name}.<WithPrinters> AMS matching can use this roll when it is in stock.</WithPrinters>
        </p>
      </div>
    </section>
  );
}

/** The link was saved, but the spool was gone by the time it was read back. */
const GONE = "This spool is no longer there. Go back to My spools.";

/**
 * The spool's likely colors, read once, and whether they could not be, which stays so while a
 * choice saves; why goes to `setError`.
 */
function useChoices(code: string, setError: (error: string) => void) {
  const [choices, setChoices] = useState<Choices | null>(null);
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    let open = true;
    getChoices(code).then((found) => {
      if (!open) return;
      if (found.ok) return setChoices(found.value);
      setFailed(true);
      setError(found.error);
    });
    return () => {
      open = false;
    };
  }, [code, setError]);
  return { choices, failed };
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
  const { choices, failed } = useChoices(spool.code, setError);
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
      <Options choices={choices} failed={failed} busy={busy} onChoose={choose} />
      {error ? <Banner>{error}</Banner> : null}
      <div className="spool-actions">
        <button type="button" className="pill secondary" disabled={busy} onClick={close}>
          Cancel
        </button>
      </div>
    </SpoolDialog>
  );
}
