import { ResourceController, runtimeFor } from "@prism3d/shared/runtime";
import { html, LitElement, nothing } from "lit";
import { grams } from "../data/format";
import { stalePlacement } from "../data/placement-review";
import { getPlaces, type PlaceCard, type Places, whereLines } from "../data/places";
import { inPrinter, layout, moveDetail as printerDetail } from "../data/printer-places";
import { keys, readValue, resource } from "../data/query";
import { returnSpool } from "../data/spool-changes";
import { nameOf } from "../data/spool-names";
import { HOLDING, type Spool } from "../data/spools";
import { type Grid, gridOf, kindParts, spotWords } from "../data/spots";
import { capabilities } from "../host";
import { spoolDialog } from "./dialog";
import { loading, problem, spoolId, taskProblem } from "./markup";
import { type Destination, moveDestination, reviewDestination, startingSpot } from "./move-destination";
import { positionPicker, spotPicker } from "./spot-picker";
import { Task } from "./task";

function placeOptions(places: readonly PlaceCard[]) {
  const { storage, printers, detached } = layout([...places]);
  const printed = [
    ...printers.flatMap((group) => [...group.units, ...group.holders]),
    ...detached.filter((place) => place.kind === "ams"),
  ];
  return [
    ...storage.map((place) => ({ place, detail: kindParts({ ...place, dehumidifier: false }).join(" · ") })),
    ...printed.map((place) => ({ place, detail: printerDetail(place) })),
    { place: null, detail: null },
  ];
}

type Radios = {
  places: readonly PlaceCard[];
  chosen: string | null;
  choose: (code: string | null) => void;
  name?: string;
  scope?: string;
};

/** Receive and arrived invoices use the same place order and Holding option as Move. */
export function placeRadios({ places, chosen, choose, name = "place", scope = "filament-spool-detail" }: Radios) {
  return html`<fieldset class="reusable-spools ${scope}-reusable-spools">
    <legend class="filament-inventory-visually-hidden">Places</legend>
    ${placeOptions(places).map(
      ({ place, detail }) => html`<label class="reusable-option ${scope}-reusable-option">
      <input type="radio" class=${`${scope}-radio`} name=${name} value=${place?.code ?? ""} .checked=${chosen === (place?.code ?? null)}
        @change=${() => choose(place?.code ?? null)}>
      <span class=${`${scope}-reusable-name`}><strong>${place?.name ?? HOLDING}</strong>
        ${detail ? html`<small class=${`${scope}-note`}>${detail}</small>` : nothing}</span>
    </label>`,
    )}
  </fieldset>`;
}

function homeNote(spool: Spool, grid: Grid, place: string) {
  const home = spool.home;
  if (!home || home.code !== place) return null;
  if (home.row === null) return `Its home is ${home.path}.`;
  return `${spotWords(grid, home.column ?? 1, home.row)} is its home.`;
}

function moveDetail(spool: Spool) {
  const filament = spool.filament ? `${spool.filament.brand} ${spool.filament.name}` : null;
  const home = whereLines(spool, capabilities().printers).home;
  return [
    filament,
    grams(spool.remaining_grams),
    `in ${spool.place?.path ?? HOLDING}`,
    home ? `its home is ${home}` : null,
  ]
    .filter(Boolean)
    .join(" · ");
}

function available(places: Places | null) {
  const all = places?.places ?? [];
  return capabilities().printers ? all : all.filter((place) => !inPrinter(place));
}

class MoveSpool extends LitElement {
  static override properties = {
    spool: { attribute: false },
    onClose: { attribute: false },
    onMoved: { attribute: false },
  };
  declare spool: Spool;
  declare onClose: () => void;
  declare onMoved: () => void;
  private destination: Destination | null = null;
  private readonly places = new ResourceController<Places>(this);
  private readonly task = new Task(this);
  private readonly name = spoolId();

  protected override createRenderRoot() {
    return this;
  }

  protected override willUpdate(changes: ReadonlyMap<PropertyKey, unknown>) {
    if (this.destination === null) this.destination = startingSpot(this.spool, this.spool.place?.code ?? null);
    if (changes.has("spool") && !changes.get("spool")) {
      this.places.use(runtimeFor(this.ownerDocument), resource(keys.places, getPlaces));
    }
  }

  protected override render() {
    const choice = this.destination;
    if (!choice) return nothing;
    const { value, error } = readValue(this.places.value);
    const places = available(value);
    const target = places.find((place) => place.code === choice.place);
    return spoolDialog({
      title: `Move spool ${nameOf(this.spool)}`,
      detail: moveDetail(this.spool),
      className: "put-on move-spool",
      onClose: this.close,
      body: html`<form class="spool-form filament-spool-detail-form" @submit=${this.submit} novalidate>
        ${!value && !error ? loading() : nothing}
        ${placeRadios({
          places,
          chosen: choice.place,
          choose: (code) =>
            this.change(
              reviewDestination(
                startingSpot(this.spool, code),
                places.find(({ code: id }) => id === code),
              ),
            ),
          name: this.name,
        })}
        ${error ? problem(value ? "The places may be out of date." : "The places could not be read. Reload the page to try again.") : nothing}
        ${target ? this.spot(target, choice) : nothing}
        ${taskProblem(this.task)}
        ${this.actions(!value && choice.place !== null)}
      </form>`,
    });
  }

  private spot(target: PlaceCard, choice: Destination) {
    const grid = gridOf(target);
    if (grid)
      return spotPicker({
        name: target.name,
        grid,
        column: choice.column,
        row: choice.row,
        note: homeNote(this.spool, grid, target.code),
        onColumn: (column) => this.change({ ...choice, column }),
        onRow: (row) => this.change({ ...choice, row }),
      });
    if (target.kind === "ams" && target.positions)
      return positionPicker({
        name: target.name,
        count: target.positions,
        position: choice.position,
        onPosition: (position) => this.change(reviewDestination({ ...choice, position }, target)),
      });
    return nothing;
  }

  private actions(unavailable: boolean) {
    const { spool, task } = this;
    const home = whereLines(spool, capabilities().printers).home;
    const blocked = task.busy || unavailable || task.error?.code === stalePlacement;
    return html`<div class="spool-actions filament-spool-detail-actions">
      ${
        home
          ? html`<button type="button" class="pill secondary move-home filament-spool-detail-pill filament-spool-detail-move-home" ?disabled=${task.busy}
        @click=${this.goHome}>Return to its home</button>`
          : nothing
      }
      <button type="button" class="pill secondary filament-spool-detail-pill" ?disabled=${task.busy} @click=${this.close}>Cancel</button>
      <button type="submit" class="pill primary filament-spool-detail-pill" ?disabled=${blocked}>${task.busy ? "Moving…" : "Move"}</button>
    </div>`;
  }

  private readonly close = () => {
    if (!this.task.busy) this.onClose();
  };
  private readonly done = () => {
    this.onMoved();
    this.onClose();
  };
  private readonly goHome = () => {
    void this.task.run(() => returnSpool(this.spool.code), this.done);
  };

  private change(destination: Destination) {
    if (this.task.busy) return;
    this.task.reset();
    this.destination = destination;
    this.requestUpdate();
  }

  private readonly submit = (event: SubmitEvent) => {
    event.preventDefault();
    const choice = this.destination;
    if (!choice || this.task.error?.code === stalePlacement) return;
    const { value } = readValue(this.places.value);
    const initial = startingSpot(this.spool, this.spool.place?.code ?? null);
    if (
      choice.place === initial.place &&
      choice.column === initial.column &&
      choice.row === initial.row &&
      choice.position === initial.position
    )
      return this.close();
    void this.task.run(() => moveDestination(this.spool.code, choice, available(value)), this.done);
  };
}

customElements.define("filament-detail-move", MoveSpool);

export function moveDialog(spool: Spool, onClose: () => void, onMoved: () => void) {
  return html`<filament-detail-move .spool=${spool} .onClose=${onClose} .onMoved=${onMoved}></filament-detail-move>`;
}
