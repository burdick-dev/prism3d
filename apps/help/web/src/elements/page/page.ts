import { type BrowserRuntime, runtimeFor } from "@prism3d/shared/runtime";
import { html, LitElement } from "lit";
import { appPath } from "../../../../../../shared/web/src/app-path";
import { helpBook } from "../../../../../../shared/web/src/help-icon";
import "./library";
import "./page.css";

export class HelpPage extends LitElement {
  /** Defaults to the runtime installed by the release host. */
  runtime?: BrowserRuntime;

  protected override createRenderRoot() {
    return this;
  }

  protected override render() {
    const runtime = this.runtime ?? runtimeFor(this.ownerDocument);
    const path = appPath(this.ownerDocument);
    const id = path.startsWith("/help/") ? path.slice("/help/".length).replace("/", ".") : null;
    if (id || runtime.installed.some((app) => app.help)) {
      return html`<help-library class="help-page-library" .runtime=${runtime} .current=${id}></help-library>`;
    }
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
