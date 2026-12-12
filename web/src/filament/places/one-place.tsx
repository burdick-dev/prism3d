import { useEffect, useRef, useState } from "react";
import { Banner } from "../../ui";
import { Chip } from "../catalog/filters";
import { counted } from "../data/format";
import { navigate, useArrivalFocus } from "../data/location";
import { type OnePlace as Answer, filamentRows, getPlace, kilograms } from "../data/places";
import { filtered, type Group, materialsOf, spoolFiltersFrom } from "../data/spools";
import { useLoad } from "../data/use-catalog";
import { unreadSpools } from "../data/use-spools";
import { RecordDrying } from "../drying/record-drying";
import { Link } from "../link";
import { SpoolGroup } from "../my-spools/group";
import { Swatch } from "../swatch";
import { OnePlaceHeader } from "./one-place-header";
import { placeHref } from "./place-card";
import { PLACE_CODE, PlaceCode, toPlaceCode } from "./place-code";
import { PLACES } from "./places";
import "../my-spools/my-spools.css";
import "./one-place.css";
import "./places.css";

/** How many filaments One place lists before Show all. */
const FIRST_ROWS = 8;

/** `filament` is the group a By filament row opened: a filament id, or "unknown". */
type View = { q: string; material: string | null; every: boolean; filament: string | null };

const viewFrom = (search: string): View => ({
  ...spoolFiltersFrom(search),
  every: new URLSearchParams(search).get("view") === "every",
  filament: new URLSearchParams(search).get("filament"),
});

const groupKey = (group: Group) => group.filament?.id ?? "unknown";

function searchOf(view: View): string {
  const params = new URLSearchParams();
  if (view.q.trim()) params.set("q", view.q);
  if (view.material) params.set("material", view.material);
  if (view.every) params.set("view", "every");
  if (view.filament) params.set("filament", view.filament);
  const text = params.toString();
  return text ? `?${text}` : "";
}

/**
 * One place: My spools for the spools in it and in the boxes inside it, and its code to print
 * (Figma: Laptop 149:2243, Phone One place).
 */
/** One place, read again by `reload`; its last answer stays on screen meanwhile. */
function usePlace(id: string) {
  const [version, setVersion] = useState(0);
  const { value, error } = useLoad<Answer>(`place ${id} ${version}`, () => getPlace(id));
  const last = useRef<Answer | null>(null);
  if (value) last.current = value;
  const answer = value ?? (last.current?.place.id === id ? last.current : null);
  return { answer, error, reload: () => setVersion((v) => v + 1) };
}

export function OnePlace({ id, search }: { id: string; search: string }) {
  const { answer, error, reload } = usePlace(id);
  const [drying, setDrying] = useState(false);
  const heading = useArrivalFocus<HTMLHeadingElement>(answer !== null);
  // After the heading's focus, so a Code link on Places lands on the code, ready to print.
  useEffect(() => {
    if (answer && window.location.hash === PLACE_CODE) toPlaceCode();
  }, [answer]);
  const view = viewFrom(search);
  const change = (next: Partial<View>, replace = false) =>
    navigate(placeHref(id) + searchOf({ ...view, ...next }), replace);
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
  const groups = filtered(
    shelf.groups.filter((group) => !view.filament || groupKey(group) === view.filament),
    { q: view.q, material: view.material, low: false, used: false },
  );
  const materials = materialsOf(shelf.groups);
  return (
    <>
      {back}
      <OnePlaceHeader place={place} spools={all.length} heading={heading} onDry={() => setDrying(true)} />
      {/* Reading it again failed: the last answer stays, said to be old. */}
      {error ? <Banner>{unreadSpools}</Banner> : null}
      <dl className="spool-counts">
        <Count label="Spools" value={String(all.length)} />
        <Count label="Filaments" value={String(shelf.groups.length)} />
        <Count label="Filament left" value={kilograms(all.reduce((sum, spool) => sum + spool.remaining_grams, 0))} />
        <Count label="Running low" value={String(shelf.counts.running_low)} tone="low" />
      </dl>
      <div className="spool-tools">
        <input
          className="filament-search"
          type="search"
          aria-label={`Find a spool in ${place.name}`}
          placeholder={`Find a spool in ${place.name}`}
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
      {/* biome-ignore lint/a11y/useSemanticElements: a fieldset's legend cannot sit beside its controls in a row. */}
      <div className="spool-view" role="group" aria-label="Show">
        <span>Show</span>
        <Chip on={!view.every} onClick={() => change({ every: false, filament: null })}>
          One row per filament
        </Chip>
        <Chip on={view.every} onClick={() => change({ every: true })}>
          Every spool
        </Chip>
      </div>
      {all.length === 0 ? (
        <p className="quiet">Nothing is in {place.name} yet. Move a spool here from its page.</p>
      ) : null}
      {all.length > 0 && groups.length === 0 ? <p className="quiet">No spool matches. Try another search.</p> : null}
      {view.every ? (
        <div className="spool-groups">
          {groups.map((group) => (
            <SpoolGroup key={groupKey(group)} group={group} />
          ))}
        </div>
      ) : groups.length ? (
        <ByFilament groups={groups} total={all.length} open={(filament) => change({ filament, every: true })} />
      ) : null}
      {place.kind === "dryer" ? <p className="place-note">Putting a spool in a dryer does not record drying.</p> : null}
      <PlaceCode id={place.id} name={place.path} />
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

/** By filament: one row per filament with its colors; a row opens its spools. */
function ByFilament({ groups, total, open }: { groups: Group[]; total: number; open: (filament: string) => void }) {
  const [everything, setEverything] = useState(false);
  const rows = filamentRows(groups);
  const shown = everything ? rows : rows.slice(0, FIRST_ROWS);
  const spools = shown.reduce((sum, row) => sum + row.spools, 0);
  return (
    <section className="place-card by-filament" aria-labelledby="by-filament">
      <header className="place-head">
        <div>
          <h2 id="by-filament">By filament</h2>
          <p>One row per filament with its colors. Open a row to see its spools.</p>
        </div>
        <p>{counted(rows.length, "filament", "filaments")}</p>
      </header>
      <ul>
        {shown.map((row) => (
          <li key={row.key}>
            <button type="button" onClick={() => open(row.key)}>
              <span className="place-swatches" aria-hidden="true">
                {row.colors.slice(0, 5).map((color) => (
                  <Swatch key={color.id} hex={color.hex} hexes={color.hexes} size={20} />
                ))}
                {row.colors.length > 5 ? <small>+{row.colors.length - 5}</small> : null}
              </span>
              <span className="by-filament-name">
                <strong>{row.name}</strong>
                <small>{row.detail}</small>
              </span>
              {row.low ? <span className="by-filament-low">{row.low} low</span> : null}
              <span aria-hidden="true">›</span>
            </button>
          </li>
        ))}
      </ul>
      {rows.length > shown.length ? (
        <footer>
          <p>
            Showing {shown.length} of {rows.length} filaments · {spools} of {total} spools
          </p>
          <button type="button" className="text-link" onClick={() => setEverything(true)}>
            Show all →
          </button>
        </footer>
      ) : null}
    </section>
  );
}
