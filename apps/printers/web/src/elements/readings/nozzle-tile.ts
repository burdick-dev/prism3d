import { html, LitElement, nothing } from "lit";
import { styleMap } from "lit/directives/style-map.js";
import { type Nozzle, nozzleSize } from "../../fleet-data/details";
import { filamentText, nozzleRows, nozzleStatus, nozzleSummary } from "../../fleet-data/nozzle";
import { changed } from "./models";
import { followAnchor } from "./placement";

const closeDelay = 150;
let nextDetails = 0;

class NozzleTile extends LitElement {
  static override properties = {
    view: { attribute: false, hasChanged: changed },
    opened: { state: true },
  };

  declare view: Nozzle;
  declare private opened: boolean;
  private readonly detailsId = `printers-readings-nozzle-${++nextDetails}`;
  private stopPlacement: (() => void) | undefined;
  private leaving: ReturnType<typeof setTimeout> | undefined;

  constructor() {
    super();
    this.opened = false;
  }

  protected override createRenderRoot() {
    return this;
  }

  override disconnectedCallback() {
    this.close();
    super.disconnectedCallback();
  }

  protected override updated() {
    if (this.stopPlacement || !this.opened) return;
    const popover = this.querySelector<HTMLElement>(".printers-readings-nozzle-popover");
    if (popover) this.stopPlacement = followAnchor(popover, this, "above", "printers-readings-nozzle-below");
  }

  protected override render() {
    const { label, active, diameter, color, status, info } = this.view;
    const title = /^\d+$/.test(label) ? `Toolhead ${label}` : label;
    return html`
      <button type="button" class=${`printers-readings-nozzle ${active ? "active" : ""}`}
        aria-expanded=${this.opened} aria-controls=${this.opened ? this.detailsId : nothing}
        @mouseenter=${this.open} @mouseleave=${this.leave} @focus=${this.open} @click=${this.open}
      >
        <span class="printers-readings-nozzle-label">${label}</span>
        <strong class="printers-readings-nozzle-size">${nozzleSize(diameter)}<span class="printers-readings-sr-only"> mm nozzle</span></strong>
        <i class=${`printers-readings-nozzle-color ${color ? "" : "unloaded"}`} style=${styleMap({ background: color ?? undefined })} aria-hidden="true"></i>
      </button>
      ${this.opened ? this.details(title) : nothing}
      <span class="printers-readings-sr-only" aria-live="polite">${this.opened ? nozzleSummary(title, status, info) : ""}</span>
    `;
  }

  private details(title: string) {
    const { status, info } = this.view;
    const rows = nozzleRows(info);
    const filament = filamentText(info);
    const shown = nozzleStatus(status);
    const tone = status === "in_use" ? "in-use" : "";
    return html`<div class="printers-readings-nozzle-popover">
      <section class="printers-readings-nozzle-details" id=${this.detailsId} aria-label=${title === "Nozzle" ? title : `Nozzle ${title}`}>
        <header class="printers-readings-nozzle-head">
          <h4 class=${`printers-readings-nozzle-title ${tone}`}>${title}</h4>
          ${shown ? html`<span class=${`printers-readings-nozzle-badge ${tone}`}>${shown}</span>` : nothing}
        </header>
        ${
          rows.length || filament
            ? html`<dl class="printers-readings-nozzle-facts">
          ${rows.map(([label, value]) => nozzleFact(label, value))}
          ${filament ? filamentFact(filament, info?.filament_color) : nothing}
        </dl>`
            : html`<p class="printers-readings-nozzle-empty">The printer does not describe this nozzle.</p>`
        }
      </section>
    </div>`;
  }

  private open = () => {
    this.stay();
    if (this.opened) return;
    this.opened = true;
    this.ownerDocument.addEventListener("mouseover", this.pointer);
    this.ownerDocument.addEventListener("focusin", this.focusMoved);
    this.ownerDocument.addEventListener("keydown", this.escape);
  };

  private close() {
    this.opened = false;
    this.stay();
    this.stopPlacement?.();
    this.stopPlacement = undefined;
    this.ownerDocument.removeEventListener("mouseover", this.pointer);
    this.ownerDocument.removeEventListener("focusin", this.focusMoved);
    this.ownerDocument.removeEventListener("keydown", this.escape);
  }

  private stay() {
    clearTimeout(this.leaving);
    this.leaving = undefined;
  }

  private leave = () => {
    if (this.leaving === undefined && this.opened) this.leaving = setTimeout(() => this.close(), closeDelay);
  };

  private pointer = ({ target }: Event) => {
    if (target instanceof Node && this.contains(target)) this.stay();
    else this.leave();
  };

  private focusMoved = ({ target }: Event) => {
    if (target instanceof Node && this.contains(target)) this.stay();
    else this.close();
  };

  private escape = ({ key }: KeyboardEvent) => {
    if (key !== "Escape") return;
    if (this.contains(this.ownerDocument.activeElement)) this.querySelector("button")?.focus();
    this.close();
  };
}

function nozzleFact(label: string, value: string) {
  return html`<div class="printers-readings-nozzle-fact">
    <dt class="printers-readings-nozzle-term">${label}</dt>
    <dd class=${`printers-readings-nozzle-data ${label === "Serial" ? "serial" : ""}`}
      title=${label === "Serial" ? value : nothing}>${value}</dd>
  </div>`;
}

function filamentFact(text: string, color: string | null | undefined) {
  return html`<div class="printers-readings-nozzle-fact">
    <dt class="printers-readings-nozzle-term">Filament</dt>
    <dd class="printers-readings-nozzle-data">
      ${color ? html`<i class="printers-readings-nozzle-swatch" style=${styleMap({ background: color })} aria-hidden="true"></i>` : nothing}
      ${text}
      ${color && text !== color ? html`<span class="printers-readings-sr-only">, color ${color}</span>` : nothing}
    </dd>
  </div>`;
}

declare global {
  interface HTMLElementTagNameMap {
    "printers-reading-nozzle": NozzleTile;
  }
}

customElements.define("printers-reading-nozzle", NozzleTile);
