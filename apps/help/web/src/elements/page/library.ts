import type { BrowserRuntime } from "@prism3d/shared/runtime";
import { html, LitElement, nothing } from "lit";
import { appHref } from "../../../../../../shared/web/src/app-path";
import { siteOrigin } from "../../reader/links";
import { helpHref } from "../../reader/publication";
import { catalog, type Group } from "./catalog";
import { results, search } from "./search";
import "../../reader/article";

function fragment() {
  try {
    return decodeURIComponent(location.hash.slice(1));
  } catch {
    return "";
  }
}

class HelpLibrary extends LitElement {
  static override properties = { current: { attribute: false } };
  declare current: string | null;
  declare runtime: BrowserRuntime;
  #groups: Group[] = [];
  #query = "";

  protected override createRenderRoot() {
    return this;
  }

  override connectedCallback() {
    super.connectedCallback();
    if (!this.#groups.length) this.#groups = catalog(this, this.runtime);
    window.addEventListener("hashchange", this.#address);
  }

  override disconnectedCallback() {
    window.removeEventListener("hashchange", this.#address);
    super.disconnectedCallback();
  }

  protected override firstUpdated() {
    this.#address();
  }

  #address = () => {
    if (this.current) this.requestUpdate();
    else
      this.querySelectorAll<HTMLElement>(".help-page-group").forEach((node) => {
        if (node.id === fragment()) node.scrollIntoView({ block: "start" });
      });
  };

  protected override render() {
    const group = this.#groups.find(({ source }) => source.ids.includes(this.current ?? ""));
    const query = this.#query.trim();
    const missing = this.current && !group;
    return html`
      <div class="help-page-sidebar" ?data-reading=${!!missing || (!!this.current && !query)}>
        <h1 class="help-page-mobile-title">Help</h1>
        ${this.#searchBox("Search help")}
        <nav class="help-page-contents" aria-label="Help contents">
          ${this.#groups.map((item) => item.contents(query ? null : this.current))}
        </nav>
      </div>
      <div class="help-page-main">
        ${missing ? this.#missing(query) : nothing}
        ${this.#content(query, group)}
      </div>`;
  }

  #content(query: string, group: Group | undefined) {
    if (query) return results(this.#groups, query);
    if (group) return this.#article(group);
    return this.current ? nothing : this.#home();
  }

  #home() {
    return html`<h1 class="help-page-desktop-title">Help</h1>
      <p class="help-page-version">For the version of Prism3D installed here.</p>
      ${this.#groups.map((item) => item.card())}`;
  }

  #searchBox(label: string) {
    return html`<input class="help-page-search" type="search" placeholder="Search help" aria-label=${label}
      .value=${this.#query} @input=${this.#filter} @keydown=${this.#openFirst} />`;
  }

  #filter(event: Event) {
    if (!(event.currentTarget instanceof HTMLInputElement)) return;
    this.#query = event.currentTarget.value;
    this.requestUpdate();
    if (window.scrollY > 0) window.scrollTo(0, 0);
  }

  #openFirst(event: KeyboardEvent) {
    if (event.key !== "Enter" || event.isComposing || !this.#query.trim()) return;
    const first = search(this.#groups, this.#query.trim())[0];
    if (first) window.location.assign(helpHref(first.id));
  }

  #missing(query: string) {
    return html`<div class="help-page-missing">
      ${
        query
          ? nothing
          : html`<a class="help-page-back" href=${appHref("/help")}>‹ Help</a>
        <h1 class="help-page-not-found">This help page isn’t here</h1>
        <p class="help-page-message">The link may come from a different version of Prism3D.
          Help in the app always matches the version that is installed.</p>`
      }
      ${this.#searchBox("Search for another page")}
      ${
        query
          ? nothing
          : html`<p class="help-page-message">
        <a class="help-page-docs" href=${`${siteOrigin}/docs/`} target="_blank" rel="noopener noreferrer">Docs on prism3d.app ↗</a>
        <small>(opens prism3d.app · needs internet)</small></p>`
      }
    </div>`;
  }

  #article(group: Group) {
    const page = group.pages.find(({ id }) => id === this.current);
    const card = Object.entries(group.source.settingsHelp ?? {}).find(([, target]) => target === page?.id)?.[0];
    const home = appHref("/help");
    const back = `${home}#group-${group.id}`;
    return html`<a class="help-page-back" href=${back}>‹ ${group.source.label}</a>
      <p class="help-page-trail">
        <a class="help-page-crumb" href=${home}>Help</a> ›
        <a class="help-page-crumb" href=${back}>${group.source.label}</a>
      </p>
      ${
        page
          ? html`<help-article-view .runtime=${this.runtime} .page=${page}
          .source=${group.source} .section=${fragment()}></help-article-view>
        ${card ? html`<a class="help-page-docs" href=${appHref(`/settings#${card}`)}>Open Settings →</a>` : nothing}
        ${this.#neighbors(page.id)}`
          : group.state()
      }`;
  }

  #neighbors(id: string) {
    const pages = this.#groups.flatMap((group) => group.pages);
    const index = pages.findIndex((page) => page.id === id);
    const previous = pages[index - 1];
    const next = pages[index + 1];
    return html`<nav class="help-page-neighbors" aria-label="Adjacent pages">
      ${previous ? html`<a class="help-page-step" rel="prev" href=${helpHref(previous.id)}>← ${previous.title}</a>` : nothing}
      ${next ? html`<a class="help-page-step" rel="next" href=${helpHref(next.id)}>${next.title} →</a>` : nothing}
    </nav>`;
  }
}

customElements.define("help-library", HelpLibrary);
