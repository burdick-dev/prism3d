import { useEffect, useState } from "react";
import { Banner } from "../../ui";
import { navigate, useArrivalFocus } from "../data/location";
import { usePlaceClimate } from "../data/place-climate";
import { placeSearch, placeViewFrom, shownOf } from "../data/place-view";
import { type OnePlace as Answer, getPlace, kilograms } from "../data/places";
import { inPrinter } from "../data/printer-places";
import { keys, refresh, useRead } from "../data/query";
import { gridOf } from "../data/spots";
import { unreadSpools } from "../data/use-spools";
import { DryerSessions } from "../drying/dryer-sessions";
import { RecordDrying } from "../drying/record-drying";
import { useFilamentCapabilities } from "../host";
import { Link } from "../link";
import { OnePlaceHeader } from "./one-place-header";
import { type Change, Count, Opened, Results, ShowChips, Tools } from "./one-place-parts";
import { placeHref } from "./place-card";
import { PLACE_CODE, PlaceCode, toPlaceCode } from "./place-code";
import { PlaceDialog } from "./place-form";
import { PLACES } from "./places";
import "../my-spools/my-spools.css";
import "./one-place.css";
import "./places.css";

/** One place, by its code, read again by `reload`; its last answer stays on screen meanwhile. */
function usePlace(which: string) {
  const { value, error } = useRead<Answer>(keys.place(which), () => getPlace(which));
  const reload = () => void refresh(keys.place(which));
  if (!useFilamentCapabilities().printers && value && inPrinter(value.place)) {
    return { answer: null, error: "Place not found.", reload };
  }
  return { answer: value, error: error ? unreadSpools : null, reload };
}

/**
 * One place: My spools for the spools in it, a shelf or cabinet's columns and rows, and its code
 * to print (Figma: Laptop 237:3003, Phone 237:3622; a dryer or printer, 149:2243).
 */
export function OnePlace({ which, search }: { which: string; search: string }) {
  const { answer, error, reload } = usePlace(which);
  const id = answer?.place.code;
  const climate = usePlaceClimate(id ?? null).get(id ?? "");
  const [drying, setDrying] = useState(false);
  const [editing, setEditing] = useState(false);
  const heading = useArrivalFocus<HTMLHeadingElement>(answer !== null);
  // After the heading's focus, so a Code link on Places lands on the code, ready to print.
  useEffect(() => {
    if (answer && window.location.hash === PLACE_CODE) toPlaceCode();
  }, [answer]);
  const view = placeViewFrom(search);
  const grid = answer ? gridOf(answer.place) : null;
  // A saved spot link must not filter the list after the grid is turned off.
  if (!grid) view.spot = null;
  const change: Change = (next, replace = false) =>
    navigate(placeHref(answer?.place.code ?? which) + placeSearch({ ...view, ...next }), replace);
  const back = (
    <Link className="back" href={PLACES}>
      ← Places
    </Link>
  );
  if (!answer) {
    return (
      <>
        {back}
        {error ? <Banner>{error}</Banner> : <p className="quiet">Loading…</p>}
      </>
    );
  }
  const { place, shelf } = answer;
  const all = shelf.groups.flatMap((group) => group.spools);
  return (
    <>
      {back}
      <OnePlaceHeader
        place={place}
        spools={all.length}
        climate={climate}
        heading={heading}
        onEdit={() => setEditing(true)}
        onDry={() => setDrying(true)}
      />
      {/* Reading it again failed: the last answer stays, said to be old. */}
      {error ? <Banner>{error}</Banner> : null}
      {place.kind === "dryer" && <DryerSessions name={place.name} code={place.code} />}
      <dl className="spool-counts">
        <Count label="Spools" value={String(all.length)} />
        <Count label="Filaments" value={String(shelf.groups.length)} />
        <Count label="Filament left" value={kilograms(all.reduce((sum, spool) => sum + spool.remaining_grams, 0))} />
        <Count label="Running low" value={String(shelf.counts.running_low)} tone="low" />
      </dl>
      <Tools name={place.name} view={view} groups={shelf.groups} change={change} />
      <ShowChips show={shownOf(view, grid !== null)} grid={grid !== null} change={change} />
      <Opened view={view} groups={shelf.groups} grid={grid} change={change} />
      {all.length === 0 ? (
        <p className="quiet">Nothing is in {place.name} yet. Move a spool here from its page.</p>
      ) : (
        <Results name={place.name} grid={grid} view={view} groups={shelf.groups} total={all.length} change={change} />
      )}
      {place.kind === "dryer" ? <p className="place-note">Putting a spool in a dryer does not record drying.</p> : null}
      <PlaceCode code={place.code} name={place.path} />
      {editing ? (
        <PlaceDialog
          place={place}
          onSaved={reload}
          onDeleted={() => navigate(PLACES)}
          onClose={() => setEditing(false)}
        />
      ) : null}
      {drying ? (
        <RecordDrying
          dryer={place.code}
          spools={shelf.groups.flatMap((group) =>
            group.spools.map((spool) => ({ code: spool.code, color: spool.color, filament: group.filament })),
          )}
          onSaved={reload}
          onClose={() => setDrying(false)}
        />
      ) : null}
    </>
  );
}
