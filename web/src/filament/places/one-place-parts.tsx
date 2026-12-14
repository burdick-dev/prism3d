import { Chip } from "../catalog/filters";
import { groupKey, type PlaceView, placeGroups, type Show, shownOf } from "../data/place-view";
import { filamentRows } from "../data/places";
import { materialsOf } from "../data/spool-filters";
import type { Group } from "../data/spools";
import { type Grid, spotWords } from "../data/spots";
import { useNarrow } from "../data/use-narrow";
import { SpoolGroup } from "../my-spools/group";
import { ByFilament } from "./by-filament";
import { SpotsView } from "./spots-view";

export type Change = (next: Partial<PlaceView>, replace?: boolean) => void;

/** Find a spool in the place, and its materials. */
export function Tools({
  name,
  view,
  groups,
  change,
}: {
  name: string;
  view: PlaceView;
  groups: Group[];
  change: Change;
}) {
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
export function ShowChips({ show, grid, change }: { show: Show; grid: boolean; change: Change }) {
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

/** What a By filament row or a spot opened, as a chip that goes back to the view it came from. */
function openedOf(view: PlaceView, groups: Group[], grid: Grid | null) {
  if (view.filament) {
    const row = filamentRows(groups.filter((group) => groupKey(group) === view.filament))[0];
    return { name: row?.name ?? "A filament no longer here", back: { filament: null, show: "filaments" as Show } };
  }
  if (!view.spot || !grid) return null;
  const back = { spot: null, show: "spots" as Show };
  if (view.spot === "none") return { name: "No spot yet", back };
  const [column, row] = view.spot.split("-").map(Number);
  return column && row ? { name: spotWords(grid, column, row), back } : null;
}

/** The filament or spot the list is narrowed to, so it is plain why only those spools show. */
export function Opened({
  view,
  groups,
  grid,
  change,
}: {
  view: PlaceView;
  groups: Group[];
  grid: Grid | null;
  change: Change;
}) {
  const opened = openedOf(view, groups, grid);
  if (!opened) return null;
  return (
    // biome-ignore lint/a11y/useSemanticElements: a fieldset's legend cannot sit beside its controls in a row.
    <div className="spool-view" role="group" aria-label="Only">
      <span>Only</span>
      <button
        type="button"
        className="chip on"
        aria-label={`${opened.name}, show all again`}
        onClick={() => change(opened.back)}
      >
        {opened.name} <span aria-hidden="true">×</span>
      </button>
    </div>
  );
}

/** The spools that match, in the view chosen. */
export function Results({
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

export function Count({ label, value, tone }: { label: string; value: string; tone?: string }) {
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
