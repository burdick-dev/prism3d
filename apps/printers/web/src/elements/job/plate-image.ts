import { html } from "lit";
import { keyed } from "lit/directives/keyed.js";
import { createRef, ref } from "lit/directives/ref.js";
import "./plate-image.css";

export class PlateImage {
  private readonly dialog = createRef<HTMLDialogElement>();
  private readonly opener = createRef<HTMLButtonElement>();

  render(src: string, name: string) {
    return keyed(
      src,
      html`
      <button ${ref(this.opener)} type="button" class="printers-job-thumb"
        aria-label=${`Plate image for ${name}, larger`} aria-haspopup="dialog" @click=${this.open}>
        <img class="printers-job-thumb-image" src=${src} alt="">
      </button>
      <dialog ${ref(this.dialog)} class="dialog printers-job-plate-view" aria-label=${`Plate image for ${name}`}
        @cancel=${this.cancel} @click=${this.backdrop}>
        <img class="printers-job-plate-picture" src=${src} alt=${`${name} on the plate, as the slicer drew it`}>
        <button type="button" class="printers-job-button printers-job-plate-close" @click=${this.close}>Close</button>
      </dialog>
    `,
    );
  }

  disconnect() {
    const dialog = this.dialog.value;
    if (dialog?.open) dialog.close();
  }

  private readonly open = () => {
    const dialog = this.dialog.value;
    if (dialog && !dialog.open) dialog.showModal();
  };

  private readonly close = () => {
    this.dialog.value?.close();
    this.opener.value?.focus();
  };

  private readonly cancel = (event: Event) => {
    event.preventDefault();
    this.close();
  };

  private readonly backdrop = (event: Event) => {
    if (event.target === event.currentTarget) this.close();
  };
}
