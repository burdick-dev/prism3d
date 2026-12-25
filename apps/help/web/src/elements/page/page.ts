import { type BrowserRuntime, runtimeFor } from "@prism3d/shared/runtime";
import { html, LitElement } from "lit";
import { helpBook } from "../../../../../../shared/web/src/help-icon";
import "./group";
import "./page.css";

export class HelpPage extends LitElement {
  /** Defaults to the runtime installed by the release host. */
  runtime?: BrowserRuntime;

  protected override createRenderRoot() {
    return this;
  }

  protected override render() {
    const runtime = this.runtime ?? runtimeFor(this.ownerDocument);
    const groups = runtime.installed.flatMap(({ id, help }) => (help ? [{ id, help }] : []));
    // General precedes the installed apps, which keep the release's sidebar order.
    groups.sort((a, b) => Number(b.id === "help") - Number(a.id === "help"));
    return html`
      <h1 class="help-page-title">Help</h1>
      <p class="help-page-version">For the version of Prism3D installed here.</p>
      ${
        groups.length
          ? groups.map(({ help }) => html`<help-group .runtime=${runtime} .source=${help}></help-group>`)
          : this.empty()
      }`;
  }

  private empty() {
    return html`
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
