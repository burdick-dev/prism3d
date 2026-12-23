import { html } from "lit";
import { type PlaceView, placeGroups, shownOf } from "../data/place-view";
import type { Group } from "../data/spools";
import type { Grid } from "../data/spots";
import { spoolGroups } from "../my-spools/group";
import type { Change } from "./detail-filters";
import "./by-filament";
import "./spots-view";

export function results(
  name: string,
  grid: Grid | null,
  view: PlaceView,
  groups: Group[],
  total: number,
  narrow: boolean,
  change: Change,
) {
  const show = shownOf(view, grid !== null);
  const matching = placeGroups(groups, view);
  if (show === "spots" && grid) {
    return html`<filament-place-spots .placeName=${name} .grid=${grid} .spools=${matching.flatMap((group) => group.spools)}
      .narrow=${narrow} .open=${(spot: string) => change({ show: "every", spot })}></filament-place-spots>`;
  }
  if (!matching.length) return html`<p class="quiet">No spool matches. Try another search.</p>`;
  if (show === "every") return spoolGroups(matching, "filament-place-detail");
  return html`<filament-place-filaments .groups=${matching} .total=${total}
    .open=${(filament: string) => change({ filament, show: "every" })}></filament-place-filaments>`;
}
