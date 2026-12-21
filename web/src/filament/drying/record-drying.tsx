import { type FormEvent, useState } from "react";
import { Banner } from "../../ui";
import {
  type DryingSpool,
  localInput,
  pickedDetail,
  recordDrying,
  suggestion,
  suggestionTitle,
  suggestionWhy,
} from "../data/drying";
import { getPlaces } from "../data/places";
import { listedText } from "../data/spool-names";
import { getShelf } from "../data/spools";
import { useLoad } from "../data/use-catalog";
import { WithPrinters } from "../frame";
import { ListedCode } from "../listed-code";
import { SpoolDialog } from "../spool-page/dialog";
import { Swatch } from "../swatch";
import { readTiming, TimingFields } from "./timing";
import "./drying.css";
import "../places/places.css";

/** Where the run was: a dryer place, or "" for somewhere else. */
const ELSEWHERE = "";

type Dryer = { code: string; name: string };

/** Without the dryers and spools, only Somewhere else and the spools it opened with can be picked. */
const UNREAD = "Your dryers and spools could not be read, so only Somewhere else is listed. Close and try again.";

/** The dryers to pick from, and the spools that can join the run. */
async function choices(): Promise<{ dryers: Dryer[]; spools: DryingSpool[] }> {
  const [places, shelf] = await Promise.all([getPlaces(), getShelf()]);
  return {
    dryers: places.places.filter((place) => place.kind === "dryer").map(({ code, name }) => ({ code, name })),
    spools: shelf.groups.flatMap((group) =>
      group.spools.map((spool) => ({ code: spool.code, color: spool.color, filament: group.filament })),
    ),
  };
}

/** The choices, and whether they are still loading (`pending`) or could not be read (`unread`). */
function useChoices() {
  const { value, error } = useLoad("drying choices", choices);
  return {
    dryers: value?.dryers ?? [],
    spools: value?.spools ?? [],
    unread: error !== null,
    pending: value === null && error === null,
  };
}

/**
 * Record drying (Figma 160:2684; a sheet on a phone, 211:3080): one run for every spool in it, in
 * a dryer or somewhere else. It moves no spool. The temperature and time start at the suggestion
 * until the person types their own.
 */
export function RecordDrying({
  dryer,
  spools,
  onSaved,
  onClose,
}: {
  /** The code of the dryer it opened from, if any. */
  dryer: string | null;
  spools: DryingSpool[];
  /** Reads the runs again; the dialog stays open until it is done. */
  onSaved: () => void | Promise<void>;
  onClose: () => void;
}) {
  const { dryers, spools: shelved, unread, pending } = useChoices();
  const [where, setWhere] = useState<string | null>(dryer);
  const [picked, setPicked] = useState<DryingSpool[]>(spools);
  const [picking, setPicking] = useState(false);
  const [temperature, setTemperature] = useState<string | null>(null);
  const [hours, setHours] = useState<string | null>(null);
  // Now, kept as the instant until the person changes Started.
  const [opened] = useState(() => new Date().toISOString());
  const [started, setStarted] = useState<string | null>(null);
  const [notes, setNotes] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  // Only a listed dryer is sent, so what is saved is what Where shows.
  const chosen = where ?? dryers[0]?.code ?? ELSEWHERE;
  const place = dryers.some((dryer) => dryer.code === chosen) ? chosen : ELSEWHERE;
  const suggested = suggestion(picked);
  const shownTemperature = temperature ?? (suggested?.temperature == null ? "" : String(suggested.temperature));
  const shownHours = hours ?? (suggested?.hours == null ? "" : String(suggested.hours));
  const addable = shelved.filter((spool) => !picked.some((other) => other.code === spool.code));
  const close = () => {
    if (!busy) onClose();
  };
  const submit = async (event: FormEvent) => {
    event.preventDefault();
    if (!picked.length) return setError("Pick a spool.");
    const timing = readTiming(shownTemperature, shownHours, started ?? opened);
    if (!timing.ok) return setError(timing.error);
    setBusy(true);
    const saved = await recordDrying({
      ...timing.value,
      place: place === ELSEWHERE ? null : place,
      spools: picked.map((spool) => spool.code),
      notes: notes.trim() || null,
    });
    if (!saved.ok) {
      setBusy(false);
      return setError(saved.error);
    }
    // Still saving until the runs are read again, so none is edited from what it was before.
    await onSaved();
    onClose();
  };
  return (
    <SpoolDialog
      title="Record drying"
      detail="One drying run for every spool in it. Each spool’s last dried date is set when you save."
      className="record-drying"
      onClose={close}
    >
      <form className="spool-form" onSubmit={submit} noValidate>
        {unread ? <Banner>{UNREAD}</Banner> : null}
        <label>
          <span>Where</span>
          <select value={place} onChange={(event) => setWhere(event.target.value)}>
            {dryers.map((dryer) => (
              <option key={dryer.code} value={dryer.code}>
                {dryer.name}
              </option>
            ))}
            <option value={ELSEWHERE}>Somewhere else</option>
          </select>
        </label>
        <fieldset className="drying-spools">
          <legend>Spools</legend>
          <ul>
            {picked.map((spool) => (
              <li key={spool.code}>
                <span className="place-chip">
                  <Swatch hex={spool.color?.hex ?? null} hexes={spool.color?.hexes} size={24} />
                  <span>
                    <strong>
                      {spool.color?.name ?? "Unknown color"}
                      <ListedCode code={spool.code} />
                    </strong>
                    <small>{pickedDetail(spool)}</small>
                  </span>
                </span>
                <button
                  type="button"
                  className="text-link"
                  aria-label={`Remove spool ${spool.code}`}
                  onClick={() => setPicked(picked.filter((other) => other.code !== spool.code))}
                >
                  Remove
                </button>
              </li>
            ))}
          </ul>
          {picking ? (
            <label>
              <span>Pick a spool</span>
              <select
                value=""
                onChange={(event) => {
                  const chosen = addable.find((spool) => String(spool.code) === event.target.value);
                  if (chosen) setPicked([...picked, chosen]);
                  setPicking(false);
                }}
              >
                <option value="">Choose one</option>
                {addable.map((spool) => (
                  <option key={spool.code} value={spool.code}>
                    {listedText(spool.color?.name, spool.code)} · {pickedDetail(spool)}
                  </option>
                ))}
              </select>
            </label>
          ) : (
            <button type="button" className="drying-pick" onClick={() => setPicking(true)}>
              + Pick a spool
            </button>
          )}
        </fieldset>
        <TimingFields
          temperature={shownTemperature}
          hours={shownHours}
          started={started ?? localInput(opened)}
          onTemperature={setTemperature}
          onHours={setHours}
          onStarted={setStarted}
        />
        {suggested ? (
          <div className="drying-suggestion">
            <p>{suggestionTitle(suggested)}</p>
            <small>{suggestionWhy(suggested)}</small>
          </div>
        ) : null}
        <label>
          <span>Notes</span>
          <input value={notes} placeholder="Optional" onChange={(event) => setNotes(event.target.value)} />
        </label>
        <p className="spool-note">
          Recording drying doesn’t move the spools.<WithPrinters> An AMS that dries records its own runs.</WithPrinters>
        </p>
        {error ? <Banner>{error}</Banner> : null}
        <div className="spool-actions">
          <button type="button" className="pill secondary" disabled={busy} onClick={close}>
            Cancel
          </button>
          {/* Not while the dryers load: until then Where can only show Somewhere else. */}
          <button type="submit" className="pill primary" disabled={busy || pending}>
            {busy ? "Saving…" : "Save drying"}
          </button>
        </div>
      </form>
    </SpoolDialog>
  );
}
