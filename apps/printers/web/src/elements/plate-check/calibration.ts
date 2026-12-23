import { html, nothing } from "lit";
import { areaChanged, initialArea, validArea } from "./area";
import { type Area, type Calibration, type Command, hasCalibration, maxReferences, type Preview } from "./model";
import { Corners, photo } from "./photo";

export class Draft {
  area: Area;
  name = "";
  confirmed = false;
  readonly corners = new Corners();

  constructor(saved: Area | null) {
    this.area = saved ?? initialArea;
  }

  clearInspection() {
    this.name = "";
    this.confirmed = false;
    this.corners.reset();
  }
}

interface Edit {
  readonly data: Calibration;
  readonly draft: Draft;
  readonly uid: string;
  readonly busy: boolean;
  readonly failed: boolean;
  readonly preview: Preview | undefined;
  submit(command: Command): void;
  change(): void;
}

function calibrationPhoto({ data, preview, busy, failed }: Edit) {
  if (busy || failed) return;
  if (preview) return { image: preview.image, alt: "New plate photo", hint: "" };
  const saved = data.references[0];
  if (saved)
    return { image: saved.image, alt: `Empty reference: ${saved.name}`, hint: `Saved reference: ${saved.name}. ` };
  return undefined;
}

export function detectionArea(edit: Edit) {
  const { draft, busy, submit } = edit;
  const shown = calibrationPhoto(edit);
  const valid = validArea(draft.area);
  const adjust = (next: Area) => {
    draft.area = next;
    edit.change();
  };
  return html`<section class="printers-plate-check-card printers-plate-check-camera">
    <header class="printers-plate-check-camera-header">
      <h2 class="printers-plate-check-heading">Detection area</h2>
      <button type="button" class="printers-plate-check-button printers-plate-check-secondary" ?disabled=${!shown}
        @click=${() => adjust(initialArea)}>Reset corners</button>
    </header>
    ${
      shown
        ? photo({ ...shown, area: draft.area, corners: draft.corners.render(edit.uid, draft.area, adjust, busy) })
        : html`<div class="printers-plate-check-placeholder">${busy ? "Please wait…" : "Take a new photo to begin."}</div>`
    }
    <p class="printers-plate-check-hint printers-plate-check-detail">${shown?.hint ?? ""}Drag each handle just inside the plate or use the arrow keys.</p>
    ${
      valid
        ? nothing
        : html`<p class="printers-plate-check-banner" role="alert" data-error="invalid_area">Keep the four corners spaced apart in a clockwise outline with no inward bends.</p>`
    }
    <div class="printers-plate-check-buttons">
      <button type="button" class="printers-plate-check-button printers-plate-check-camera-action" ?disabled=${!shown || !valid}
        @click=${() => submit({ action: "area", area: draft.area })}>Save area</button>
      <button type="button" class="printers-plate-check-button printers-plate-check-camera-action printers-plate-check-secondary" ?disabled=${busy}
        @click=${() => submit({ action: "preview" })}>Take new photo</button>
    </div>
  </section>`;
}

export function newReference(edit: Edit) {
  return html`<section class="printers-plate-check-card">
    <h2 class="printers-plate-check-heading">Empty plate reference</h2>
    ${
      edit.data.references.length >= maxReferences
        ? html`<p class="printers-plate-check-hint">Remove a reference before adding another.</p>`
        : referenceForm(edit)
    }
  </section>`;
}

function referenceForm({ draft, preview, busy, change, submit }: Edit) {
  const ready = !!preview && !busy;
  const name = draft.name.trim();
  const allowed = ready && !!name && draft.confirmed && validArea(draft.area);
  return html`
    <p class="printers-plate-check-hint">Use an empty, seated plate. Keep the camera fixed and check the lighting.</p>
    <label class="printers-plate-check-field">Reference name
      <input type="text" class="printers-plate-check-name" maxlength="40" .value=${draft.name} ?disabled=${!ready}
        @input=${(event: Event) => {
          const input = event.currentTarget;
          if (!(input instanceof HTMLInputElement)) return;
          draft.name = input.value;
          change();
        }}>
    </label>
    <label class="printers-plate-check-checkbox">
      <input type="checkbox" class="printers-plate-check-checkbox-input" ?disabled=${!ready} .checked=${draft.confirmed}
        @change=${(event: Event) => {
          const input = event.currentTarget;
          if (!(input instanceof HTMLInputElement)) return;
          draft.confirmed = input.checked;
          change();
        }}>
      I inspected the plate and it is empty.
    </label>
    <button type="button" class="printers-plate-check-button" ?disabled=${!allowed} @click=${() => {
      if (allowed && preview) submit({ action: "add", token: preview.token, name, confirmed: true, area: draft.area });
    }}>Add empty reference</button>
    <p class="printers-plate-check-hint printers-plate-check-detail">${preview ? "Add within five minutes." : "Take a new photo to add a reference."}
      Adding also saves the outlined area.</p>`;
}

const timing = {
  review: "Runs only when Production reviews a staged job, before you confirm. It does not run for slicer starts.",
  preparation: "Runs after the printer has started, while it reports preparation before layer one.",
};

function blockedReason({ data, draft, preview }: Edit) {
  if (!hasCalibration(data)) return "Save a detection area and add an empty reference to enable automatic checks.";
  if (preview || areaChanged(draft.area, data.area ?? initialArea)) {
    return "Save or discard the calibration draft before changing this setting. Switch to Check plate and back to discard it.";
  }
  return undefined;
}

export function automaticCheck(edit: Edit, help: string) {
  const { data, busy, submit } = edit;
  if (!data.trigger) return nothing;
  const blocked = blockedReason(edit);
  return html`<div class="printers-plate-check-card">
    <label class="printers-plate-check-checkbox">
      <input type="checkbox" class="printers-plate-check-checkbox-input" aria-describedby=${help}
        .checked=${data.pre_print_enabled} ?disabled=${busy || !!blocked}
        @change=${(event: Event) => {
          const input = event.currentTarget;
          if (!(input instanceof HTMLInputElement)) return;
          const enabled = input.checked;
          input.checked = data.pre_print_enabled;
          submit({ action: "automatic", enabled });
        }}>
      Check plate automatically before printing
    </label>
    <div class="printers-plate-check-hint printers-plate-check-detail" id=${help} data-trigger=${data.trigger}>
      <p class="printers-plate-check-copy">${timing[data.trigger]}</p>
      <p class="printers-plate-check-followup">Advisory only. It does not pause or authorize printing or replace in-person inspection.</p>
      ${blocked ? html`<p class="printers-plate-check-followup">${blocked}</p>` : nothing}
    </div>
  </div>`;
}
