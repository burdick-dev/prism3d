import { createContext, type ReactNode, useState } from "react";
import { Banner } from "../../ui";
import { type Choice, changed, choices, destination, type Target } from "../data/assignment";
import { chipText, moveSpool, type Places } from "../data/places";
import { keys, refresh } from "../data/query";
import { linkRfidTag } from "../data/rfid-tags";
import { codesText, listedText } from "../data/spool-names";
import { SpoolDialog } from "../spool-page/dialog";
import { ChipLabel } from "./place-grid";
import "./assign-spool.css";

/** One dialog for all positions, holders and dryers, using the inventory already on Places. */
export const Assign = createContext<(target: Target) => void>(() => {});

export function Assignments({ places, children }: { places: Places; children: ReactNode }) {
  const [target, setTarget] = useState<Target | null>(null);
  return (
    <Assign.Provider value={setTarget}>
      {children}
      {target ? <Picker target={target} places={places} close={() => setTarget(null)} /> : null}
    </Assign.Provider>
  );
}

function introduction(target: Target) {
  const { name, report } = destination(target);
  if (target.place.kind === "dryer") {
    return { title: `Add a spool to ${name}`, detail: "Moving a spool here does not record a drying run." };
  }
  if (report) {
    return {
      title: `Which spool is in ${name}?`,
      detail: `The printer reports ${report.filament} here. Choose the spool that is loaded.`,
    };
  }
  return { title: `Put a spool in ${name}`, detail: "Search your spools. Spools in Holding are listed first." };
}

type PickerProps = { target: Target; places: Places; close: () => void };

/** Keep the query on Back. Choosing a result never writes to inventory (Figma 1056:37722). */
function Picker({ target, places, close }: PickerProps) {
  const [query, setQuery] = useState("");
  const [chosen, choose] = useState<Choice | null>(null);
  const shown = choices(places, target, query);
  if (chosen) {
    const current = shown.some(({ chip, from }) => chip.id === chosen.chip.id && from === chosen.from);
    return (
      <Confirm
        target={target}
        chosen={chosen}
        stale={!current || changed(target, places)}
        back={() => choose(null)}
        close={close}
      />
    );
  }
  return (
    <SpoolDialog {...introduction(target)} onClose={close}>
      <div className="spool-form">
        <input
          type="search"
          aria-label="Find a spool"
          placeholder="Find a spool"
          value={query}
          onChange={(event) => setQuery(event.target.value)}
        />
      </div>
      <div className="place-chips assign-results">
        {shown.map((choice) => (
          <button type="button" className="place-chip" key={choice.chip.code} onClick={() => choose(choice)}>
            <ChipLabel chip={choice.chip} detail={`${chipText(choice.chip).detail} · ${choice.from}`} />
          </button>
        ))}
        {!shown.length ? <p className="place-note">No matching spools.</p> : null}
      </div>
      <div className="spool-actions">
        <button type="button" className="pill secondary" onClick={close}>
          Cancel
        </button>
      </div>
    </SpoolDialog>
  );
}

type ConfirmProps = Omit<PickerProps, "places"> & { chosen: Choice; stale: boolean; back: () => void };

/** Linking is a separate, explicit choice. The service validates the tag and moves in one write. */
function Confirm({ target, chosen: { chip, from }, stale, close, back }: ConfirmProps) {
  const [link, setLink] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const { name, report, occupants } = destination(target);
  const tag = report?.rfid_tag;
  const here = occupants.includes(chip.code);
  const assign = async () => {
    setBusy(true);
    const spot = target.position === null ? null : { position: target.position };
    const expected = target.place.kind === "dryer" ? undefined : { place: target.place.code, occupants };
    const result =
      tag && link
        ? await linkRfidTag(chip.code, tag, expected)
        : await moveSpool(chip.code, target.place.code, spot, expected);
    setBusy(false);
    if (!result.ok) return setError(result.error);
    for (const key of [keys.places, keys.shelf, ["place"], ["spool"]]) void refresh(key);
    close();
  };
  const label = listedText(chip.color?.name, chip.code);
  return (
    <SpoolDialog
      title={here ? `Link ${label} here?` : `Move ${label} here?`}
      detail={here ? `Already in ${name}.` : `From ${from} to ${name}.`}
      onClose={() => !busy && close()}
    >
      <div className="spool-form">
        {target.place.kind === "dryer" ? (
          <p>Moving a spool here does not record a drying run.</p>
        ) : (
          <p>This records where the spool is. It does not load filament or send anything to the printer.</p>
        )}
        {occupants.length && !here && target.place.kind !== "dryer" ? (
          <p>Spool {codesText(occupants)} is recorded there now and moves to Holding.</p>
        ) : null}
        {tag ? (
          <>
            <label className="place-check">
              <input
                type="checkbox"
                checked={link}
                disabled={busy}
                onChange={(event) => setLink(event.target.checked)}
              />
              Also link the RFID tag read in this position to this spool
            </label>
            <p className="place-note">
              Linking lets Prism3D recognise this spool whenever a printer reads the tag. Leave this off if you are not
              sure the tag belongs to this spool.
            </p>
          </>
        ) : null}
        {stale ? <Banner>The spool or place changed. Close the dialog and choose again.</Banner> : null}
        {error ? <Banner>{error}</Banner> : null}
        <div className="spool-actions">
          <button type="button" className="pill secondary" disabled={busy} onClick={back}>
            Back
          </button>
          <button type="button" className="pill primary" disabled={busy || stale || (here && !link)} onClick={assign}>
            {busy ? "Saving…" : here ? "Link RFID tag" : "Move here"}
          </button>
        </div>
      </div>
    </SpoolDialog>
  );
}
