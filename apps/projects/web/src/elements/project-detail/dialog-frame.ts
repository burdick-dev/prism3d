import { html, nothing } from "lit";

type Frame = {
  id: string;
  titleId: string;
  title: string;
  busy: boolean;
  quickClose: boolean;
  close: () => void;
  body: unknown;
};

export function detailDialog({ id, titleId, title, busy, quickClose, close, body }: Frame) {
  return html`<dialog id=${id} class="dialog projects-project-detail-modal" aria-labelledby=${titleId}
    @cancel=${(event: Event) => {
      event.preventDefault();
      if (!busy) close();
    }}>
    <div class="dialog-body projects-project-detail-modal-body">
      <div class="projects-project-detail-heading">
        <h2 id=${titleId} tabindex="-1">${title}</h2>
        ${quickClose ? html`<button class="projects-project-detail-chip" type="button" @click=${close}>Close</button>` : nothing}
      </div>${body}
    </div>
  </dialog>`;
}

type SaveForm = {
  label: string;
  submitting: string;
  error: unknown;
  busy: boolean;
  allowed: boolean;
  fields: unknown;
  submit: () => void;
  cancel: () => void;
};

export function detailForm({ label, submitting, error, busy, allowed, fields, submit, cancel }: SaveForm) {
  return html`<form class="projects-project-detail-form" @submit=${(event: SubmitEvent) => {
    event.preventDefault();
    if (allowed && !busy) submit();
  }}>
    ${fields}
    ${busy ? html`<p role="status">${submitting}</p>` : nothing}
    ${error}
    <div class="projects-project-detail-chips">
      <button type="submit" class="projects-project-detail-action" ?disabled=${busy || !allowed}>${label}</button>
      <button type="button" class="projects-project-detail-chip" ?disabled=${busy} @click=${cancel}>Cancel</button>
    </div>
  </form>`;
}
