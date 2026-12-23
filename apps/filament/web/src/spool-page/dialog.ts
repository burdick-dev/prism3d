import { html, LitElement, type TemplateResult } from "lit";

interface DialogOptions {
  readonly title: string;
  readonly detail: string;
  readonly className?: string;
  readonly scope?: string;
  readonly onClose: () => void;
  readonly body: TemplateResult;
}

let count = 0;

/** A native modal, positioned as a sheet on a phone by the route stylesheet. */
class SpoolDialog extends LitElement {
  static override properties = { options: { attribute: false } };
  declare options: DialogOptions;
  private readonly dialogId = `filament-spool-dialog-${++count}`;
  private opener: HTMLElement | null = null;

  protected override createRenderRoot() {
    return this;
  }

  override disconnectedCallback() {
    const modal = this.querySelector("dialog");
    if (modal?.open) modal.close();
    this.opener?.focus();
    this.opener = null;
    super.disconnectedCallback();
  }

  protected override updated() {
    const modal = this.querySelector("dialog");
    if (!this.isConnected || !modal || modal.open) return;
    const active = this.ownerDocument.activeElement;
    this.opener = active instanceof HTMLElement ? active : null;
    modal.showModal();
  }

  protected override render() {
    const { title, detail, className = "", scope = "filament-spool-detail", onClose, body } = this.options;
    return html`
      <dialog class="dialog spool-dialog ${scope}-dialog ${className}" aria-modal="true"
        aria-labelledby=${`${this.dialogId}-title`} aria-describedby=${`${this.dialogId}-detail`}
        @cancel=${(event: Event) => {
          event.preventDefault();
          onClose();
        }}
      >
        <div class="spool-dialog-body ${scope}-dialog-body">
          <span class="sheet-handle ${scope}-sheet-handle" aria-hidden="true"></span>
          <div class="spool-dialog-title ${scope}-dialog-title">
            <h2 class=${`${scope}-dialog-heading`} id=${`${this.dialogId}-title`}>${title}</h2>
            <p class=${`${scope}-note`} id=${`${this.dialogId}-detail`}>${detail}</p>
          </div>
          ${body}
        </div>
      </dialog>`;
  }
}

customElements.define("filament-spool-dialog", SpoolDialog);

export function spoolDialog(options: DialogOptions) {
  return html`<filament-spool-dialog .options=${options}></filament-spool-dialog>`;
}
