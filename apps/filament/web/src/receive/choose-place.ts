import { html, nothing, type TemplateResult } from "lit";
import type { PlaceCard } from "../data/places";
import { gridOf } from "../data/spots";
import { link } from "../link";
import { placeRadios } from "../spool-page/move";
import { positionPicker, spotPicker } from "../spool-page/spot-picker";
import { banner } from "../ui";
import { destinationOf, type Spot, startingSpot } from "./spot-choice";

type Choice = {
  title: string;
  single: boolean;
  unread: boolean;
  places: PlaceCard[];
  spot: Spot;
  onSpot: (spot: Spot) => void;
  back: string;
  onContinue: () => void;
  aside: TemplateResult | typeof nothing;
  radioName: string;
  scope: "filament-invoice" | "filament-receive";
};

/** Choosing a place stores nothing; Continue goes on to confirm. */
export function choosePlace(choice: Choice) {
  const { title, unread, places, spot, onSpot, back, onContinue, aside, radioName, scope } = choice;
  const target = places.find((place) => place.code === spot.place);
  return html`<div class=${`${scope}-columns`}>
    <section class=${`${scope}-card`} aria-label=${title}>
      <h2 class=${`${scope}-title`}>${title}</h2>
      ${placeRadios({ places, chosen: spot.place, choose: (place) => onSpot(startingSpot(place)), name: radioName, scope })}
      ${unread ? banner("The places could not be read. Reload the page to try again.", "places-unread") : nothing}
      ${target ? spots(target, choice) : nothing}
      <div class=${`${scope}-actions`}>
        <button type="button" class=${`pill primary filament-inventory-pill ${scope}-action`} ?disabled=${!destinationOf(places, spot)} @click=${onContinue}>
          Continue
        </button>
        ${link(back, "Cancel", { className: `pill secondary ${scope}-action` })}
      </div>
    </section>
    ${aside}
  </div>`;
}

function spots(target: PlaceCard, { single, spot, onSpot, scope }: Choice) {
  const grid = gridOf(target);
  if (grid) {
    return spotPicker({
      scope,
      name: target.name,
      grid,
      column: spot.column,
      row: spot.row,
      note: null,
      onColumn: (column) => onSpot({ ...spot, column }),
      onRow: (row) => onSpot({ ...spot, row }),
    });
  }
  if (!single || target.kind !== "ams" || !target.positions) return nothing;
  return positionPicker({
    scope,
    name: target.name,
    count: target.positions,
    position: spot.position,
    onPosition: (position) => onSpot({ ...spot, position }),
  });
}
