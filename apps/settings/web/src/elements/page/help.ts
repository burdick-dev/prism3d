import type { LitElement } from "lit";
import { html, type ReactiveController } from "lit";
import { settingsRuntime } from "../../settings-runtime";

type Panel = { readonly status: "loading" | "failed" } | { readonly status: "ready"; readonly element: HTMLElement };

/** One placement per visit, independent of the category panes and their visibility. */
export class VisitHelp implements ReactiveController {
  #state: Panel | undefined;
  #trigger: HTMLElement | undefined;
  #entry = "";

  constructor(private readonly visit: LitElement) {
    visit.addController(this);
  }

  hostConnected() {
    this.visit.addEventListener("learn-more", this.#open);
    this.visit.addEventListener("close-help", this.#close);
  }

  hostDisconnected() {
    this.visit.removeEventListener("learn-more", this.#open);
    this.visit.removeEventListener("close-help", this.#close);
    this.#state = undefined;
    this.#trigger = undefined;
  }

  #open = (event: Event) => {
    if (!(event instanceof CustomEvent) || typeof event.detail !== "string" || !(event.target instanceof HTMLElement))
      return;
    this.#trigger = event.target;
    this.#entry = event.detail;
    if (this.#state?.status === "ready") this.#state.element.setAttribute("entry", this.#entry);
    else if (this.#state?.status !== "loading") void this.#place();
  };

  #close = () => {
    this.#state = undefined;
    this.visit.requestUpdate();
    this.#trigger?.focus({ preventScroll: true });
    this.#trigger = undefined;
  };

  async #place() {
    const loading: Panel = { status: "loading" };
    this.#state = loading;
    this.visit.requestUpdate();
    try {
      const element = await settingsRuntime(this.visit).place("help", "help-panel");
      if (this.#state !== loading) return;
      element.setAttribute("entry", this.#entry);
      this.#state = { status: "ready", element };
    } catch {
      if (this.#state !== loading) return;
      this.#state = { status: "failed" };
    }
    this.visit.requestUpdate();
  }

  render() {
    const state = this.#state;
    if (!state) return null;
    if (state.status === "ready") return state.element;
    return html`<div class="settings-page-help-status">
      ${state.status === "loading" ? html`<p role="status">Loading help…</p>` : html`<p role="alert">Help could not load. Reload the page to try again.</p>`}
      <button type="button" @click=${this.#close}>Close help</button>
    </div>`;
  }
}
