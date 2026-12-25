import { type BrowserRuntime, ResourceController, runtimeFor } from "@prism3d/shared/runtime";
import { html, LitElement, nothing, type PropertyValues } from "lit";
import type { HelpIndexEntry, HelpPublication } from "../../../../../../shared/web/src/help/publication";
import { helpHref, helpIndex } from "../../reader/publication";
import "../../reader/article";
import "./panel.css";

// Allow space for the sidebar, the 420px reader and one Settings column with its gutters.
const SHEET = "(width < 72rem)";

class HelpPanel extends LitElement {
  static override properties = { entry: { type: String } };
  declare entry?: string;
  runtime?: BrowserRuntime;
  readonly #index = new ResourceController<readonly HelpIndexEntry[]>(this);
  readonly #sheet = window.matchMedia(SHEET);
  #source: HelpPublication | undefined;

  protected override createRenderRoot() {
    return this;
  }

  override connectedCallback() {
    super.connectedCallback();
    this.#sheet.addEventListener("change", this.#present);
    this.#present();
  }

  override disconnectedCallback() {
    this.#sheet.removeEventListener("change", this.#present);
    this.querySelector("dialog")?.close();
    super.disconnectedCallback();
  }

  protected override willUpdate(changed: PropertyValues) {
    if (!changed.has("entry")) return;
    const runtime = this.runtime ?? runtimeFor(this.ownerDocument);
    const [id = ""] = this.entry?.split("#") ?? [];
    this.#source = runtime.installed.find(({ help }) => help?.ids.includes(id))?.help;
    this.#index.use(runtime, this.#source && helpIndex(this.#source));
  }

  protected override firstUpdated() {
    this.#present();
  }

  #present = () => {
    const dialog = this.querySelector("dialog");
    if (!dialog || !this.isConnected) return;
    if (dialog.open) dialog.close();
    this.toggleAttribute("sheet", this.#sheet.matches);
    if (this.#sheet.matches) dialog.showModal();
    else dialog.show();
  };

  #close = (event: Event) => {
    event.preventDefault();
    this.querySelector("dialog")?.close();
    this.dispatchEvent(new CustomEvent("close-help", { bubbles: true }));
  };

  protected override render() {
    const [id = "", section = ""] = this.entry?.split("#") ?? [];
    const source = this.#source;
    return html`
      <dialog class="help-panel-dialog" aria-label="Help" @cancel=${this.#close}>
        <header class="help-panel-header">
          <span class="help-panel-label">Help</span>
          ${source ? html`<a class="help-panel-open" href=${helpHref(id, section)}>Open in Help</a>` : nothing}
          <button class="help-panel-close" type="button" aria-label="Close help" @click=${this.#close}>×</button>
        </header>
        <div class="help-panel-scroll" tabindex="0">
          ${source ? this.#body(source, id, section) : html`<p role="status">This help page isn’t here.</p>`}
        </div>
      </dialog>`;
  }

  #body(source: HelpPublication, id: string, section: string) {
    const result = this.#index.value;
    if (result?.status === "signed-out" || result?.status === "not-installed") return nothing;
    if (result?.status === "failed") {
      return html`<p role="alert">Help for ${source.label} could not be loaded.</p>
        <button type="button" @click=${() => this.#index.retry()}>Try again</button>`;
    }
    const page = result?.status === "ready" && result.data.find((item) => item.id === id);
    if (!page) return html`<p role="status" aria-busy="true">Loading help…</p>`;
    return html`<help-article-view .runtime=${this.runtime ?? runtimeFor(this.ownerDocument)}
      .page=${page} .source=${source} .section=${section}></help-article-view>`;
  }
}

export { HelpPanel as element };
