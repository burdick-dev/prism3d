import { html, LitElement, nothing } from "lit";
import { counted } from "../data/format";
import { type Chip, notPlacedDetail } from "../data/places";
import { returnSpool } from "../data/spool-changes";
import { HOLDING } from "../data/spools";
import { stockChange } from "../frame";
import { banner } from "../ui";
import { placeHead } from "./place-card";
import { spoolChip } from "./place-grid";

type ReturnState = { status: "saving" } | { status: "refused"; error: string };

class Holding extends LitElement {
  static override properties = { spools: { attribute: false } };
  declare spools: Chip[] | undefined;
  private readonly returns = new Map<string, ReturnState>();

  protected override createRenderRoot() {
    return this;
  }

  private async putBack(code: string) {
    if (this.returns.get(code)?.status === "saving") return;
    this.returns.set(code, { status: "saving" });
    this.requestUpdate();
    try {
      const returned = await returnSpool(code);
      if (returned.ok) this.returns.delete(code);
      else this.returns.set(code, { status: "refused", error: returned.error });
    } catch {
      this.returns.set(code, { status: "refused", error: "The spool could not be returned. Try again." });
    }
    this.requestUpdate();
  }

  protected override render() {
    const spools = this.spools ?? [];
    return html`<section class="filament-places-card place-card" aria-label=${HOLDING}>
      ${placeHead(HOLDING, spools.length ? counted(spools.length, "spool", "spools") : "No spools")}
      <p class="filament-places-note place-note">New, imported, unloaded and displaced spools wait here until you give them a place.</p>
      ${spools.map((chip) => this.row(chip))}
    </section>`;
  }

  private row(chip: Chip) {
    const state = this.returns.get(chip.code);
    return html`${spoolChip(chip, notPlacedDetail(chip))}
      ${
        chip.home
          ? html`<p class="filament-places-return place-return">
        <span class="filament-places-return-home">Its home is ${chip.home}.</span>
        ${stockChange(html`<button type="button" class="filament-places-return-action text-link" aria-label=${`Return spool ${chip.code} to ${chip.home}`}
          ?disabled=${state?.status === "saving"} @click=${() => this.putBack(chip.code)}>Return</button>`)}
      </p>`
          : nothing
      }
      ${state?.status === "refused" ? banner(state.error) : nothing}`;
  }
}

customElements.define("filament-places-holding", Holding);
