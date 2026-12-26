import { type BrowserRuntime, ResourceController } from "@prism3d/shared/runtime";
import { html, nothing, type ReactiveControllerHost } from "lit";
import type { HelpIndexEntry, HelpPublication } from "../../../../../../shared/web/src/help/publication";
import { helpHref, helpIndex } from "../../reader/publication";

/** Each group owns its subscription so a slow or unavailable app cannot hold up its peers. */
export class Group {
  readonly index: ResourceController<readonly HelpIndexEntry[]>;

  constructor(
    host: ReactiveControllerHost,
    runtime: BrowserRuntime,
    readonly id: string,
    readonly source: HelpPublication,
  ) {
    this.index = new ResourceController(host);
    this.index.use(runtime, helpIndex(source));
  }

  get pages() {
    const result = this.index.value;
    return result?.status === "ready" ? result.data : [];
  }

  state() {
    const { label } = this.source;
    return this.index.value?.status === "failed"
      ? html`<p class="help-page-message" role="alert">Help for ${label} could not be loaded.</p>
          <button class="help-page-retry" type="button" data-action="secondary" @click=${() => this.index.retry()}>Try again</button>`
      : html`<div class="help-page-loading" role="status" aria-busy="true" aria-label=${`Loading help for ${label}`}>
          <span class="help-page-line"></span>
          <span class="help-page-line"></span>
          <span class="help-page-line"></span>
        </div>`;
  }

  card() {
    const status = this.index.value?.status;
    if (status === "signed-out" || status === "not-installed") return nothing;
    return html`<section class="help-page-group" id=${`group-${this.id}`} aria-label=${this.source.label}>
      <h2 class="help-page-heading">${this.source.label}</h2>
      ${
        this.pages.length
          ? html`<ul class="help-page-titles">${this.pages.map(
              ({ id, title }) => html`<li><a class="help-page-title-link" href=${helpHref(id)}>${title}</a></li>`,
            )}</ul>`
          : this.state()
      }
    </section>`;
  }

  contents(current: string | null, active: boolean) {
    if (!this.pages.length) return html`<div class="help-page-section help-page-label">${this.source.label}</div>`;
    return html`<details class="help-page-section" ?open=${active}>
      <summary class="help-page-label">${this.source.label}</summary>
      ${this.pages.map(
        ({ id, title }) => html`
        <a class="help-page-topic" href=${helpHref(id)} aria-current=${id === current ? "page" : nothing}>${title}</a>`,
      )}
    </details>`;
  }
}

export function catalog(host: ReactiveControllerHost, runtime: BrowserRuntime) {
  const groups = runtime.installed.flatMap(({ id, help }) => (help ? [new Group(host, runtime, id, help)] : []));
  // General precedes the installed apps, which keep the release's sidebar order.
  return groups.sort((a, b) => Number(b.id === "help") - Number(a.id === "help"));
}
