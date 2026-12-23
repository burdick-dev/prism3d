import { runtimeFor } from "@prism3d/shared/runtime";
import "./card.css";

type Parts = Readonly<{
  machine: HTMLElement;
  tools: HTMLElement;
  summary: HTMLElement;
  details: HTMLElement;
  actions: HTMLElement;
}>;

// Test publication: preserve only public attributes and caller-supplied nodes, not owner markup.
class StandInCard extends HTMLElement {
  static readonly observedAttributes = ["printer-name", "model-name", "state"];
  readonly #article = document.createElement("article");
  readonly #name = document.createElement("h2");
  readonly #model = document.createElement("span");

  connectedCallback() {
    if (!this.#article.parentNode) this.setCardParts();
  }

  attributeChangedCallback() {
    const name = this.getAttribute("printer-name") ?? "";
    this.#article.setAttribute("aria-label", name);
    this.#name.textContent = name;
    this.#model.textContent = this.getAttribute("model-name");
  }

  setCardParts(parts?: Parts) {
    const identity = [this.#name, this.#model];
    this.#article.replaceChildren(
      ...(parts ? [parts.machine, ...identity, parts.tools, parts.summary, parts.details, parts.actions] : identity),
    );
    this.replaceChildren(this.#article);
  }

  placeSpool() {
    return runtimeFor(this.ownerDocument).place("filament", "filament-spool");
  }
}

export { StandInCard as element };
