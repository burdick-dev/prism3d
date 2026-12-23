import { html, type ReactiveControllerHost } from "lit";
import { intakeClass, intakeId } from "./ui";

/** Local dialog lifecycle. The caller keeps the draft independent of the invoking row. */
export class IntakeDialog {
  private readonly id = intakeId("dialog");
  private readonly title = intakeId("dialog-title");
  private shown: HTMLDialogElement | undefined;
  private trigger: HTMLElement | undefined;

  constructor(private readonly host: ReactiveControllerHost & HTMLElement) {}

  remember(trigger: EventTarget | null) {
    this.trigger = trigger instanceof HTMLElement ? trigger : undefined;
  }

  render(title: string, content: unknown, cancel: () => void, busy: boolean, wide = false) {
    return html`<dialog id=${this.id} class=${`dialog ${intakeClass("dialog")}`} aria-labelledby=${this.title}
      data-review=${String(wide)} closedby=${busy ? "none" : "closerequest"}
      @cancel=${(event: Event) => {
        if (event.target !== event.currentTarget) return;
        event.preventDefault();
        if (!busy) cancel();
      }}
      @close=${(event: Event) => {
        if (
          !(event.currentTarget instanceof HTMLDialogElement) ||
          event.currentTarget.open ||
          event.currentTarget !== this.shown
        )
          return;
        if (busy) event.currentTarget.showModal();
        else cancel();
      }}>
      <div class=${`dialog-body ${intakeClass("dialog-body")}`}>
        <h2 id=${this.title} tabindex="-1">${title}</h2>
        ${content}
      </div>
    </dialog>`;
  }

  show() {
    const dialog = this.host.querySelector<HTMLDialogElement>(`#${this.id}`);
    if (!dialog || dialog.open) return;
    this.shown = dialog;
    dialog.showModal();
    dialog.querySelector<HTMLElement>(`#${this.title}`)?.focus();
  }

  release(restore = false, fallback?: HTMLElement | null) {
    const dialog = this.shown;
    this.shown = undefined;
    if (dialog?.open) dialog.close();
    if (restore) (this.trigger?.isConnected ? this.trigger : fallback)?.focus({ preventScroll: true });
    this.trigger = undefined;
  }
}
