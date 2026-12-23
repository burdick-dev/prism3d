import { html, LitElement } from "lit";

/** A named help button whose tooltip responds to mouse, keyboard and touch. */
export function infoTip(label: string, text: string, id: string) {
  return html`<filament-info-tip class="filament-inventory-tip" .label=${label} .text=${text}
    .tipId=${id}></filament-info-tip>`;
}

class InfoTip extends LitElement {
  static override properties = {
    label: { attribute: false },
    text: { attribute: false },
    tipId: { attribute: false },
  };

  declare label: string;
  declare text: string;
  declare tipId: string;
  #hovered = false;
  #focused = false;
  #tapped = false;

  protected override createRenderRoot() {
    return this;
  }

  override connectedCallback() {
    super.connectedCallback();
    this.addEventListener("pointerenter", this.#enter);
    this.addEventListener("pointerleave", this.#leave);
    this.ownerDocument.addEventListener("keydown", this.#key);
  }

  override disconnectedCallback() {
    this.removeEventListener("pointerenter", this.#enter);
    this.removeEventListener("pointerleave", this.#leave);
    this.ownerDocument.removeEventListener("keydown", this.#key);
    super.disconnectedCallback();
  }

  #close() {
    this.#hovered = false;
    this.#focused = false;
    this.#tapped = false;
    this.requestUpdate();
  }

  #hover(event: PointerEvent, on: boolean) {
    if (event.pointerType !== "mouse") return;
    this.#hovered = on;
    this.requestUpdate();
  }

  #enter = (event: PointerEvent) => this.#hover(event, true);
  #leave = (event: PointerEvent) => this.#hover(event, false);
  #key = (event: KeyboardEvent) => {
    if (event.key === "Escape" && this.#open) this.#close();
  };

  #focus(on: boolean) {
    this.#focused = on;
    if (!on) this.#tapped = false;
    this.requestUpdate();
  }

  #tap() {
    if (this.#tapped) {
      this.#close();
    } else {
      this.#tapped = true;
      this.requestUpdate();
    }
  }

  get #open() {
    return this.#hovered || this.#focused || this.#tapped;
  }

  protected override render() {
    return html`<button type="button" class="filament-inventory-tip-button" aria-label=${this.label}
      aria-describedby=${this.tipId} @focus=${() => this.#focus(true)} @blur=${() => this.#focus(false)}
      @click=${this.#tap}>ⓘ</button>
    <span class="filament-inventory-tip-text" id=${this.tipId} role="tooltip" ?hidden=${!this.#open}>${this.text}</span>`;
  }
}

customElements.define("filament-info-tip", InfoTip);
