import { runtimeFor } from "@prism3d/shared/runtime";
import { html, LitElement } from "lit";
import "./card.css";

type Parts = Readonly<{
  machine: HTMLElement;
  tools: HTMLElement;
  summary: HTMLElement;
  details: HTMLElement;
  actions: HTMLElement;
}>;

class PrintersCard extends LitElement {
  static override properties = {
    printerName: { attribute: "printer-name" },
    modelName: { attribute: "model-name" },
    state: {},
    parts: { attribute: false },
  };

  declare printerName: string | undefined;
  declare modelName: string | undefined;
  declare state: string | undefined;
  declare parts: Parts | undefined;

  /** Transitional light-DOM composition for the existing controls. */
  setCardParts(parts: Parts) {
    this.parts = parts;
    this.performUpdate();
  }

  /** The card requests a publication; it never imports Filament or reads its stock. */
  placeSpool() {
    return runtimeFor(this.ownerDocument).place("filament", "filament-spool");
  }

  protected override createRenderRoot() {
    return this;
  }

  protected override render() {
    const { printerName = "", modelName = "", state = "", parts } = this;
    return html`
      <article class=${`card ${state}`} aria-label=${printerName}>
        <header class="printers-card-header">
          ${parts?.machine}
          <div class="printers-card-identity">
            <h2 class="printers-card-name" title=${printerName}>${printerName}</h2>
            <p class="model printers-card-model" title=${modelName}>${modelName}</p>
          </div>
          ${parts?.tools}
        </header>
        ${parts?.summary}
        ${parts?.details}
        ${parts?.actions}
      </article>
    `;
  }
}

export { PrintersCard as element };
