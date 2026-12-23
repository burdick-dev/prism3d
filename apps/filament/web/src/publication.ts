import { runtimeFor } from "@prism3d/shared/runtime";
import { html, LitElement, nothing, type PropertyValues } from "lit";

type Configure = (node: HTMLElement) => void;

/** Place another element using the document's normal publication loader. */
export function publication(tag: string, configure: Configure) {
  return html`<filament-placement class="filament-inventory-placement" .tag=${tag}
    .configure=${configure}></filament-placement>`;
}

class Placement extends LitElement {
  static override properties = {
    tag: { attribute: false },
    configure: { attribute: false },
    problem: { state: true },
  };

  declare tag: string;
  declare configure: Configure;
  declare private problem: boolean;
  #node: HTMLElement | undefined;
  #generation = 0;

  protected override createRenderRoot() {
    return this;
  }

  protected override render() {
    if (this.problem)
      return html`<p role="alert">This part of Filament could not load. Reload the page to try again.</p>`;
    return this.#node ?? nothing;
  }

  override connectedCallback() {
    super.connectedCallback();
    if (this.hasUpdated && !this.#node) void this.#place();
  }

  override disconnectedCallback() {
    this.#generation++;
    super.disconnectedCallback();
  }

  protected override updated(changed: PropertyValues) {
    if (changed.has("tag")) {
      this.#node = undefined;
      this.problem = false;
      this.requestUpdate();
      if (this.isConnected) void this.#place();
    } else if (this.#node && changed.has("configure")) {
      this.configure(this.#node);
    }
  }

  async #place() {
    const generation = ++this.#generation;
    try {
      const node = await runtimeFor(this.ownerDocument).place("filament", this.tag);
      if (generation !== this.#generation) return;
      this.configure(node);
      this.#node = node;
      this.requestUpdate();
    } catch {
      if (generation === this.#generation) this.problem = true;
    }
  }
}

customElements.define("filament-placement", Placement);
