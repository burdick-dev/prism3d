import { type ReactNode, useState } from "react";
import { Banner } from "../../ui";
import { counted } from "../data/format";
import { type Draft, type Location, type PlaceChoice, type PlaceRef, type Preview, put } from "../data/import";
import { getPlaces } from "../data/places";
import { keys, useRead } from "../data/query";
import { unreadSpools } from "../data/use-spools";

type Change = (next: Partial<Draft>) => void;
type Choose = (text: string, choice: PlaceChoice) => void;

/** Your shelves, cabinets and dryers: where imported spools may go; Places' words when unread. */
function useStorage(): { storage: PlaceRef[]; error: string | null } {
  const { value, error } = useRead(keys.places, getPlaces);
  const storage = (value?.places ?? []).filter((place) => ["shelf", "cabinet", "dryer"].includes(place.kind));
  return { storage, error: error ? unreadSpools : null };
}

/** Step 3, Places (Figma 292:3567): where each location in the file goes. */
export function PlacesStep({ preview, draft, change }: { preview: Preview; draft: Draft; change: Change }) {
  const { storage, error } = useStorage();
  const { locations, not_placed: notPlaced } = preview.places;
  const stored = locations.filter((location) => location.kind !== "on_printer");
  const printers = locations.filter((location) => location.kind === "on_printer");
  const toCheck = stored.filter((location) => location.kind === "close").length;
  const choose: Choose = (text, choice) => change({ places: put(draft.places, text, choice) });
  return (
    <>
      {error ? <Banner>{error}</Banner> : null}
      <section className="import-card" aria-labelledby="import-places">
        <div className="import-card-title">
          <h2 id="import-places">Places</h2>
          <small>
            {counted(stored.length, "place", "places")} · {toCheck} to check
          </small>
        </div>
        <small>
          A place that matches one of yours is used as it is. For each new place, create it or pick one of yours.
        </small>
        {stored.map((location) => (
          <PlaceRow
            key={location.text}
            location={location}
            choice={draft.places[location.text]}
            storage={storage}
            choose={choose}
          />
        ))}
        <hr />
        {notPlaced > 0 ? (
          <div className="import-place">
            <Named title="No location" detail={counted(notPlaced, "spool", "spools")} />
            <small>Come in not placed</small>
          </div>
        ) : null}
        {printers.length > 0 ? (
          <OnPrinters
            printers={printers}
            storage={withPlace(storage, preview.places.printer_destination)}
            draft={draft}
            change={change}
          />
        ) : null}
        <small>
          A new place set to Not placed, or no place chosen for spools on a printer: those spools come in not placed.
        </small>
      </section>
    </>
  );
}

/** Your places, with the preset destination while they load. */
const withPlace = (storage: PlaceRef[], place: PlaceRef | null) =>
  !place || storage.some((each) => each.code === place.code) ? storage : [place, ...storage];

function Named({ title, detail }: { title: string; detail: string }) {
  return (
    <div className="import-row-name">
      <strong>{title}</strong>
      <small>{detail}</small>
    </div>
  );
}

type RowProps = { location: Location; choice: PlaceChoice | undefined; storage: PlaceRef[]; choose: Choose };

function PlaceRow({ location, choice, storage, choose }: RowProps) {
  const spools = counted(location.spools, "spool", "spools");
  if (location.kind === "yours") {
    return (
      <div className="import-place">
        <Named title={location.text} detail={spools} />
        <small>Same as your {location.place.name}</small>
      </div>
    );
  }
  if (location.kind === "close") {
    const near = location.places.length === 1 ? location.places[0].name : `${location.places.length} of yours`;
    return (
      <div className="import-place">
        <Named title={location.text} detail={`${spools} · close to ${near}`} />
        <WhichPlace location={location} close={location.places} choice={choice} storage={storage} choose={choose} />
      </div>
    );
  }
  return <NewPlace location={location} spools={spools} choice={choice} storage={storage} choose={choose} />;
}

/** A choice as a select's value: one of your places' ids, "new" to create it, or "" for not placed. */
function selected(choice: PlaceChoice | undefined): string {
  if (!choice || "not_placed" in choice) return "";
  return "place" in choice ? choice.place : "new";
}

function choiceOf(value: string): PlaceChoice {
  if (value === "new") return { create: true };
  return value ? { place: value } : { not_placed: true };
}

const nameOf = (choice: PlaceChoice | undefined) => (choice && "create" in choice ? (choice.name ?? "") : "");

type SelectProps = { location: Location; choice: PlaceChoice | undefined; choose: Choose; children: ReactNode };

/** Where a location's spools go, as a select of `children` options. */
function PlaceSelect({ location, choice, choose, children }: SelectProps) {
  return (
    <select
      aria-label={`Place for ${location.text}`}
      value={selected(choice)}
      onChange={(event) => choose(location.text, choiceOf(event.target.value))}
    >
      {children}
    </select>
  );
}

const options = (places: PlaceRef[]) =>
  places.map((place) => (
    <option key={place.code} value={place.code}>
      {place.name}
    </option>
  ));

type WhichProps = RowProps & { close: PlaceRef[] };

/** A location close to some of yours: those first, then your other places, or a new place. */
function WhichPlace({ location, close, choice, storage, choose }: WhichProps) {
  const others = storage.filter((place) => !close.some((near) => near.code === place.code));
  return (
    <PlaceSelect location={location} choice={choice} choose={choose}>
      <option value="">Which place?</option>
      {options([...close, ...others])}
      <option value="new">A new place, {location.text}</option>
    </PlaceSelect>
  );
}

type NameProps = { location: Location; spools: string; name: string; renaming: boolean; choose: Choose };

/** A new place's name, as the file gives it or as renamed, or the field to rename it. */
function NewName({ location, spools, name, renaming, choose }: NameProps) {
  if (!renaming) return <Named title={name || location.text} detail={spools} />;
  return (
    <input
      aria-label={`New name for ${location.text}`}
      placeholder={location.text}
      value={name}
      onChange={(event) => choose(location.text, { create: true, name: event.target.value || undefined })}
    />
  );
}

/** A location like none of yours: a new place, which can be renamed, not placed, or one of yours. */
function NewPlace({ location, spools, choice, storage, choose }: RowProps & { spools: string }) {
  const [renaming, setRenaming] = useState(false);
  const creating = selected(choice) === "new";
  return (
    <div className="import-place">
      <NewName
        location={location}
        spools={spools}
        name={nameOf(choice)}
        renaming={renaming && creating}
        choose={choose}
      />
      {creating && !renaming ? (
        <button
          type="button"
          className="import-link"
          aria-label={`Rename ${location.text}`}
          onClick={() => setRenaming(true)}
        >
          Rename
        </button>
      ) : null}
      <PlaceSelect location={location} choice={choice} choose={choose}>
        <option value="new">A new place, {location.text}</option>
        <option value="">Not placed</option>
        {options(storage)}
      </PlaceSelect>
    </div>
  );
}

type PrinterProps = { printers: Location[]; storage: PlaceRef[]; draft: Draft; change: Change };

function OnPrinters({ printers, storage, draft, change }: PrinterProps) {
  const spools = printers.reduce((sum, location) => sum + location.spools, 0);
  const names = printers.map((location) => location.text).join(", ");
  return (
    <div className="import-place">
      <Named
        title="On a printer in the file"
        detail={`${counted(spools, "spool", "spools")} · ${names} · Prism3D never puts an imported spool in an AMS`}
      />
      <select
        aria-label="Place for spools on a printer"
        value={draft.onPrinter}
        onChange={(event) => change({ onPrinter: event.target.value })}
      >
        {storage.map((place) => (
          <option key={place.code} value={place.code}>
            {place.name}
          </option>
        ))}
        <option value="">Not placed</option>
      </select>
    </div>
  );
}
