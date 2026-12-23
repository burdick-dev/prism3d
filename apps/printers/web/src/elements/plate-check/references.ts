import { html, nothing, type ReactiveController } from "lit";
import { type Calibration, maxReferences, type Reference } from "./model";
import { photo } from "./photo";

type ReferenceDialog =
  | { readonly kind: "view" | "remove"; readonly reference: Reference; readonly opener: HTMLButtonElement }
  | undefined;

export class References implements ReactiveController {
  private selection: ReferenceDialog;
  private dialog: HTMLDialogElement | undefined;

  constructor(
    private readonly host: HTMLElement & { requestUpdate(): void },
    private readonly uid: string,
  ) {}

  hostUpdated() {
    this.dialog = this.host.querySelector<HTMLDialogElement>("dialog.printers-plate-check-dialog") ?? undefined;
    if (this.dialog && !this.dialog.open) {
      this.dialog.showModal();
      this.dialog.querySelector<HTMLButtonElement>("[autofocus]")?.focus();
    }
  }

  hostDisconnected() {
    this.close("none");
  }

  close(restore: "opener" | "library" | "none" = "opener") {
    const selection = this.selection;
    if (!selection) return;
    this.selection = undefined;
    if (this.dialog?.open) this.dialog.close();
    if (restore === "opener" && selection.opener.isConnected) selection.opener.focus();
    if (restore === "library" || (restore === "opener" && this.host.ownerDocument.activeElement !== selection.opener)) {
      this.host.querySelector<HTMLElement>(`#${this.uid}-library`)?.focus();
    }
    this.host.requestUpdate();
  }

  private open(kind: "view" | "remove", reference: Reference, { currentTarget }: MouseEvent) {
    if (!(currentTarget instanceof HTMLButtonElement)) return;
    this.selection = { kind, reference, opener: currentTarget };
    this.host.requestUpdate();
  }

  render(data: Calibration, editing: boolean, busy: boolean, remove: (id: Reference["id"]) => void) {
    return html`<section class="printers-plate-check-card">
      <h2 class="printers-plate-check-heading" id=${`${this.uid}-library`} tabindex="-1">
        Empty references (${data.references.length}/${maxReferences})
      </h2>
      ${data.references.length === 0 ? html`<p class="printers-plate-check-hint">No empty references yet.</p>` : nothing}
      ${data.references.map((ref) => this.row(ref, editing, busy))}
      ${this.modal(data, remove)}
    </section>`;
  }

  private row(ref: Reference, editing: boolean, busy: boolean) {
    return html`<div class="printers-plate-check-row">
      <button type="button" class="printers-plate-check-thumb" aria-label=${`View ${ref.name}`} ?disabled=${busy}
        @click=${(event: MouseEvent) => this.open("view", ref, event)}>
        <img class="printers-plate-check-thumb-image" src=${ref.image} alt="">
        ${ref.name}
        ${editing ? nothing : html`<span class="printers-plate-check-thumb-view">View</span>`}
      </button>
      ${
        editing
          ? html`<button type="button" class="printers-plate-check-button printers-plate-check-secondary" aria-label=${`Remove ${ref.name}`}
          ?disabled=${busy} @click=${(event: MouseEvent) => this.open("remove", ref, event)}>Remove</button>`
          : nothing
      }
    </div>`;
  }

  private modal(data: Calibration, remove: (id: Reference["id"]) => void) {
    const selected = this.selection;
    if (!selected) return nothing;
    const { kind, reference } = selected;
    const title = `${this.uid}-dialog-title`;
    const cancel = (event: Event) => {
      event.preventDefault();
      this.close();
    };
    if (kind === "view") {
      return html`<dialog class="printers-plate-check-dialog printers-plate-check-reference-dialog" aria-labelledby=${title} @cancel=${cancel}>
        <div class="printers-plate-check-dialog-body">
          <h2 class="printers-plate-check-dialog-title" id=${title}>${reference.name}</h2>
          ${photo({ area: data.area, image: reference.image, alt: `Empty reference: ${reference.name}` })}
          <button type="button" class="printers-plate-check-button" autofocus @click=${() => this.close()}>Close</button>
        </div>
      </dialog>`;
    }
    const detail = `${this.uid}-dialog-detail`;
    return html`<dialog class="printers-plate-check-dialog" role="alertdialog" aria-modal="true" aria-labelledby=${title}
      aria-describedby=${detail} @cancel=${cancel} @click=${(event: MouseEvent) => {
        if (event.target === event.currentTarget) this.close();
      }}>
      <div class="printers-plate-check-dialog-body">
        <h2 class="printers-plate-check-dialog-title" id=${title}>Remove ${reference.name}?</h2>
        <p class="printers-plate-check-hint" id=${detail}>This empty reference will no longer be used for plate checks.</p>
        <div class="printers-plate-check-buttons printers-plate-check-dialog-actions">
          <button type="button" class="printers-plate-check-button printers-plate-check-secondary" autofocus @click=${() => this.close()}>Cancel</button>
          <button type="button" class="printers-plate-check-button printers-plate-check-danger" @click=${() => {
            this.close("library");
            remove(reference.id);
          }}>Confirm removal</button>
        </div>
      </div>
    </dialog>`;
  }
}
