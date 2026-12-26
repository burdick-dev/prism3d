import { type BrowserRuntime, ResourceController } from "@prism3d/shared/runtime";
import { html, LitElement, nothing, type PropertyValues } from "lit";
import type { HelpIndexEntry, HelpPublication } from "../../../../../shared/web/src/help/publication";
import { type ArticleBody, articleBody } from "./body";

/** The reader and panel render the same checked, published fragment. Each placement owns its image URLs. */
class Article extends LitElement {
  static override properties = {
    runtime: { attribute: false },
    source: { attribute: false },
    page: { attribute: false },
    section: {},
  };
  declare runtime: BrowserRuntime;
  declare source: HelpPublication;
  declare page: HelpIndexEntry;
  declare section: string;
  readonly #body = new ResourceController<ArticleBody>(this);
  #images: string[] = [];
  #displayed: ArticleBody | undefined;
  #content: DocumentFragment | undefined;

  protected override createRenderRoot() {
    return this;
  }

  override disconnectedCallback() {
    super.disconnectedCallback();
    this.#release();
  }

  protected override willUpdate(changed: PropertyValues) {
    if (changed.has("page") || changed.has("source") || changed.has("runtime")) {
      this.#body.use(this.runtime, articleBody(this.source, this.page.id, this.runtime.installed));
    }
    const answer = this.#body.value;
    const body = answer?.status === "ready" ? answer.data : undefined;
    if (this.#displayed === body) return;
    this.#release();
    if (body && this.isConnected) this.#display(body);
  }

  #display(body: ArticleBody) {
    this.#displayed = body;
    this.#content = document.importNode(body.content, true);
    this.#images = body.images.map((blob) => URL.createObjectURL(blob));
    this.#content.querySelectorAll("img").forEach((image, i) => {
      const url = this.#images[i];
      if (url) image.src = url;
    });
  }

  #release() {
    for (const url of this.#images) URL.revokeObjectURL(url);
    this.#images = [];
    this.#displayed = undefined;
    this.#content = undefined;
  }

  protected override render() {
    const state = this.#body.value?.status;
    if (state === "signed-out" || state === "not-installed") return nothing;
    if (state === "failed") {
      return html`<p role="alert">This page could not be loaded.</p>
        <button type="button" data-action="primary" @click=${() => this.#body.retry()}>Try again</button>`;
    }
    if (!this.#content) return html`<p role="status" aria-busy="true">Loading page…</p>`;
    return html`<article class="help-article" aria-label=${this.page.title}>
      <h1>${this.page.title}</h1>${this.#content}
    </article>`;
  }

  protected override updated() {
    if (!this.section || !this.#content) return;
    const target = [...this.querySelectorAll("h2, h3")].find((node) => node.id === this.section);
    target?.scrollIntoView({ block: "start" });
  }
}

customElements.define("help-article-view", Article);
