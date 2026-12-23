import { html, nothing, type ReactiveController, type ReactiveControllerHost, type TemplateResult } from "lit";
import { createRef, ref } from "lit/directives/ref.js";

const SHEET = "(max-width: 599.98px)";
const EDGE = 8;
let instances = 0;

interface Host extends HTMLElement, ReactiveControllerHost {}

interface Connection {
  readonly key: string;
  readonly title: string;
  readonly label: string | TemplateResult;
  readonly state?: "fresh" | "stale" | "fallback";
  readonly body: TemplateResult;
}

const openPills = new WeakMap<Document, ConnectionPill>();

/** One connection disclosure per document, anchored on desktop and a native sheet on phones. */
export class ConnectionPill implements ReactiveController {
  private readonly id = `printers-card-connection-${++instances}`;
  private readonly trigger = createRef<HTMLButtonElement>();
  private readonly dialog = createRef<HTMLDialogElement>();
  private key: string | undefined;
  private rendered = false;
  private stops: AbortController | undefined;
  private resize: ResizeObserver | undefined;
  private shown: HTMLDialogElement | undefined;
  private opened = false;
  private media: MediaQueryList | undefined;

  constructor(private readonly host: Host) {
    host.addController(this);
  }

  hostUpdate() {
    this.rendered = false;
  }

  hostUpdated() {
    const dialog = this.dialog.value;
    if (!this.rendered || !dialog) {
      this.close(false);
      return;
    }
    if (!this.opened || this.shown === dialog) return;
    this.shown = dialog;
    this.bind();
    this.present();
  }

  hostDisconnected() {
    this.close(false);
  }

  render(view: Connection) {
    this.rendered = true;
    if (view.key !== this.key) {
      this.close(false);
      this.key = view.key;
    }
    return html`<div class="printers-card-connection-anchor">
      <button type="button" class="connection-pill printers-card-connection-pill" ${ref(this.trigger)}
        data-state=${view.state ?? nothing} aria-haspopup="dialog" aria-controls=${this.opened ? this.id : nothing}
        aria-expanded=${this.opened ? "true" : "false"} @click=${this.toggle}>${view.label}</button>
      ${this.opened ? this.panel(view) : nothing}
    </div>`;
  }

  private panel(view: Connection) {
    return html`<dialog class="printers-card-connection-dialog" id=${this.id} aria-label=${view.title}
      tabindex="-1" ${ref(this.dialog)} @cancel=${this.cancel}>
      <div class="printers-card-connection-body">
        <header class="printers-card-connection-head">
          <h4 class="printers-card-connection-title">${view.title}</h4>
          <button type="button" class="printers-card-connection-close" aria-label="Close" @click=${this.cancel}>
            <svg viewBox="0 0 16 16" width="16" height="16" aria-hidden="true"><path d="M4 4l8 8M12 4l-8 8"></path></svg>
          </button>
        </header>
        ${view.body}
      </div>
    </dialog>`;
  }

  private toggle = () => {
    if (this.opened) {
      this.close(true);
      return;
    }
    const doc = this.host.ownerDocument;
    openPills.get(doc)?.close(false);
    openPills.set(doc, this);
    this.opened = true;
    this.host.requestUpdate();
  };

  private cancel = (event: Event) => {
    event.preventDefault();
    this.close(true);
  };

  private close(restoreFocus: boolean) {
    if (!this.opened) return;
    this.opened = false;
    const doc = this.host.ownerDocument;
    if (openPills.get(doc) === this) openPills.delete(doc);
    this.stops?.abort();
    this.resize?.disconnect();
    this.stops = undefined;
    this.resize = undefined;
    this.media = undefined;
    this.shown?.close();
    this.shown = undefined;
    if (restoreFocus) this.trigger.value?.focus({ preventScroll: true });
    if (this.host.isConnected) this.host.requestUpdate();
  }

  private bind() {
    const doc = this.host.ownerDocument;
    const viewport = doc.defaultView;
    const listeners = new AbortController();
    this.stops = listeners;
    const options = { signal: listeners.signal };
    doc.addEventListener("keydown", this.escape, options);
    doc.addEventListener("mousedown", this.outside, options);
    this.media = viewport?.matchMedia(SHEET);
    this.media?.addEventListener("change", this.present, options);
    viewport?.addEventListener("resize", this.measure, options);
    if (this.shown && typeof ResizeObserver !== "undefined") {
      this.resize = new ResizeObserver(this.measure);
      this.resize.observe(this.shown);
    }
  }

  private escape = (event: KeyboardEvent) => {
    if (event.key !== "Escape") return;
    event.stopPropagation();
    this.cancel(event);
  };

  private outside = (event: MouseEvent) => {
    const dialog = this.shown;
    const target = event.target;
    if (!dialog || !(target instanceof Node)) return;
    if (target === dialog || !dialog.parentElement?.contains(target)) this.close(false);
  };

  private present = () => {
    const dialog = this.shown;
    if (!dialog) return;
    if (dialog.open) dialog.close();
    const sheet = this.media?.matches === true;
    dialog.classList.toggle("printers-card-connection-sheet", sheet);
    if (sheet) dialog.showModal();
    else {
      dialog.setAttribute("open", "");
      dialog.focus({ preventScroll: true });
    }
    this.measure();
  };

  private measure = () => {
    const dialog = this.shown;
    const button = this.trigger.value;
    const viewport = this.host.ownerDocument.defaultView;
    if (!dialog || !button || !viewport || this.media?.matches) return;
    const box = button.getBoundingClientRect();
    const preferred = viewport.innerHeight - box.bottom - 2 * EDGE;
    const above = box.top - 2 * EDGE;
    const flipped = dialog.scrollHeight > preferred && (dialog.scrollHeight <= above || above > preferred);
    const centered = box.left + (box.width - dialog.offsetWidth) / 2;
    const left = Math.max(EDGE, Math.min(centered, viewport.innerWidth - EDGE - dialog.offsetWidth));
    dialog.style.setProperty("--connection-room", `${Math.max(0, flipped ? above : preferred)}px`);
    dialog.style.setProperty("--connection-shift", `${left - box.left}px`);
    dialog.toggleAttribute("data-above", flipped);
  };
}

export function connectionDetails(rows: ReadonlyArray<readonly [string, string]>) {
  return html`<dl class="connection-details printers-card-connection-details">${rows.map(
    ([term, value]) => html`
    <dt class="printers-card-connection-term">${term}</dt>
    <dd class="printers-card-connection-value">${value}</dd>
  `,
  )}</dl>`;
}
