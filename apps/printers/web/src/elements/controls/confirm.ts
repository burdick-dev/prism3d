import { html, nothing, type ReactiveController, type ReactiveControllerHost } from "lit";
import { jobTitle, type Printer } from "../../fleet-data/printers";
import { noticeName } from "../../fleet-data/requests";

export type Prompt = { kind: "remove" } | { kind: "stop"; job: string } | { kind: "power"; revision: string };

interface ConfirmHost extends HTMLElement, ReactiveControllerHost {}

let sequence = 0;

/** One native modal with a stable focus target even when a card menu closes. */
export class Confirmation implements ReactiveController {
  private readonly id = `printers-controls-confirm-${++sequence}`;
  private dialog: HTMLDialogElement | undefined;
  private opener: HTMLElement | undefined;
  prompt: Prompt | undefined;

  constructor(private readonly host: ConfirmHost) {
    host.addController(this);
  }

  show(prompt: Prompt, opener?: HTMLElement) {
    this.prompt = prompt;
    this.opener = opener;
    this.host.requestUpdate();
  }

  dismiss(restore = true) {
    if (!this.prompt) return;
    this.prompt = undefined;
    this.host.requestUpdate();
    if (!restore) this.opener = undefined;
  }

  hostUpdated() {
    const next = this.host.querySelector<HTMLDialogElement>(".printers-controls-confirm") ?? undefined;
    if (!next) {
      this.dialog?.close();
      if (this.opener?.isConnected) this.opener.focus();
      this.opener = undefined;
    } else if (!next.open) {
      next.showModal();
      next.querySelector<HTMLElement>("[autofocus]")?.focus();
    }
    this.dialog = next;
  }

  hostDisconnected() {
    this.prompt = undefined;
    this.opener = undefined;
    this.dialog?.close();
    this.dialog = undefined;
  }

  render(printer: Printer, busy: boolean, notice: string | null, submit: () => void) {
    if (!this.prompt) return nothing;
    const { title, body, cancel = "Cancel", confirm, pending } = copy(this.prompt, printer);
    const dismiss = () => {
      if (!busy) this.dismiss();
    };
    const cancelEvent = (event: Event) => {
      event.preventDefault();
      dismiss();
    };
    const backdrop = (event: Event) => {
      if (event.target === event.currentTarget) dismiss();
    };
    return html`
      <dialog class="printers-controls-confirm" role="alertdialog" aria-modal="true"
        aria-labelledby=${`${this.id}-title`} aria-describedby=${`${this.id}-detail`}
        @cancel=${cancelEvent} @click=${backdrop}>
        <div class="printers-controls-confirm-body">
          <h2 class="printers-controls-confirm-title" id=${`${this.id}-title`}>${title}</h2>
          <p class="printers-controls-confirm-detail" id=${`${this.id}-detail`}>${body}</p>
          ${message(notice)}
          <div class="printers-controls-confirm-actions">
            <button type="button" class="secondary" autofocus @click=${dismiss}>${cancel}</button>
            <button type="button" class="danger" ?disabled=${busy} @click=${submit}>${busy ? pending : confirm}</button>
          </div>
        </div>
      </dialog>`;
  }
}

export function message(notice: string | null) {
  return notice
    ? html`<p class="printers-controls-notice" role="alert" data-error=${noticeName(notice) ?? nothing}>${notice}</p>`
    : nothing;
}

function copy(prompt: Prompt, printer: Printer) {
  switch (prompt.kind) {
    case "stop":
      return {
        title: `Stop the print on ${printer.name}?`,
        body: `${jobTitle(printer)} stops now and cannot be resumed. The part stays on the bed.`,
        cancel: "Keep printing",
        confirm: "Stop print",
        pending: "Stopping…",
      };
    case "power":
      return {
        title: `Turn off ${printer.name}?`,
        body: "This cuts power at the plug without waiting for the printer to stop or cool. An active print will be interrupted and the printer’s cooling fans will stop.",
        confirm: "Turn power off",
        pending: "Turning off…",
      };
    case "remove":
      return {
        title: `Remove ${printer.name}?`,
        body: `Prism3D stops watching this printer and forgets its address and API key. Nothing on the printer changes, and you can add it again later.${
          printer.model.protocol === "prusalink"
            ? " This removes PrusaLink for the workshop. Personal Prusa Connect printers and private cameras are kept."
            : ""
        }`,
        confirm: "Remove printer",
        pending: "Removing…",
      };
    default: {
      const invalid: never = prompt;
      return invalid;
    }
  }
}
