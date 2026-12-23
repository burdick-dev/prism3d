import { ResourceController } from "@prism3d/shared/runtime";
import { html, nothing } from "lit";
import { live } from "lit/directives/live.js";
import { repeat } from "lit/directives/repeat.js";
import { type Choice, choices } from "../data/assignment";
import { chipText, type Places } from "../data/places";
import { readValue } from "../data/query";
import { listedText } from "../data/spool-names";
import { swatch } from "../swatch";
import { banner } from "../ui";
import { automaticClass } from "./automatic-ui";
import { dryingDialog } from "./dialog";
import { DryingElement } from "./editor";
import { placesResource } from "./stock";
import { actionsClass, dryingClass, formClass, inputClass, secondaryClass } from "./styles";
import { inputValue } from "./timing";

export const choiceLabel = ({ chip }: Choice) => listedText(chip.color?.name, chip.code);

class DryingSpoolSearch extends DryingElement {
  static override properties = {
    detail: { type: String },
    exclude: { attribute: false },
    onChoose: { attribute: false },
    onClose: { attribute: false },
  };

  declare detail: string;
  declare exclude: readonly string[] | undefined;
  declare onChoose: (choice: Choice) => void;
  declare onClose: () => void;
  private readonly places = new ResourceController<Places>(this);
  private query = "";

  protected override firstUpdated() {
    this.places.use(this.runtime, placesResource);
  }

  protected override render() {
    const { value, error } = readValue(this.places.value);
    const shown =
      value && !error ? choices(value, null, this.query).filter(({ chip }) => !this.exclude?.includes(chip.code)) : [];
    return dryingDialog(this, {
      title: "Add a spool to this session",
      detail: this.detail,
      onClose: this.onClose,
      className: automaticClass,
      body: html`<div class=${formClass}><input class=${inputClass}
        type="search" aria-label="Find a spool" placeholder="Find a spool" .value=${live(this.query)}
        @input=${(event: Event) => {
          this.query = inputValue(event);
          this.requestUpdate();
        }}>
      </div>
      ${error ? banner("Spools could not be read. Reopen to add a spool.", "unread_stock") : nothing}
      <div class=${dryingClass("results", "place-chips assign-results")}>
        ${repeat(
          shown,
          ({ chip }) => chip.code,
          (choice) => html`
          <button type="button" class=${dryingClass("result", "place-chip")} @click=${() => this.onChoose(choice)}>
            ${swatch({ hex: choice.chip.color?.hex ?? null, hexes: choice.chip.color?.hexes })}
            <span class=${dryingClass("chip-label")}><strong>${choiceLabel(choice)}</strong>
              <small class=${dryingClass("chip-detail")}>${chipText(choice.chip).detail} · ${choice.from}</small></span>
          </button>`,
        )}
        ${value && !shown.length && !error ? html`<p class="place-note">No matching spools.</p>` : nothing}
      </div>
      <div class=${actionsClass}><button type="button" class=${secondaryClass} @click=${this.onClose}>Cancel</button></div>`,
    });
  }
}

if (!customElements.get("filament-drying-spool-search"))
  customElements.define("filament-drying-spool-search", DryingSpoolSearch);
