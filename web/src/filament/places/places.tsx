import { useRef, useState } from "react";
import { Banner } from "../../ui";
import { useArrivalFocus } from "../data/location";
import { usePlaceClimate } from "../data/place-climate";
import { type Chip, getPlaces, layout, type PlaceCard, type Places as PlacesAnswer } from "../data/places";
import { useLoad } from "../data/use-catalog";
import { useNarrow } from "../data/use-narrow";
import { unreadSpools } from "../data/use-spools";
import { RecordDrying } from "../drying/record-drying";
import { Sections } from "../frame";
import { EditOrder } from "./edit-order";
import { NotPlacedCard } from "./not-placed";
import { PrinterCard, StorageCard } from "./place-card";
import { PlaceDialog } from "./place-form";
import { ReusableCard } from "./reusable-card";
import "../spool-page/spool-changes.css";
import "../spool-page/weigh.css";
import "./one-place.css";
import "./places.css";

export const PLACES = "/filament/places";

/**
 * Places, read again after a change; the last answer stays on screen while the next one loads.
 */
function usePlaces() {
  const [version, setVersion] = useState(0);
  const { value, error } = useLoad<PlacesAnswer>(`places ${version}`, getPlaces);
  const last = useRef<PlacesAnswer | null>(null);
  if (value) last.current = value;
  return { places: last.current, error: error ? unreadSpools : null, reload: () => setVersion((v) => v + 1) };
}

type Open =
  | { kind: "add" }
  | { kind: "edit"; place: PlaceCard }
  | { kind: "dry"; place: PlaceCard; spools: Chip[] }
  | null;

/**
 * Where every spool is: shelves and cabinets drawn as columns and rows, dryers and printers
 * (#123 step 5.4, ADR 0019; Figma: Laptop 230:2426, Phone 237:2559).
 */
export function Places() {
  const { places, error, reload } = usePlaces();
  const climate = usePlaceClimate();
  const [open, setOpen] = useState<Open>(null);
  const [ordering, setOrdering] = useState(false);
  const narrow = useNarrow();
  const all = places?.places ?? [];
  const { storage, printers } = layout(all);
  return (
    <>
      <PlacesHeader
        narrow={narrow}
        ordering={storage.length > 1}
        onOrder={() => setOrdering(true)}
        onAdd={() => setOpen({ kind: "add" })}
      />
      <Sections current="Places" />
      {error ? <Banner>{error}</Banner> : null}
      {places ? (
        <div className={printers.length ? "places-columns" : "places-columns single"}>
          <div className="places-column">
            <h2 className="places-label">Storage</h2>
            {ordering ? (
              <EditOrder places={storage} onSaved={reload} onClose={() => setOrdering(false)} />
            ) : (
              storage.map((place) => (
                <StorageCard
                  key={place.id}
                  place={place}
                  narrow={narrow}
                  climate={climate.get(place.id)}
                  onEdit={(chosen) => setOpen({ kind: "edit", place: chosen })}
                  onDry={(dryer, spools) => setOpen({ kind: "dry", place: dryer, spools })}
                />
              ))
            )}
            <NotPlacedCard spools={places.not_placed} onReturned={reload} />
            <ReusableCard />
          </div>
          {printers.length ? (
            <div className="places-column">
              <h2 className="places-label">Printers</h2>
              {printers.map((place) => (
                <PrinterCard key={place.id} place={place} />
              ))}
            </div>
          ) : null}
        </div>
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

function OpenDialog({ open, onSaved, onClose }: { open: NonNullable<Open>; onSaved: () => void; onClose: () => void }) {
  if (open.kind === "dry") {
    return <RecordDrying placeId={open.place.id} spools={open.spools} onSaved={onSaved} onClose={onClose} />;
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
        {narrow ? null : <p>Where every spool is: shelves, cabinets, dryers and printers.</p>}
      </div>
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
    </header>
  );
}
