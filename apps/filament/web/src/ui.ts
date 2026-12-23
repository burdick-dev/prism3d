import { html, nothing, type ReactiveController, type ReactiveControllerHost } from "lit";

let nextId = 0;
export const uniqueId = (prefix = "control") => `filament-${prefix}-${++nextId}`;
export const narrowViewport = () => window.matchMedia("(max-width: 719px)").matches;

/** Resize changes layouts that need different content rather than just CSS columns. */
export class NarrowViewport implements ReactiveController {
  readonly #media = window.matchMedia("(max-width: 719px)");

  constructor(private readonly host: ReactiveControllerHost) {
    host.addController(this);
  }

  get value() {
    return this.#media.matches;
  }

  hostConnected() {
    this.#media.addEventListener("change", this.#resize);
  }

  hostDisconnected() {
    this.#media.removeEventListener("change", this.#resize);
  }

  #resize = () => this.host.requestUpdate();
}

export function banner(content: unknown, code?: string) {
  return html`<p class="banner filament-inventory-banner" role="alert" data-error=${code ?? nothing}>${content}</p>`;
}
