import { createContext, type ReactNode, useContext, useState } from "react";
import { useAccess } from "../../access";
import { Banner } from "../../ui";
import { assignSpool, type Choice, changed, choices, destination, type Target } from "../data/assignment";
import { chipText, type Places } from "../data/places";
import { codesText, listedText } from "../data/spool-names";
import { SpoolDialog } from "../spool-page/dialog";
import { ChipLabel } from "./place-grid";
import "./assign-spool.css";

/** One dialog for all positions, holders and dryers, using the inventory already on Places. */
const Assign = createContext<((target: Target) => void) | null>(null);

export function useAssign(place: Target["place"] | undefined, position: number | null) {
  const assign = useContext(Assign);
  return place && assign ? () => assign({ place, position }) : undefined;
}

export function Assignments({ places, children }: { places: Places; children: ReactNode }) {
  const [target, setTarget] = useState<Target | null>(null);
  if (useAccess().role === "guest") return children;
  return (
    <Assign.Provider value={setTarget}>
      {children}
      {target ? <Picker target={target} places={places} close={() => setTarget(null)} /> : null}
    </Assign.Provider>
  );
}

function introduction(target: Target) {
  const { name, report, reading } = destination(target);
  if (target.place.kind === "dryer") {
    return { title: `Add a spool to ${name}`, detail: "Moving a spool here does not record a drying run." };
  }
  if (reading?.linked_code) {
    return {
      title: `Put ${reading.linked_code} in ${name}?`,
      detail: "The printer read this spool’s RFID tag. Check its recorded location before moving it.",
    };
  }
  if (reading?.loaded) {
    return {
      title: `Which spool is in ${name}?`,
      detail: "The printer reports this position as loaded. Choose the spool from your stock.",
    };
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
export function Picker({ target, places, close }: PickerProps) {
  const [query, setQuery] = useState("");
  const [chosen, choose] = useState<Choice | null>(null);
  const shown = choices(places, target, query);
  if (chosen) {
    const current = shown.some(({ chip, from }) => chip.id === chosen.chip.id && from === chosen.from);
    return (
      <Confirm
        target={target}
        chosen={chosen}
        stale={!current || changed(target, places.places)}
        back={() => choose(null)}
        close={close}
      />
    );
  }
  return <SpoolSearch {...introduction(target)} {...{ query, setQuery, shown, choose, close }} />;
}

type SearchProps = {
  title: string;
  detail: string;
  query: string;
  setQuery: (query: string) => void;
  shown: Choice[];
  choose: (choice: Choice) => void;
  close: () => void;
};

export function SpoolSearch({ title, detail, query, setQuery, shown, choose, close }: SearchProps) {
  return (
    <SpoolDialog title={title} detail={detail} onClose={close}>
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

function PlacementNote({ dryer, displaced }: { dryer: boolean; displaced: string[] }) {
  if (dryer) return <p>Moving a spool here does not record a drying run.</p>;
  return (
    <>
      <p>This records where the spool is. It does not load filament or send anything to the printer.</p>
      {displaced.length ? <p>Moving this spool sends {codesText(displaced)} to Holding.</p> : null}
    </>
  );
}

function confirmation(here: boolean, label: string, from: string, name: string) {
  if (here) return { title: `Link ${label} here?`, detail: `Already in ${name}.`, action: "Link RFID tag" };
  return { title: `Move ${label} here?`, detail: `From ${from} to ${name}.`, action: "Move here" };
}

/** Linking is a separate, explicit choice. The service validates the tag and moves in one write. */
export function Confirm({ target, chosen, stale, close, back }: ConfirmProps) {
  const { chip, from } = chosen;
  const [link, setLink] = useState(false);
  const [refusal, setRefusal] = useState<{ error: string; code?: "stale_placement_review" } | null>(null);
  const [busy, setBusy] = useState(false);
  const { name, report, occupants } = destination(target);
  const here = occupants.includes(chip.code);
  const { title, detail, action } = confirmation(here, listedText(chip.color?.name, chip.code), from, name);
  const assign = async () => {
    setBusy(true);
    const result = await assignSpool(target, chosen, link);
    setBusy(false);
    if (!result.ok) return setRefusal(result);
    close();
  };
  return (
    <SpoolDialog title={title} detail={detail} onClose={() => !busy && close()}>
      <div className="spool-form">
        <PlacementNote
          dryer={target.place.kind === "dryer"}
          displaced={occupants.filter((code) => code !== chip.code)}
        />
        {report?.rfid_tag ? (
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
        {stale ? <Banner code="stale">The spool or place changed. Close the dialog and choose again.</Banner> : null}
        {refusal ? <Banner code={refusal.code}>{refusal.error}</Banner> : null}
        <ConfirmActions
          busy={busy}
          blocked={stale || (here && !link) || refusal?.code === "stale_placement_review"}
          back={back}
          assign={assign}
          action={action}
        />
      </div>
    </SpoolDialog>
  );
}

type Actions = { busy: boolean; blocked: boolean; back: () => void; assign: () => void; action: string };

function ConfirmActions({ busy, blocked, back, assign, action }: Actions) {
  return (
    <div className="spool-actions">
      <button type="button" className="pill secondary" disabled={busy} onClick={back}>
        Back
      </button>
      <button type="button" className="pill primary" disabled={busy || blocked} onClick={assign}>
        {busy ? "Saving…" : action}
      </button>
    </div>
  );
}
