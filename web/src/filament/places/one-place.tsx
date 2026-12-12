import { useEffect, useRef, useState } from "react";
import { Banner } from "../../ui";
import { Chip } from "../catalog/filters";
import { navigate, useArrivalFocus } from "../data/location";
import { usePlaceClimate } from "../data/place-climate";
import {
  groupKey,
  type PlaceView,
  placeGroups,
  placeSearch,
  placeViewFrom,
  type Show,
  shownOf,
} from "../data/place-view";
import { type OnePlace as Answer, getPlace, kilograms } from "../data/places";
import { type Group, materialsOf } from "../data/spools";
import { type Grid, gridOf } from "../data/spots";
import { useLoad } from "../data/use-catalog";
import { useNarrow } from "../data/use-narrow";
import { unreadSpools } from "../data/use-spools";
import { RecordDrying } from "../drying/record-drying";
import { Link } from "../link";
import { SpoolGroup } from "../my-spools/group";
import { ByFilament } from "./by-filament";
import { OnePlaceHeader } from "./one-place-header";
import { placeHref } from "./place-card";
import { PLACE_CODE, PlaceCode, toPlaceCode } from "./place-code";
import { PlaceDialog } from "./place-form";
import { PLACES } from "./places";
import { SpotsView } from "./spots-view";
import "../my-spools/my-spools.css";
import "./one-place.css";
import "./places.css";

type Change = (next: Partial<PlaceView>, replace?: boolean) => void;

/** One place, read again by `reload`; its last answer stays on screen meanwhile. */
function usePlace(id: string) {
  const [version, setVersion] = useState(0);
  const { value, error } = useLoad<Answer>(`place ${id} ${version}`, () => getPlace(id));
  const last = useRef<Answer | null>(null);
  if (value) last.current = value;
  const answer = value ?? (last.current?.place.id === id ? last.current : null);
  return { answer, error, reload: () => setVersion((v) => v + 1) };
}

/**
 * One place: My spools for the spools in it, a shelf or cabinet's columns and rows, and its code
 * to print (Figma: Laptop 237:3003, Phone 237:3622; a dryer or printer, 149:2243).
 */
export function OnePlace({ id, search }: { id: string; search: string }) {
  const { answer, error, reload } = usePlace(id);
  const climate = usePlaceClimate(id).get(id);
  const [drying, setDrying] = useState(false);
  const [editing, setEditing] = useState(false);
  const heading = useArrivalFocus<HTMLHeadingElement>(answer !== null);
  // After the heading's focus, so a Code link on Places lands on the code, ready to print.
  useEffect(() => {
    if (answer && window.location.hash === PLACE_CODE) toPlaceCode();
  }, [answer]);
  const view = placeViewFrom(search);
  const grid = answer ? gridOf(answer.place) : null;
  const change: Change = (next, replace = false) =>
    navigate(placeHref(id) + placeSearch({ ...view, ...next }, grid !== null), replace);
  const back = (
    <Link className="back" href={PLACES}>
      ← Places
    </Link>
  );
  if (!answer) {
    return (
      <>
        {back}
        {error ? <Banner>{unreadSpools}</Banner> : <p className="quiet">Loading…</p>}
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
      {error ? <Banner>{unreadSpools}</Banner> : null}
      <dl className="spool-counts">
        <Count label="Spools" value={String(all.length)} />
        <Count label="Filaments" value={String(shelf.groups.length)} />
        <Count label="Filament left" value={kilograms(all.reduce((sum, spool) => sum + spool.remaining_grams, 0))} />
        <Count label="Running low" value={String(shelf.counts.running_low)} tone="low" />
      </dl>
      <Tools name={place.name} view={view} groups={shelf.groups} change={change} />
      <ShowChips show={shownOf(view, grid !== null)} grid={grid !== null} change={change} />
      {all.length === 0 ? (
        <p className="quiet">Nothing is in {place.name} yet. Move a spool here from its page.</p>
      ) : (
        <Results name={place.name} grid={grid} view={view} groups={shelf.groups} total={all.length} change={change} />
      )}
      {place.kind === "dryer" ? <p className="place-note">Putting a spool in a dryer does not record drying.</p> : null}
      <PlaceCode id={place.id} name={place.path} />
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
          placeId={place.id}
          spools={shelf.groups.flatMap((group) =>
            group.spools.map((spool) => ({ number: spool.number, color: spool.color, filament: group.filament })),
          )}
          onSaved={reload}
          onClose={() => setDrying(false)}
        />
      ) : null}
    </>
  );
}

/** Find a spool in the place, and its materials. */
function Tools({ name, view, groups, change }: { name: string; view: PlaceView; groups: Group[]; change: Change }) {
  const materials = materialsOf(groups);
  return (
    <div className="spool-tools">
      <input
        className="filament-search"
        type="search"
        aria-label={`Find a spool in ${name}`}
        placeholder={`Find a spool in ${name}`}
        value={view.q}
        onChange={(event) => change({ q: event.target.value }, true)}
      />
      {materials.length > 1 ? (
        // biome-ignore lint/a11y/useSemanticElements: a fieldset's legend cannot sit beside its controls in a row.
        <div className="spool-materials" role="group" aria-label="Material">
          <Chip on={!view.material} onClick={() => change({ material: null })}>
            All materials
          </Chip>
          {materials.map((material) => (
            <Chip key={material} on={view.material === material} onClick={() => change({ material })}>
              {material}
            </Chip>
          ))}
        </div>
      ) : null}
    </div>
  );
}

/** The views: Columns and rows for a shelf or cabinet, one row per filament, and every spool. */
function ShowChips({ show, grid, change }: { show: Show; grid: boolean; change: Change }) {
  const choose = (next: Show) => change({ show: next, filament: null, spot: null });
  return (
    // biome-ignore lint/a11y/useSemanticElements: a fieldset's legend cannot sit beside its controls in a row.
    <div className="spool-view" role="group" aria-label="Show">
      <span>Show</span>
      {grid ? (
        <Chip on={show === "spots"} onClick={() => choose("spots")}>
          Columns and rows
        </Chip>
      ) : null}
      <Chip on={show === "filaments"} onClick={() => choose("filaments")}>
        One row per filament
      </Chip>
      <Chip on={show === "every"} onClick={() => choose("every")}>
        Every spool
      </Chip>
    </div>
  );
}

/** The spools that match, in the view chosen. */
function Results({
  name,
  grid,
  view,
  groups,
  total,
  change,
}: {
  name: string;
  grid: Grid | null;
  view: PlaceView;
  groups: Group[];
  total: number;
  change: Change;
}) {
  const narrow = useNarrow();
  const show = shownOf(view, grid !== null);
  const matching = placeGroups(groups, view);
  if (show === "spots" && grid) {
    const spools = matching.flatMap((group) => group.spools);
    const open = (spot: string) => change({ show: "every", spot });
    return <SpotsView name={name} grid={grid} spools={spools} narrow={narrow} open={open} />;
  }
  if (matching.length === 0) return <p className="quiet">No spool matches. Try another search.</p>;
  if (show === "every") {
    return (
      <div className="spool-groups">
        {matching.map((group) => (
          <SpoolGroup key={groupKey(group)} group={group} />
        ))}
      </div>
    );
  }
  return <ByFilament groups={matching} total={total} open={(filament) => change({ filament, show: "every" })} />;
}

function Count({ label, value, tone }: { label: string; value: string; tone?: string }) {
  return (
    <div>
      <dt>
        {tone ? <span className={`status-dot ${tone}`} aria-hidden="true" /> : null}
        {label}
      </dt>
      <dd>{value}</dd>
    </div>
  );
}
