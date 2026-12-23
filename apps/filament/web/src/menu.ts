import { html, nothing, type ReactiveController, type ReactiveControllerHost } from "lit";
import { uniqueId } from "./ui";

export type MenuItem = { label: string; action: () => void };

/** A choice or Escape closes the list and restores focus to its trigger. */
export class Menu implements ReactiveController {
  readonly #id = uniqueId("menu");
  #open = false;
  #trigger: HTMLButtonElement | undefined;

  constructor(private readonly host: ReactiveControllerHost) {
    host.addController(this);
  }

  hostConnected() {
    document.addEventListener("mousedown", this.#outside);
  }

  hostDisconnected() {
    document.removeEventListener("mousedown", this.#outside);
    this.#trigger = undefined;
    this.#open = false;
  }

  #change(open: boolean, restore = false) {
    this.#open = open;
    if (restore) this.#trigger?.focus();
    this.host.requestUpdate();
  }

  #outside = (event: MouseEvent) => {
    if (this.#open && event.target instanceof Node && !this.#trigger?.parentElement?.contains(event.target)) {
      this.#change(false);
    }
  };

  #toggle = (event: MouseEvent) => {
    if (!(event.currentTarget instanceof HTMLButtonElement)) return;
    this.#trigger = event.currentTarget;
    this.#change(!this.#open);
  };

  #escape = (event: KeyboardEvent) => {
    if (this.#open && event.key === "Escape") {
      event.preventDefault();
      this.#change(false, true);
    }
  };

  render(trigger: unknown, className: string, items: readonly MenuItem[]) {
    return html`<div class="more-menu filament-inventory-menu" @keydown=${this.#escape}>
      <button type="button" class=${className} aria-haspopup="menu" aria-expanded=${this.#open}
        aria-controls=${this.#open ? this.#id : nothing} @click=${this.#toggle}>${trigger}</button>
      ${
        this.#open
          ? html`<div id=${this.#id} role="menu" class="more-menu-list filament-inventory-menu-list">
        ${items.map(
          ({ label, action }) => html`<button type="button" role="menuitem"
          class="filament-inventory-menu-item" @click=${() => {
            this.#change(false, true);
            action();
          }}>${label}</button>`,
        )}
      </div>`
          : nothing
      }
    </div>`;
  }
}
