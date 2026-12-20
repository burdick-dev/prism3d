import { useState } from "react";
import { Banner } from "../../ui";
import { useArrivalFocus } from "../data/location";
import { type Climate, usePlaceClimate } from "../data/place-climate";
import { type Chip, getPlaces, type PlaceCard, type Places as PlacesAnswer } from "../data/places";
import { type Layout, layout } from "../data/printer-places";
import { keys, refresh, useRead } from "../data/query";
import { useNarrow } from "../data/use-narrow";
import { unreadSpools } from "../data/use-spools";
import { RecordDrying } from "../drying/record-drying";
import { Sections, StockChange } from "../frame";
import { Assignments } from "./assign-spool";
import { EditOrder } from "./edit-order";
import { NotPlacedCard } from "./not-placed";
import { StorageCard } from "./place-card";
import { PlaceDialog } from "./place-form";
import { PrintersColumn } from "./printer-card";
import { ReusableCard } from "./reusable-card";
import "../spool-page/spool-changes.css";
import "../spool-page/weigh.css";
import "./one-place.css";
import "./places.css";
import "./printer-card.css";

export const PLACES = "/filament/places";

/**
 * Places, read again after a change; the last answer stays on screen while the next one loads.
 */
function usePlaces() {
  const { value, error } = useRead<PlacesAnswer>(keys.places, getPlaces);
  return { places: value, error: error ? unreadSpools : null, reload: () => void refresh(keys.places) };
}

type Open =
  | { kind: "add" }
  | { kind: "edit"; place: PlaceCard }
  | { kind: "dry"; place: PlaceCard; spools: Chip[] }
  | null;

/**
 * Where every spool is: shelves and cabinets drawn as columns and rows, dryers, and printers with
 * their AMS units and external holders (#123 step 5.4, ADR 0019; Figma: Laptop 230:2426, Phone 237:2559).
 */
export function Places() {
  const { places, error, reload } = usePlaces();
  const climate = usePlaceClimate();
  const [open, setOpen] = useState<Open>(null);
  const [ordering, setOrdering] = useState(false);
  const narrow = useNarrow();
  const placesLayout = layout(places?.places ?? []);
  return (
    <>
      <PlacesHeader
        narrow={narrow}
        ordering={placesLayout.storage.length > 1}
        onOrder={() => setOrdering(true)}
        onAdd={() => setOpen({ kind: "add" })}
      />
      <Sections current="Places" />
      {error ? <Banner>{error}</Banner> : null}
      {places ? (
        <Assignments places={places}>
          <Columns
            answer={places}
            layout={placesLayout}
            climate={climate}
            narrow={narrow}
            ordering={ordering}
            onOrdered={() => setOrdering(false)}
            reload={reload}
            open={setOpen}
          />
        </Assignments>
      ) : null}
      {!places && !error ? (
        <p className="quiet" aria-live="polite">
          Loading…
        </p>
      ) : null}
      {open ? <OpenDialog open={open} onSaved={reload} onClose={() => setOpen(null)} /> : null}
    </>
  );
}

/** Storage with Holding beside the printers; on a phone, one column with Reusable spools last. */
function Columns({
  answer,
  layout: { storage, printers, detached },
  climate,
  narrow,
  ordering,
  onOrdered,
  reload,
  open,
}: {
  answer: PlacesAnswer;
  layout: Layout;
  climate: ReadonlyMap<string, Climate>;
  narrow: boolean;
  ordering: boolean;
  onOrdered: () => void;
  reload: () => void;
  open: (open: Open) => void;
}) {
  const printing = printers.length > 0 || detached.length > 0;
  return (
    <div className={printing ? "places-columns" : "places-columns single"}>
      <div className="places-column">
        <h2 className="places-label">Storage</h2>
        {ordering ? (
          <EditOrder places={storage} onSaved={reload} onClose={onOrdered} />
        ) : (
          <StorageCards places={storage} narrow={narrow} climate={climate} open={open} />
        )}
        <NotPlacedCard spools={answer.not_placed} onReturned={reload} />
        {narrow ? null : <ReusableCard />}
      </div>
      {printing ? (
        <PrintersColumn
          printers={printers}
          detached={detached}
          climate={climate}
          narrow={narrow}
          onRename={(place) => open({ kind: "edit", place })}
        />
      ) : null}
      {/* On a phone the printers come between Holding and Reusable spools (Figma 237:2559). */}
      {narrow ? <ReusableCard /> : null}
    </div>
  );
}

function StorageCards({
  places,
  narrow,
  climate,
  open,
}: {
  places: PlaceCard[];
  narrow: boolean;
  climate: ReadonlyMap<string, Climate>;
  open: (open: Open) => void;
}) {
  return places.map((place) => (
    <StorageCard
      key={place.code}
      place={place}
      narrow={narrow}
      climate={climate.get(place.code)}
      onEdit={(chosen) => open({ kind: "edit", place: chosen })}
      onDry={(dryer, spools) => open({ kind: "dry", place: dryer, spools })}
    />
  ));
}

function OpenDialog({ open, onSaved, onClose }: { open: NonNullable<Open>; onSaved: () => void; onClose: () => void }) {
  if (open.kind === "dry") {
    return <RecordDrying dryer={open.place.code} spools={open.spools} onSaved={onSaved} onClose={onClose} />;
  }
  return <PlaceDialog place={open.kind === "edit" ? open.place : null} onSaved={onSaved} onClose={onClose} />;
}

function PlacesHeader({
  narrow,
  ordering,
  onOrder,
  onAdd,
}: {
  narrow: boolean;
  ordering: boolean;
  onOrder: () => void;
  onAdd: () => void;
}) {
  const heading = useArrivalFocus<HTMLHeadingElement>();
  return (
    <header className="filament-header spools-header">
      <div>
        <h1 ref={heading} tabIndex={-1}>
          Filament
        </h1>
        {narrow ? null : <p>Where every spool is: shelves, cabinets, dryers, AMS units and printers.</p>}
      </div>
      <StockChange>
        <div className="places-actions">
          {narrow || !ordering ? null : (
            <button type="button" className="pill secondary" onClick={onOrder}>
              Edit order
            </button>
          )}
          <button type="button" className="pill primary" onClick={onAdd}>
            {narrow ? "+ Place" : "Add a place"}
          </button>
        </div>
      </StockChange>
    </header>
  );
}
