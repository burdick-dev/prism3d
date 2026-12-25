import { type BrowserRuntime, ResourceController } from "@prism3d/shared/runtime";
import { html, LitElement, nothing, type PropertyValues } from "lit";
import type { HelpIndexEntry, HelpPublication } from "../../../../../../shared/web/src/help/publication";
import { helpIndex } from "./index-resource";

/** Each group owns its subscription so a slow or unavailable app cannot hold up its peers. */
class HelpGroup extends LitElement {
  static override properties = { runtime: { attribute: false }, source: { attribute: false } };
  declare runtime: BrowserRuntime;
  declare source: HelpPublication;
  readonly #index = new ResourceController<readonly HelpIndexEntry[]>(this);

  protected override createRenderRoot() {
    return this;
  }

  protected override willUpdate(changed: PropertyValues) {
    if (changed.has("source") || changed.has("runtime")) this.#index.use(this.runtime, helpIndex(this.source));
  }

  protected override render() {
    const { label } = this.source;
    const result = this.#index.value;
    if (result?.status === "signed-out" || result?.status === "not-installed") return nothing;
    return html`
      <section class="help-page-group" aria-label=${label}>
        <h2 class="help-page-heading">${label}</h2>
        ${
          result?.status === "ready"
            ? html`<ul class="help-page-titles">${result.data.map((page) => html`<li>${page.title}</li>`)}</ul>`
            : result?.status === "failed"
              ? html`
                <p class="help-page-message" role="alert">Help for ${label} could not be loaded.</p>
                <button class="help-page-retry" type="button" @click=${() => this.#index.retry()}>Try again</button>`
              : html`<div class="help-page-loading" role="status" aria-busy="true" aria-label=${`Loading help for ${label}`}>
                  <span class="help-page-line"></span>
                  <span class="help-page-line"></span>
                  <span class="help-page-line"></span>
                </div>`
        }
      </section>`;
  }
}

customElements.define("help-group", HelpGroup);
