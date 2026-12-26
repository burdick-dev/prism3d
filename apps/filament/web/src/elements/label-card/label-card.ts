import { html, LitElement, nothing } from "lit";
import { syncSelects } from "../../catalog/presentation";
import { type LabelFormat, type LabelOf, type LabelRgb, labelHref, SPOOL_SLOTS } from "../../label-card";
import { uniqueId } from "../../ui";
import "../../label-card.css";

type Option<T extends string = string> = readonly [T, string];
const formats: readonly Option<LabelFormat>[] = [
  ["png", "PNG"],
  ["svg", "SVG"],
  ["pdf", "PDF"],
];
const rgbs: readonly Option<LabelRgb>[] = [
  ["hex", "RGB text"],
  ["rgb", "RGB codes"],
  ["none", "No RGB"],
];
const slots: readonly Option[] = [
  ["nozzle", "Nozzle"],
  ["bed", "Bed"],
  ["dry", "Dry"],
  ["td", "TD"],
  ["fan", "Fan"],
  ["chamber", "Chamber"],
  ["max_flow", "Max flow"],
  ["density", "Density"],
  ["home", "Home"],
  ["empty", "Empty"],
];
const catalogSlots = slots.filter(([slot]) => slot !== "home");

class FilamentLabelCard extends LitElement {
  static override properties = { of: { attribute: false }, revision: { type: Number } };

  declare of: LabelOf | undefined;
  declare revision: number;
  private readonly titleId = uniqueId("label-title");
  private format: LabelFormat = "png";
  private rgb: LabelRgb = "hex";
  private picks: readonly string[] = [];
  private record: string | undefined;

  constructor() {
    super();
    this.revision = 0;
  }

  protected override createRenderRoot() {
    return this;
  }

  focusChoices() {
    const field = this.querySelector<HTMLSelectElement>("[data-file-type]");
    field?.scrollIntoView?.({ block: "center" });
    field?.focus();
  }

  protected override willUpdate() {
    const of = this.of;
    const record = of ? ("spool" in of ? `spool:${of.spool}` : `color:${of.color}`) : undefined;
    if (record === this.record) return;
    this.record = record;
    this.format = "png";
    this.rgb = "hex";
    this.picks = of && "spool" in of ? SPOOL_SLOTS : ["nozzle", "bed", "dry", "td"];
  }

  protected override updated() {
    syncSelects(this);
  }

  protected override render() {
    const of = this.of;
    if (!of) return nothing;
    const spool = "spool" in of;
    const title = spool ? "Library label" : "Catalog label";
    const offered = spool ? slots : catalogSlots;
    return html`<section class="label-card filament-label-card-panel" aria-labelledby=${this.titleId}>
      <header class="filament-label-card-head">
        <h2 class="filament-label-card-title" id=${this.titleId}>${title}</h2>
        <p class="filament-label-card-note">Classic · 40 × 30 mm</p>
      </header>
      <img class="label-preview filament-label-card-preview"
        src=${`${labelHref(of, "png", this.rgb, this.picks)}&v=${this.revision}`} alt=${`${title} preview`}>
      <div class="label-choices filament-label-card-choices">
        ${this.choice("File type", this.format, formats, (next) => {
          this.format = next;
        })}
        ${this.choice("RGB", this.rgb, rgbs, (next) => {
          this.rgb = next;
        })}
        ${this.picks.map((value, index) =>
          this.choice(`Slot ${index + 1}`, value, offered, (next) => {
            this.picks = this.picks.map((old, at) => (at === index ? next : old));
          }),
        )}
      </div>
      <div class="label-actions filament-label-card-actions">
        <a class=${`filament-inventory-pill pill ${spool ? "primary" : "secondary"}`} href=${labelHref(of, this.format, this.rgb, this.picks)}
          target="_blank" rel="noreferrer">View</a>
        <a class=${`filament-inventory-pill pill ${spool ? "secondary" : "primary"}`} href=${labelHref(of, this.format, this.rgb, this.picks, true)}
          download>Download</a>
      </div>
      <p class="label-note filament-label-card-note">View opens the label in a new tab to print. Download saves it as PNG, SVG or PDF;
        Labelife and most label-printer apps import PNG. The QR code opens this ${spool ? "spool" : "color"}.</p>
    </section>`;
  }

  private choice<T extends string>(label: string, value: T, options: readonly Option<T>[], pick: (value: T) => void) {
    function change(event: Event) {
      if (!(event.currentTarget instanceof HTMLSelectElement)) return;
      const picked = options[event.currentTarget.selectedIndex]?.[0];
      if (picked !== undefined) pick(picked);
    }
    return html`<label class="filament-label-card-choice"><span>${label}</span>
      <select class="filament-label-card-select" data-choice=${String(value)} ?data-file-type=${label === "File type"}
        @change=${(event: Event) => {
          change(event);
          this.requestUpdate();
        }}>
        ${options.map(([option, name]) => html`<option value=${String(option)}>${name}</option>`)}
      </select>
    </label>`;
  }
}

export const element = FilamentLabelCard;
