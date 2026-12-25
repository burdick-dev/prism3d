import { html, LitElement } from "lit";
import { helpBook } from "../../../../../../shared/web/src/help-icon";
import "./page.css";

export class HelpPage extends LitElement {
  protected override createRenderRoot() {
    return this;
  }

  protected override render() {
    return html`
      <h1 class="help-page-title">Help</h1>
      <p class="help-page-version">For the version of Prism3D installed here.</p>
      <section class="help-page-empty">
        <svg class="help-page-book" viewBox="0 0 20 20" aria-hidden="true" focusable="false">
          <path d=${helpBook} />
        </svg>
        <h2 class="help-page-heading">No help pages yet</h2>
        <p class="help-page-message" role="status">
          Help for this version of Prism3D has no pages yet. They will appear here when they are added.
        </p>
      </section>`;
  }
}

export { HelpPage as element };
