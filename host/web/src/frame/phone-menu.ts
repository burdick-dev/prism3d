import type { LitElement, ReactiveController } from "lit";

const narrowViewport = "(width < 900px)"; // Matches the frame's CSS breakpoint.

export class PhoneMenu implements ReactiveController {
  #open = false;
  #viewport: MediaQueryList | undefined;

  constructor(private readonly frame: LitElement) {
    frame.addController(this);
  }

  get open() {
    return this.#open;
  }

  hostDisconnected() {
    this.reset();
  }

  toggle = () => {
    if (this.open) return this.reset();
    const { ownerDocument: page } = this.frame;
    this.#open = true;
    this.#viewport = page.defaultView?.matchMedia(narrowViewport);
    this.#viewport?.addEventListener("change", this.#resize);
    page.addEventListener("click", this.#outside);
    this.frame.requestUpdate();
  };

  dismiss = () => {
    if (!this.open) return;
    this.reset();
    this.#menuButton()?.focus({ preventScroll: true });
  };

  leave = (event: FocusEvent) => {
    const sidebar = this.#sidebar();
    if (this.open && event.relatedTarget instanceof Node && !sidebar?.contains(event.relatedTarget)) this.reset();
  };

  reset() {
    if (!this.open) return;
    this.#open = false;
    this.#viewport?.removeEventListener("change", this.#resize);
    this.frame.ownerDocument.removeEventListener("click", this.#outside);
    this.frame.requestUpdate();
  }

  #sidebar() {
    return this.frame.querySelector(":scope > .sidebar");
  }

  #menuButton() {
    return this.#sidebar()?.querySelector<HTMLButtonElement>(".sidebar-menu-button");
  }

  #outside = (event: MouseEvent) => {
    const sidebar = this.#sidebar();
    // The hamburger itself can be gone already when this click reaches the document.
    if (!sidebar || event.composedPath().includes(sidebar)) return;
    const { activeElement, body } = this.frame.ownerDocument;
    if (activeElement === body || sidebar.contains(activeElement)) this.dismiss();
    else this.reset();
  };

  #resize = () => {
    if (this.#viewport?.matches) return;
    const { activeElement, body } = this.frame.ownerDocument;
    // Desktop CSS can blur a phone-only control before matchMedia notices the new width.
    const settings = this.#sidebar()?.querySelector(".sidebar-menu-settings");
    if (activeElement === body || activeElement === this.#menuButton() || activeElement === settings) {
      this.#sidebar()?.querySelector<HTMLButtonElement>(".sidebar-width-button")?.focus({ preventScroll: true });
    }
    this.reset();
  };
}
