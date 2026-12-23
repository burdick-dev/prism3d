import type { ReadValue } from "@prism3d/shared/runtime";
import { html, LitElement, nothing } from "lit";
import { createRef, ref } from "lit/directives/ref.js";
import type { Target } from "../../data/assignment";
import { focusArrival } from "../../data/location";
import type { PlaceCard, Places } from "../../data/places";
import { type Layout, layout } from "../../data/printer-places";
import { sections, stockChange } from "../../frame";
import { access, capabilities } from "../../host";
import type { Former } from "../../places/assign-spool";
import { storageCard } from "../../places/place-card";
import { PlacesResource } from "../../places/places-resource";
import { printersColumn } from "../../places/printer-card";
import { banner, NarrowViewport } from "../../ui";
import "../../drying/record-drying";
import "../../places/assign-spool";
import "../../places/edit-order";
import "../../places/not-placed";
import "../../places/place-form";
import "../../places/reusable-card";
import "./controls.css";
import "./dialog.css";
import "./places.css";
import "./printer.css";
import "../../drying/places.css";

type Dialog =
  | { kind: "form"; place: PlaceCard | null }
  | { kind: "dry"; place: PlaceCard }
  | { kind: "assign"; target: Target }
  | { kind: "former"; former: Former };

export const element = class FilamentPlaces extends LitElement {
  private readonly heading = createRef<HTMLHeadingElement>();
  private readonly inventory = new PlacesResource(this);
  private readonly viewport = new NarrowViewport(this);
  private dialog: Dialog | null = null;
  private ordering = false;

  protected override createRenderRoot() {
    return this;
  }

  protected override updated() {
    if (this.heading.value) focusArrival(this.heading.value);
  }

  private open(dialog: Dialog | null) {
    this.dialog = dialog;
    this.requestUpdate();
  }

  private order(editing: boolean) {
    this.ordering = editing;
    this.requestUpdate();
  }

  protected override render() {
    const { value, error } = this.inventory.reading;
    const arranged = layout(value?.places ?? []);
    const status = this.inventory.value?.status;
    return html`${this.header(arranged.storage.length > 1)}
      ${sections("Places")}
      ${
        error
          ? banner(
              value
                ? "Your spools could not be refreshed. The places shown may be out of date."
                : "Your spools could not be read. Reload the page to try again.",
            )
          : nothing
      }
      ${value ? this.columns(value, arranged) : nothing}
      ${!value && !error ? this.emptyRead(status) : nothing}
      ${this.dialog && access().role !== "guest" ? this.dialogContent(this.dialog) : nothing}`;
  }

  private emptyRead(status: ReadValue<Places>["status"] | undefined) {
    const text =
      status === "signed-out"
        ? "Sign in to see your places."
        : status === "not-installed"
          ? "Filament is not installed."
          : "Loading…";
    return html`<p class="quiet" role="status">${text}</p>`;
  }

  private header(canOrder: boolean) {
    const narrow = this.viewport.value;
    const detail = capabilities().printers
      ? "Where every spool is: shelves, cabinets, dryers, AMS units and printers."
      : "Where every spool is: shelves, cabinets and dryers.";
    return html`<header class="filament-places-header filament-header spools-header">
      <div><h1 ${ref(this.heading)} tabindex="-1">Filament</h1>${narrow ? nothing : html`<p class="filament-places-header-note">${detail}</p>`}</div>
      ${stockChange(html`<div class="filament-places-actions places-actions">
        ${
          !narrow && canOrder
            ? html`<button type="button" class="filament-inventory-pill pill secondary" @click=${() => this.order(true)}>
          Edit order
        </button>`
            : nothing
        }
        <button type="button" class="filament-inventory-pill pill primary" @click=${() => this.open({ kind: "form", place: null })}>
          ${narrow ? "+ Place" : "Add a place"}
        </button>
      </div>`)}
    </header>`;
  }

  private columns(answer: Places, { storage, printers, detached }: Layout) {
    const printing = printers.length > 0 || detached.length > 0;
    const narrow = this.viewport.value;
    const editable = access().role !== "guest";
    return html`<div class=${`filament-places-columns places-columns${printing ? "" : " single"}`}>
      <div class="filament-places-column places-column">
        <h2 class="filament-places-label places-label">Storage</h2>
        ${
          this.ordering && editable
            ? html`<filament-edit-place-order .places=${storage} .onClose=${() => this.order(false)}>
        </filament-edit-place-order>`
            : storage.map((place) => this.storage(place, editable))
        }
        <filament-places-holding .spools=${answer.not_placed}></filament-places-holding>
        ${narrow ? nothing : html`<filament-places-reusable></filament-places-reusable>`}
      </div>
      ${
        printing
          ? printersColumn(printers, detached, narrow, {
              assign: editable ? (target) => this.open({ kind: "assign", target }) : undefined,
              rename: (place) => this.open({ kind: "form", place }),
              move: (place, spool) => this.open({ kind: "former", former: { place, spool } }),
            })
          : nothing
      }
      ${narrow ? html`<filament-places-reusable></filament-places-reusable>` : nothing}
    </div>`;
  }

  private storage(place: PlaceCard, editable: boolean) {
    return storageCard(
      place,
      this.viewport.value,
      () => this.open({ kind: "form", place }),
      () => this.open({ kind: "dry", place }),
      editable ? () => this.open({ kind: "assign", target: { place, position: null } }) : undefined,
    );
  }

  private dialogContent(dialog: Dialog) {
    const close = () => this.open(null);
    switch (dialog.kind) {
      case "form":
        return html`<filament-place-form .place=${dialog.place} .onClose=${close}></filament-place-form>`;
      case "dry":
        return html`<filament-record-drying .dryer=${dialog.place.code} .spools=${dialog.place.spools} .onClose=${close}>
        </filament-record-drying>`;
      case "assign":
        return html`<filament-assign-spool .target=${dialog.target} .onClose=${close}></filament-assign-spool>`;
      case "former":
        return html`<filament-assign-spool .former=${dialog.former} .onClose=${close}></filament-assign-spool>`;
      default: {
        const unreachable: never = dialog;
        return unreachable;
      }
    }
  }
};
