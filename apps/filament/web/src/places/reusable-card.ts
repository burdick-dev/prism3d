import { ResourceController, runtimeFor } from "@prism3d/shared/runtime";
import { html, LitElement, nothing } from "lit";
import { grams } from "../data/format";
import { keys, readValue, resource } from "../data/query";
import { getReusableSpools, type ReusableSpool } from "../data/spool-changes";
import { addType } from "../spool-page/put-on";
import { banner } from "../ui";
import { placeHead } from "./place-card";

const reusableSpools = resource(keys.reusableSpools, (context) => getReusableSpools(context));

class ReusableCard extends LitElement {
  private readonly types = new ResourceController<ReusableSpool[]>(this);
  protected override createRenderRoot() {
    return this;
  }

  override connectedCallback() {
    super.connectedCallback();
    this.types.use(runtimeFor(this.ownerDocument), reusableSpools);
  }

  protected override render() {
    const { value, error } = readValue(this.types.value);
    return html`<section class="filament-places-card filament-places-reusable place-card reusable-card" aria-label="Reusable spools">
      ${placeHead("Reusable spools", "Empty spools a refill can go on")}
      ${addType({ label: "+ Type", className: "link-chip filament-places-reusable-type reusable-type", scope: "filament-places" })}
      ${
        error
          ? banner(
              value
                ? "The reusable spools could not be refreshed. The list may be out of date."
                : "The reusable spools could not be read. Reload the page to try again.",
            )
          : nothing
      }
      <ul class="filament-places-reusable-list">${(value ?? []).map(
        (type) => html`<li class="filament-places-reusable-item">
        <strong class="filament-places-chip-name">${type.name}</strong><small class="filament-places-note">${grams(type.empty_grams)} empty</small>
      </li>`,
      )}</ul>
      <p class="filament-places-note place-note">Putting a refill on one of these sets its empty weight for weighing.</p>
    </section>`;
  }
}

customElements.define("filament-places-reusable", ReusableCard);
