import { html, LitElement, nothing } from "lit";
import { keyed } from "lit/directives/keyed.js";
import { live } from "lit/directives/live.js";
import { type Choice, changed, choices, destination, type Target } from "../data/assignment";
import { stalePlacement } from "../data/placement-review";
import { type Chip, chipText, type PlaceCard, type Places } from "../data/places";
import { manualHolder } from "../data/printer-places";
import { listedText } from "../data/spool-names";
import { spoolDialog } from "../spool-page/dialog";
import { Task } from "../spool-page/task";
import { banner } from "../ui";
import { AssignmentConfirmation } from "./assign-confirm";
import { dialogScope } from "./dialog-scope";
import { chipLabel } from "./place-grid";
import { PlacesResource } from "./places-resource";

export type Former = { place: PlaceCard; spool: Chip };

/** One picker for a dryer, a printer position, or a spool still on a former holder. */
class AssignSpool extends LitElement {
  static override properties = {
    target: { attribute: false },
    former: { attribute: false },
    onClose: { attribute: false },
  };
  declare target: Target | undefined;
  declare former: Former | undefined;
  declare onClose: (() => void) | undefined;
  private readonly places = new PlacesResource(this);
  private readonly task = new Task(this);
  private query = "";
  private confirmation: AssignmentConfirmation | null = null;

  protected override createRenderRoot() {
    return this;
  }

  protected override willUpdate(changes: ReadonlyMap<PropertyKey, unknown>) {
    if (changes.has("target") || changes.has("former")) {
      this.query = "";
      this.confirmation = null;
      this.task.reset();
    }
  }

  private close = () => {
    if (this.isConnected) this.onClose?.();
  };

  private choose(target: Target, choice: Choice) {
    if (this.task.error?.code !== stalePlacement) this.task.reset();
    this.confirmation = new AssignmentConfirmation(target, choice, () => this.requestUpdate(), this.close, this.task);
    this.requestUpdate();
  }

  protected override render() {
    if (!this.target && !this.former) return nothing;
    const { value, error } = this.places.reading;
    if (!value)
      return spoolDialog({
        title: this.target ? introduction(this.target).title : "Move to a printer",
        detail: "Choose a spool or holder.",
        scope: dialogScope(this),
        onClose: this.close,
        body: html`${error ? banner("Spools could not be read. Reopen to try again.") : html`<p role="status">Loading…</p>`}
        ${this.cancel()}`,
      });
    if (this.confirmation)
      return keyed(
        "confirm",
        this.confirmation.render(
          !!error || this.stale(this.confirmation, value),
          () => {
            this.confirmation = null;
            this.requestUpdate();
          },
          this.close,
          dialogScope(this),
        ),
      );
    if (this.former) return keyed("holders", this.pickHolder(this.former, value));
    return this.target ? keyed("spools", this.pickSpool(this.target, value)) : nothing;
  }

  private stale({ target, choice }: AssignmentConfirmation, places: Places) {
    if (this.former) {
      const old = places.places.find(({ code }) => code === this.former?.place.code);
      return changed(target, manualHolders(places)) || !old?.spools.some(({ id }) => id === choice.chip.id);
    }
    return (
      changed(target, places.places) ||
      !choices(places, target, this.query).some(({ chip, from }) => chip.id === choice.chip.id && from === choice.from)
    );
  }

  private pickSpool(target: Target, places: Places) {
    const shown = choices(places, target, this.query);
    const scope = dialogScope(this);
    return spoolDialog({
      ...introduction(target),
      scope,
      onClose: this.close,
      body: html`<div class="${scope}-form spool-form">
        <input type="search" class=${`${scope}-input`} aria-label="Find a spool" placeholder="Find a spool" .value=${live(this.query)}
          @input=${(event: Event) => {
            if (event.target instanceof HTMLInputElement) this.query = event.target.value;
            this.requestUpdate();
          }} />
      </div>
      <div class="filament-places-chips filament-places-assign-results filament-place-detail-assign-results place-chips assign-results">
        ${shown.map(
          (
            choice,
          ) => html`<button type="button" class="filament-places-chip filament-places-assign-chip filament-place-detail-assign-chip place-chip"
          @click=${() => this.choose(target, choice)}>
          ${chipLabel(choice.chip, `${chipText(choice.chip).detail} · ${choice.from}`)}
        </button>`,
        )}
        ${!shown.length ? html`<p class="place-note">No matching spools.</p>` : nothing}
      </div>${this.cancel()}`,
    });
  }

  private pickHolder({ place, spool }: Former, places: Places) {
    const holders = manualHolders(places);
    const choice = { chip: spool, from: `${place.name} (former holder)`, fromPlace: place.code };
    return spoolDialog({
      title: `Move ${listedText(spool.color?.name, spool.code)} to a printer`,
      detail:
        "Choose the holder the spool is on now. Only printers whose holders you set by hand are listed. Nothing is sent to the printer.",
      scope: dialogScope(this),
      onClose: this.close,
      body: html`<div class="filament-places-chips filament-places-assign-results place-chips assign-results">
        ${holders.map(
          (holder) => html`<button type="button" class="filament-places-chip filament-places-assign-chip place-chip"
          @click=${() => this.choose({ place: holder, position: null }, choice)}>
          <span class="filament-places-chip-label"><strong class="filament-places-chip-name">${holder.name}</strong>
            <small class="filament-places-chip-detail">
            ${holder.code} · ${holder.printer?.offline ? "Offline · " : ""}
            ${holder.spools.map((s) => listedText(s.color?.name, s.code)).join(", ") || "No spool assigned"}
          </small></span>
        </button>`,
        )}
        ${!holders.length ? html`<p class="place-note">No manual holders available.</p>` : nothing}
      </div>${this.cancel()}`,
    });
  }

  private cancel() {
    return html`<div class="${dialogScope(this)}-actions-end spool-actions">
      <button type="button" class="filament-inventory-pill pill secondary" @click=${this.close}>
      Cancel
    </button></div>`;
  }
}

function manualHolders(places: Places) {
  return places.places.filter((place) => place.printer && place.attached && manualHolder(place));
}

function introduction(target: Target) {
  const { name, report, reading } = destination(target);
  if (target.place.kind === "dryer") {
    return { title: `Add a spool to ${name}`, detail: "Moving a spool here does not record a drying run." };
  }
  if (reading?.linked_code) {
    return {
      title: `Put ${reading.linked_code} in ${name}?`,
      detail: "The printer read this spool’s RFID tag. Check its recorded location before moving it.",
    };
  }
  if (reading?.loaded) {
    return {
      title: `Which spool is in ${name}?`,
      detail: "The printer reports this position as loaded. Choose the spool from your stock.",
    };
  }
  if (report) {
    return {
      title: `Which spool is in ${name}?`,
      detail: `The printer reports ${report.filament} here. Choose the spool that is loaded.`,
    };
  }
  return { title: `Put a spool in ${name}`, detail: "Search your spools. Spools in Holding are listed first." };
}

customElements.define("filament-assign-spool", AssignSpool);
