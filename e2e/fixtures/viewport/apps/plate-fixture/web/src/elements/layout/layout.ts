import { html, LitElement } from "lit";
import "./layout.css";

class PlateLayout extends LitElement {
  static override properties = {
    viewport: { attribute: false },
    tools: { attribute: false },
  };

  declare viewport: HTMLElement;
  declare tools: HTMLElement;

  protected override createRenderRoot() {
    return this;
  }

  protected override render() {
    return html`<main aria-label="Plate fixture">
      <h1>Plate fixture</h1>
      <section aria-label="Plate tools">${this.tools}</section>
      <section aria-label="Build plate">${this.viewport}</section>
    </main>`;
  }
}

export { PlateLayout as element };
