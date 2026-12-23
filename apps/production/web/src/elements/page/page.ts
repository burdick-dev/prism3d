import { html, LitElement } from "lit";
import "./page.css";

export class ProductionPage extends LitElement {
  protected override createRenderRoot() {
    return this;
  }

  protected override render() {
    return html`
      <header class="production-page-heading">
        <p class="production-page-eyebrow">Workshop / Shared</p>
        <h1 class="production-page-title">Production</h1>
      </header>
      <section class="production-page-placeholder">
        <p class="production-page-eyebrow">Shared / Workshop</p>
        <h2 class="production-page-card-title">Production is on its way</h2>
        <p class="production-page-copy">Shared production for the workshop will live here. There is nothing to do on this page yet.</p>
      </section>
    `;
  }
}

export { ProductionPage as element };
