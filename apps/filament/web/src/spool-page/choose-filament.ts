import { ResourceController, runtimeFor } from "@prism3d/shared/runtime";
import { html, LitElement, nothing } from "lit";
import { weight } from "../data/format";
import type { InvoiceColor } from "../data/invoice";
import { keys, resource } from "../data/query";
import type { Spool } from "../data/spools";
import { type Choices, choiceName, chooseFilament, getChoices } from "../data/to-choose";
import { attribution } from "../frame";
import { capabilities } from "../host";
import { swatch } from "../swatch";
import { colorPicker } from "./color-picker";
import { spoolDialog } from "./dialog";
import { answer, editorRead } from "./editor-read";
import { loading, problem, taskProblem } from "./markup";
import { Task } from "./task";

export function choosesOnArrival(search: string) {
  return new URLSearchParams(search).has("choose");
}

export function unchosenBanner(open: () => void) {
  return html`<section class="now-in-catalog filament-spool-detail-now-in-catalog" aria-label="Filament to be chosen">
    <div class="filament-spool-detail-holder-text"><p class="now-in-catalog-title filament-spool-detail-now-in-catalog-title">Filament to be chosen</p>
      ${capabilities().printers ? html`<p class="spool-note filament-spool-detail-note">AMS matching skips this roll until you choose its filament.</p>` : nothing}
    </div>
    <button type="button" class="pill primary filament-spool-detail-pill" @click=${open}>Choose filament</button>
  </section>`;
}

export function matchedBanner(spool: Spool) {
  if (!spool.filament) return nothing;
  const name = [`${spool.filament.brand} ${spool.filament.name}`, spool.color?.name].filter(Boolean).join(" · ");
  return html`<section class="now-in-catalog filament-spool-detail-now-in-catalog" aria-label="Filament matched">
    <div class="filament-spool-detail-holder-text"><p class="now-in-catalog-title filament-spool-detail-now-in-catalog-title">Filament matched</p>
      <p class="spool-note filament-spool-detail-note">${name}.${capabilities().printers ? " AMS matching can use this roll when it is in stock." : ""}</p>
    </div>
  </section>`;
}

class ChooseFilament extends LitElement {
  static override properties = {
    spool: { attribute: false },
    onChosen: { attribute: false },
    onClose: { attribute: false },
  };
  declare spool: Spool;
  declare onChosen: () => void;
  declare onClose: () => void;
  private readonly choices = new ResourceController<Choices>(this);
  private readonly task = new Task(this);
  private searching = false;
  private color: string | null = null;

  protected override createRenderRoot() {
    return this;
  }

  protected override willUpdate(changes: ReadonlyMap<PropertyKey, unknown>) {
    if (!changes.has("spool") || changes.get("spool")) return;
    const code = this.spool.code;
    this.choices.use(
      runtimeFor(this.ownerDocument),
      resource(keys.choices(code), async (context) => answer(await getChoices(code, context))),
    );
  }

  protected override render() {
    const { spool } = this;
    const { value, error } = editorRead(this.choices.value);
    return spoolDialog({
      title: "Choose filament",
      detail: `${spool.to_choose} · ${weight(spool.starting_grams)} · spool ${spool.code}`,
      className: "choose-filament",
      onClose: this.close,
      body: html`<p class="spool-note filament-spool-detail-note">Only this roll changes. The purchase price, place, order and spool code stay the same.</p>
        ${value ? this.matchesList(value) : error ? this.search(true) : loading()}
        ${error ? problem(value ? `${error} The matches may be out of date.` : error) : nothing}
        ${taskProblem(this.task)}
        <div class="spool-actions filament-spool-detail-actions"><button type="button" class="pill secondary filament-spool-detail-pill"
          ?disabled=${this.task.busy} @click=${this.close}>Cancel</button></div>`,
    });
  }

  private matchesList(choices: Choices) {
    const { candidates } = choices;
    return html`<section class="choose-matches filament-spool-detail-choose-matches" aria-label="Catalog matches">
      <h3 class="filament-spool-detail-key">Catalog matches</h3>
      ${candidates.length ? candidates.map((color) => this.match(color)) : html`<p class="spool-note filament-spool-detail-note">The catalog has no likely match.</p>`}
    </section>
    ${
      this.searching || !candidates.length
        ? this.search(false)
        : html`<button type="button" class="link filament-spool-detail-text-link"
      @click=${this.openSearch}>Find another in the catalog</button>`
    }
    ${attribution(choices.attribution)}`;
  }

  private match(color: InvoiceColor) {
    const name = choiceName(color);
    return html`<button type="button" class="choose-match filament-spool-detail-choose-match" ?disabled=${this.task.busy} aria-label=${`Select ${name}`}
      @click=${() => this.choose(color.id)}>${swatch({ hex: color.hex, size: 28 })}
      <span class="filament-spool-detail-list-text"><span class="choose-match-name filament-spool-detail-strong">${name}</span>
        <span class="spool-note filament-spool-detail-note">${[color.material, "Select →"].filter(Boolean).join(" · ")}</span></span>
    </button>`;
  }

  private search(credit: boolean) {
    const color = this.color;
    return html`<section class="choose-search filament-spool-detail-choose-search" aria-label="Find in the catalog">
      ${colorPicker(color, this.pick, credit)}
      <div><button type="button" class="pill primary filament-spool-detail-pill" ?disabled=${!color || this.task.busy}
        @click=${() => color && this.choose(color)}>Choose</button></div>
    </section>`;
  }

  private readonly openSearch = () => {
    this.searching = true;
    this.requestUpdate();
  };

  private readonly pick = (color: string | null) => {
    this.color = color;
    this.requestUpdate();
  };
  private readonly close = () => {
    if (!this.task.busy) this.onClose();
  };

  private choose(color: string) {
    void this.task.run(
      () => chooseFilament(this.spool.code, color),
      (chosen) => {
        if (chosen.spools[0]) this.onChosen();
        else this.task.fail("This spool is no longer there. Go back to My spools.", "spool_gone");
      },
    );
  }
}

customElements.define("filament-detail-choose", ChooseFilament);

export function chooseDialog(spool: Spool, onChosen: () => void, onClose: () => void) {
  return html`<filament-detail-choose .spool=${spool} .onChosen=${onChosen} .onClose=${onClose}></filament-detail-choose>`;
}
