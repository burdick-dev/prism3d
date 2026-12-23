import { html, type ReactiveController, type ReactiveControllerHost } from "lit";

let nextId = 0;

interface Question {
  readonly title: string;
  readonly detail: string;
  readonly action: string;
  readonly waiting: string;
  readonly busy: boolean;
  readonly notice: { readonly code: string; readonly message: string } | undefined;
  readonly cancel: () => void;
  readonly confirm: () => void;
}

/** A hidden category keeps the question, but releases the native modal's focus trap. */
export class Confirmation implements ReactiveController {
  private readonly id = `settings-confirm-${++nextId}`;
  private opener: HTMLElement | null = null;
  private visible = false;
  private question: Question | undefined;

  constructor(private readonly host: ReactiveControllerHost & HTMLElement) {
    host.addController(this);
  }

  private get dialog() {
    return this.host.querySelector<HTMLDialogElement>(`#${this.id}`);
  }

  ask(event: Event) {
    this.opener = event.currentTarget instanceof HTMLElement ? event.currentTarget : null;
  }

  hostUpdated() {
    const dialog = this.dialog;
    if (this.visible && dialog && !dialog.open) dialog.showModal();
    else if (!this.visible && dialog?.open) {
      dialog.close();
      this.opener?.focus();
    }
  }

  hostDisconnected() {
    this.dismiss();
  }

  dismiss() {
    if (this.dialog?.open) this.dialog.close();
    this.opener?.focus();
    this.opener = null;
  }

  private cancel = (event: Event) => {
    event.preventDefault();
    if (!this.question?.busy) this.question?.cancel();
  };

  private backdrop = (event: Event) => {
    if (event.target === event.currentTarget) this.cancel(event);
  };

  view(owner: "people" | "network", question: Question, visible: boolean) {
    this.visible = visible;
    this.question = question;
    return html`
      <dialog id=${this.id} role="alertdialog" class="settings-page-${owner}-confirm"
        aria-modal="true" aria-labelledby="${this.id}-title" aria-describedby="${this.id}-detail"
        @cancel=${this.cancel} @click=${this.backdrop}>
        <div class="settings-page-${owner}-confirm-body">
          <h2 class="settings-page-${owner}-confirm-title" id="${this.id}-title">${question.title}</h2>
          <p class="settings-page-${owner}-confirm-detail" id="${this.id}-detail">${question.detail}</p>
          ${
            question.notice
              ? html`<p class="banner" role="alert" data-code=${question.notice.code}>${question.notice.message}</p>`
              : ""
          }
          <div class="actions settings-page-${owner}-confirm-actions">
            <button type="button" class="secondary" autofocus @click=${this.cancel}>Cancel</button>
            <button type="button" class="danger" ?disabled=${question.busy} @click=${question.confirm}>
              ${question.busy ? question.waiting : question.action}
            </button>
          </div>
        </div>
      </dialog>`;
  }
}
