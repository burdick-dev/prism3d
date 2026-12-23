import { ResourceController, runtimeFor } from "@prism3d/shared/runtime";
import { html, LitElement, nothing } from "lit";
import { keyed } from "lit/directives/keyed.js";
import { createRef } from "lit/directives/ref.js";
import { focusArrival, navigate } from "../../data/location";
import { placeSearch, placeViewFrom, shownOf } from "../../data/place-view";
import { getPlace, kilograms, type OnePlace } from "../../data/places";
import { inPrinter } from "../../data/printer-places";
import { keys, readValue, resource } from "../../data/query";
import { gridOf } from "../../data/spots";
import { access, capabilities } from "../../host";
import { link } from "../../link";
import { SpoolGroupLayout } from "../../my-spools/group-layout";
import { type Change, openedChip, showChoices, tools } from "../../places/detail-filters";
import { detailHeader } from "../../places/detail-header";
import { results } from "../../places/detail-results";
import { PLACES, placeHref } from "../../places/place-card";
import { PLACE_CODE, placeCode } from "../../places/place-code";
import { banner, NarrowViewport } from "../../ui";
import "../../drying/dryer-sessions";
import "../../drying/record-drying";
import "../../places/assign-spool";
import "../../places/place-form";
import "./controls.css";
import "./dialog.css";
import "./place-detail.css";
import "./groups.css";
import "../../drying/detail.css";

export const element = class FilamentPlaceDetail extends LitElement {
  static override properties = { recordId: { attribute: "record-id" }, search: { type: String } };
  declare recordId: string | undefined;
  declare search: string | undefined;
  private readonly place = new ResourceController<OnePlace>(this);
  private readonly heading = createRef<HTMLHeadingElement>();
  private readonly print = createRef<HTMLAnchorElement>();
  private readonly viewport = new NarrowViewport(this);
  private codeArrival: string | undefined;
  private dialog: "edit" | "dry" | null = null;

  constructor() {
    super();
    new SpoolGroupLayout(this);
  }

  protected override createRenderRoot() {
    return this;
  }

  protected override willUpdate(changes: ReadonlyMap<PropertyKey, unknown>) {
    if (!changes.has("recordId")) return;
    this.dialog = null;
    this.codeArrival = undefined;
    const code = this.recordId?.trim().toUpperCase();
    this.place.use(
      code ? runtimeFor(this.ownerDocument) : undefined,
      code ? resource(keys.place(code), (context) => getPlace(code, context)) : undefined,
    );
  }

  protected override updated() {
    if (this.heading.value) focusArrival(this.heading.value);
    // A Code link on Places lands on the print link after the heading has taken arrival focus.
    if (this.print.value && this.codeArrival !== this.recordId && window.location.hash === PLACE_CODE) {
      this.codeArrival = this.recordId;
      this.toCode();
    }
  }

  private toCode() {
    const print = this.print.value;
    print?.scrollIntoView?.({ block: "center" });
    print?.focus();
  }

  private open(dialog: typeof this.dialog) {
    this.dialog = dialog;
    this.requestUpdate();
  }

  protected override render() {
    const { value, error } = readValue(this.place.value);
    const hidden = value && inPrinter(value.place) && !capabilities().printers;
    return html`${link(PLACES, "← Places", { className: "back" })}
      ${value && !hidden ? keyed(value.place.code, this.content(value, !!error)) : this.emptyRead(!!hidden, !!error)}`;
  }

  private emptyRead(hidden: boolean, failed: boolean) {
    if (hidden || !this.recordId) return banner("Place not found.");
    if (failed) return banner("Your spools could not be read. Reload the page to try again.");
    const status = this.place.value?.status;
    const text =
      status === "signed-out"
        ? "Sign in to see this place."
        : status === "not-installed"
          ? "Filament is not installed."
          : "Loading…";
    return html`<p class="quiet" role="status">${text}</p>`;
  }

  private content(answer: OnePlace, failed: boolean) {
    const { place, shelf } = answer;
    const spools = shelf.groups.flatMap((group) => group.spools);
    const grid = gridOf(place);
    const view = placeViewFrom(this.search ?? "");
    // A saved spot link must not filter the list after the grid is turned off.
    if (!grid) view.spot = null;
    const change: Change = (next, replace) =>
      navigate(placeHref(place.code) + placeSearch({ ...view, ...next }), replace);
    const dryer = place.kind === "dryer";
    return html`${detailHeader(place, spools.length, this.heading, {
      code: () => this.toCode(),
      edit: () => this.open("edit"),
      dry: () => this.open("dry"),
    })}
    ${failed ? banner("Your spools could not be refreshed. The place shown may be out of date.") : nothing}
    ${dryer ? html`<filament-dryer-sessions .name=${place.name} .code=${place.code}></filament-dryer-sessions>` : nothing}
    ${counts(shelf, spools)}
    ${tools(place.name, view, shelf.groups, change)}
    ${showChoices(shownOf(view, grid !== null), grid !== null, change)}
    ${openedChip(view, shelf.groups, grid, change)}
    ${
      spools.length
        ? results(place.name, grid, view, shelf.groups, spools.length, this.viewport.value, change)
        : html`<p class="quiet">Nothing is in ${place.name} yet. Move a spool here from its page.</p>`
    }
    ${dryer ? html`<p class="filament-place-detail-note place-note">Putting a spool in a dryer does not record drying.</p>` : nothing}
    ${placeCode(place.code, place.path, this.print)}
    ${access().role !== "guest" ? this.editor(answer) : nothing}`;
  }

  private editor({ place, shelf }: OnePlace) {
    const close = () => this.open(null);
    if (this.dialog === "edit") {
      return html`<filament-place-form .place=${place} .onDeleted=${() => navigate(PLACES)} .onClose=${close}>
      </filament-place-form>`;
    }
    if (this.dialog === "dry") {
      const spools = shelf.groups.flatMap(({ filament, spools }) =>
        spools.map(({ code, color }) => ({ code, color, filament })),
      );
      return html`<filament-record-drying .dryer=${place.code} .spools=${spools} .onClose=${close}></filament-record-drying>`;
    }
    return nothing;
  }
};

function counts(shelf: OnePlace["shelf"], spools: readonly { remaining_grams: number }[]) {
  return html`<dl class="filament-place-detail-counts spool-counts">
    ${count("Spools", spools.length)}
    ${count("Filaments", shelf.groups.length)}
    ${count("Filament left", kilograms(spools.reduce((sum, spool) => sum + spool.remaining_grams, 0)))}
    ${count("Running low", shelf.counts.running_low, true)}
  </dl>`;
}

function count(label: string, value: string | number, low = false) {
  return html`<div class="filament-place-detail-count">
    <dt class="filament-place-detail-count-label">${low ? html`<span class="filament-place-detail-low-dot status-dot low" aria-hidden="true"></span>` : nothing}${label}</dt>
    <dd class="filament-place-detail-count-value">${value}</dd>
  </div>`;
}
