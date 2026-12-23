import type { ReactiveController, ReactiveControllerHost } from "lit";

const closeDelay = 150;
const edge = 8;

/** One active slot panel; document listeners exist only while it is open. */
export class SlotPopover implements ReactiveController {
  id: string | undefined;
  private leaving: ReturnType<typeof setTimeout> | undefined;
  private listeners: AbortController | undefined;
  private observer: ResizeObserver | undefined;
  private popover: HTMLElement | null = null;

  constructor(
    private readonly host: ReactiveControllerHost & HTMLElement,
    private readonly panelId: (tileId: string) => string | undefined,
  ) {
    host.addController(this);
  }

  open(id: string) {
    this.stay();
    if (this.id === id) return;
    this.id = id;
    this.listen();
    this.host.requestUpdate();
  }

  close() {
    this.stay();
    this.listeners?.abort();
    this.listeners = undefined;
    this.observer?.disconnect();
    this.observer = undefined;
    this.popover = null;
    if (this.id === undefined) return;
    this.id = undefined;
    this.host.requestUpdate();
  }

  hostDisconnected() {
    this.close();
  }

  hostUpdated() {
    const panel = this.host.querySelector<HTMLElement>(".printers-filament-popover");
    if (panel === this.popover) return;
    this.observer?.disconnect();
    this.popover = panel;
    if (!panel) return;
    this.measure();
    if (typeof ResizeObserver !== "undefined") {
      this.observer = new ResizeObserver(this.measure);
      this.observer.observe(panel);
    }
  }

  restore(id: string) {
    this.trigger(id)?.focus();
  }

  leave() {
    if (this.leaving === undefined) this.leaving = setTimeout(() => this.close(), closeDelay);
  }

  private trigger(id: string) {
    const panelId = this.panelId(id);
    return panelId ? this.host.querySelector<HTMLButtonElement>(`button[aria-controls="${panelId}"]`) : null;
  }

  private inside(target: EventTarget | null) {
    return target instanceof Node && Boolean(this.trigger(this.id ?? "")?.parentElement?.contains(target));
  }

  private stay() {
    clearTimeout(this.leaving);
    this.leaving = undefined;
  }

  private listen() {
    if (this.listeners) return;
    this.listeners = new AbortController();
    const signal = this.listeners.signal;
    const document = this.host.ownerDocument;
    document.addEventListener("mouseover", this.pointer, { signal });
    document.addEventListener("focusin", this.focus, { signal });
    document.addEventListener("keydown", this.escape, { signal });
    document.defaultView?.addEventListener("resize", this.measure, { signal });
  }

  private pointer = (event: Event) => {
    if (this.inside(event.target)) this.stay();
    else this.leave();
  };

  private focus = (event: Event) => {
    if (this.inside(event.target)) this.stay();
    else this.close();
  };

  private escape = (event: KeyboardEvent) => {
    if (event.key !== "Escape" || this.id === undefined) return;
    if (this.inside(this.host.ownerDocument.activeElement)) this.restore(this.id);
    // If focusing the trigger opened the panel again, closing must be the last word.
    this.close();
  };

  private measure = () => {
    const panel = this.popover;
    const bounds = panel?.parentElement?.getBoundingClientRect();
    const view = this.host.ownerDocument.defaultView;
    if (!panel || !bounds || !view) return;
    const left = bounds.left + bounds.width / 2 - panel.offsetWidth / 2;
    const right = left + panel.offsetWidth;
    const shift = left < edge ? edge - left : right > view.innerWidth - edge ? view.innerWidth - edge - right : 0;
    const above = bounds.top - 2 * edge;
    const below = view.innerHeight - bounds.bottom - 2 * edge;
    const flipped = panel.scrollHeight > above && (panel.scrollHeight <= below || below > above);
    panel.classList.toggle("below", flipped);
    panel.style.setProperty("--shift", `${shift}px`);
    panel.style.setProperty("--room", `${Math.max(0, Math.floor(flipped ? below : above))}px`);
  };
}
