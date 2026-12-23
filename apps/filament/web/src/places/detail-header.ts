import { html, nothing } from "lit";
import { type Ref, ref } from "lit/directives/ref.js";
import { shortDay } from "../data/drying";
import { counted } from "../data/format";
import type { OnePlace } from "../data/places";
import { kindParts } from "../data/spots";
import { stockChange } from "../frame";
import { access } from "../host";
import { placeClimate } from "./climate";
import "../drying/manage-dryer";

type Actions = { edit: () => void; dry: () => void; code: () => void };

export function detailHeader(
  place: OnePlace["place"],
  spools: number,
  heading: Ref<HTMLHeadingElement>,
  actions: Actions,
) {
  const summary = [...kindParts(place), counted(spools, "spool", "spools")];
  if (place.last_dried) summary.push(`last dried ${shortDay(place.last_dried)}`);
  return html`<header class="filament-place-detail-header filament-header spools-header one-place-header">
    <div><h1 ${ref(heading)} tabindex="-1">${place.path}</h1><p class="filament-place-detail-header-note">${summary.join(" · ")}</p>
      ${placeClimate(place.code, "filament-place-detail")}
    </div>
    <div class="filament-place-detail-actions places-actions">
      <button type="button" class="filament-inventory-pill pill secondary" @click=${actions.code}>Place code</button>
      ${stockChange(html`
        ${
          place.kind === "external"
            ? nothing
            : html`<button type="button" class="filament-inventory-pill pill secondary" @click=${actions.edit}>
          ${place.kind === "ams" ? "Rename" : "Edit"}
        </button>`
        }
        ${place.kind === "dryer" ? dryingAction(place, actions.dry) : nothing}`)}
    </div>
  </header>`;
}

function dryingAction({ code, name }: OnePlace["place"], dry: () => void) {
  if (access().role === "admin") {
    return html`<filament-manage-dryer .code=${code} .name=${name} .onDry=${dry}></filament-manage-dryer>`;
  }
  return html`<button type="button" class="filament-inventory-pill pill secondary" @click=${dry}>Record drying</button>`;
}
