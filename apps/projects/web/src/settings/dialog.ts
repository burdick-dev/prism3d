import { html, type LitElement, nothing } from "lit";
import { settingsId } from "./ui";

type Dialog = {
  heading: string;
  busy: boolean;
  cancel: () => void;
  className: string;
  body: unknown;
  fallbackFocus: () => HTMLElement | null;
  initialFocus?: string | undefined;
};

/** The dialog's draft lives with its panel; hiding a tab only releases modality. */
export class ProjectsDialog {
  private readonly id = settingsId("dialog");
  private readonly title = settingsId("dialog-title");
  private opener: HTMLElement | undefined;
  private fallback: Dialog["fallbackFocus"] | undefined;
  private focusKey: string | undefined;
  private restoring = false;

  constructor(private readonly host: LitElement) {}

  remember(trigger: EventTarget | null) {
    if (trigger instanceof HTMLElement) this.opener = trigger;
  }

  render(options: Dialog | undefined) {
    if (!options) return nothing;
    const { heading, busy, className, body, fallbackFocus, cancel } = options;
    this.fallback = fallbackFocus;
    return html`<dialog id=${this.id} class="dialog projects-settings-dialog ${className}" aria-labelledby=${this.title}
      @cancel=${(event: Event) => {
        event.preventDefault();
        if (!busy) cancel();
      }}>
      <div class="dialog-body projects-settings-dialog-body">
        <h2 class="projects-settings-dialog-title" id=${this.title} tabindex="-1">${heading}</h2>
        ${body}
      </div>
    </dialog>`;
  }

  sync(visible: boolean, options?: Pick<Dialog, "heading" | "initialFocus">) {
    const dialog = this.host.querySelector<HTMLDialogElement>(`#${this.id}`);
    if (!visible || !dialog) {
      if (dialog?.open) dialog.close();
      this.focusKey = undefined;
      if (visible && this.restoring) this.restoreFocus();
      return;
    }
    if (!dialog.open) this.show(dialog);
    this.focus(dialog, options);
  }

  private show(dialog: HTMLDialogElement) {
    const active = this.host.ownerDocument.activeElement;
    if (!this.restoring && !this.opener && active instanceof HTMLElement) this.opener = active;
    dialog.showModal();
    this.restoring = true;
  }

  private focus(dialog: HTMLDialogElement, options?: Pick<Dialog, "heading" | "initialFocus">) {
    const key = `${options?.heading ?? ""}:${options?.initialFocus ?? ""}`;
    if (this.focusKey === key) return;
    this.focusKey = key;
    const target = dialog.querySelector<HTMLElement>(options?.initialFocus ?? "h2");
    target?.focus();
  }

  private restoreFocus() {
    const target = this.opener?.isConnected && !this.opener.matches(":disabled") ? this.opener : this.fallback?.();
    target?.focus();
    this.opener = undefined;
    this.fallback = undefined;
    this.restoring = false;
  }
}
