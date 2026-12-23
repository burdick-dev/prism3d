import { html, nothing } from "lit";
import { live } from "lit/directives/live.js";
import type { PrusaEdit, PrusaPrinter } from "../../fleet-data/prusa-fleet";
import { locationMaxLength } from "../../fleet-data/requests";
import { buddyIp } from "./buddy";

export interface Draft {
  readonly name: string;
  readonly location: string;
  readonly camera:
    | { readonly state: "keep" }
    | { readonly state: "forget" }
    | { readonly state: "address"; readonly entered: string };
  readonly snapshots: boolean | undefined;
}

export function draftFor(printer: PrusaPrinter): Draft {
  return {
    name: printer.name,
    location: printer.location ?? "",
    camera: { state: "keep" },
    snapshots: undefined,
  };
}

function cameraChange(printer: PrusaPrinter, draft: Draft) {
  if (printer.can_manage_camera !== true || draft.camera.state === "keep") return undefined;
  if (draft.camera.state === "forget") return null;
  const address = draft.camera.entered.trim();
  return address ? buddyIp(address) : undefined;
}

export function editChanges(printer: PrusaPrinter, draft: Draft): PrusaEdit | undefined {
  const name = draft.name.trim();
  const location = draft.location.trim();
  const camera = cameraChange(printer, draft);
  const invalidCamera = camera === null && draft.camera.state === "address";
  if (!name || name.length > 256 || location.length > locationMaxLength || invalidCamera) return undefined;
  return {
    name,
    location: location || null,
    buddy_camera: camera,
    cloud_snapshots:
      typeof printer.cloud_snapshots === "boolean" && draft.snapshots !== printer.cloud_snapshots
        ? draft.snapshots
        : undefined,
  };
}

interface EditView {
  readonly id: string;
  readonly printer: PrusaPrinter;
  readonly draft: Draft;
  readonly busy: boolean;
  readonly patch: (value: Partial<Draft>) => void;
}

function input(event: Event) {
  return event.currentTarget instanceof HTMLInputElement ? event.currentTarget : undefined;
}

function buddyField({ id, printer, draft, busy, patch }: EditView) {
  if (printer.can_manage_camera !== true) {
    return printer.can_manage_camera === false
      ? html`<p class="printers-prusa-hint">Your profile needs workshop admin rights to set up a local Buddy3D camera.</p>`
      : nothing;
  }
  if (draft.camera.state === "forget") {
    return html`<p class="printers-prusa-hint">The camera will be removed when you save.
      <button type="button" class="link" ?disabled=${busy} @click=${() => patch({ camera: { state: "keep" } })}>Keep camera</button>
    </p>`;
  }
  const saved = printer.camera?.shown;
  const entered = draft.camera.state === "address" ? draft.camera.entered : "";
  const invalid = cameraChange(printer, draft) === null;
  return html`
    <label class="field printers-prusa-field">Buddy3D camera IP (optional)
      <input .value=${live(entered)} placeholder=${buddyIp(saved ?? "") ?? "192.168.1.72"}
        inputmode="decimal" autocomplete="off" spellcheck="false" ?disabled=${busy}
        aria-invalid=${invalid ? "true" : "false"} aria-describedby=${`${id}-buddy-hint`}
        @input=${(event: Event) => patch({ camera: { state: "address", entered: input(event)?.value ?? "" } })}>
    </label>
    <p class="printers-prusa-hint" id=${`${id}-buddy-hint`}>${
      invalid
        ? "Enter the camera’s private IPv4 address, for example 192.168.1.72."
        : "Use the camera’s own Wi-Fi address, not the printer’s. The feed uses unencrypted RTSP on your local network."
    }</p>
    ${
      saved
        ? html`<p class="printers-prusa-hint">Leave blank to keep the saved camera.
      <button type="button" class="link danger" ?disabled=${busy}
        @click=${() => patch({ camera: { state: "forget" } })}>Forget camera</button>
    </p>`
        : nothing
    }
  `;
}

function snapshotField({ id, printer, draft, busy, patch }: EditView) {
  if (typeof printer.cloud_snapshots !== "boolean") return nothing;
  return html`
    <label class="printers-prusa-checkbox">
      <input type="checkbox" class="printers-prusa-toggle" ?disabled=${busy}
        .checked=${live(draft.snapshots ?? printer.cloud_snapshots)} aria-describedby=${`${id}-photo-hint`}
        @change=${(event: Event) => patch({ snapshots: input(event)?.checked })}>
      Prusa Connect snapshots
    </label>
    <p class="printers-prusa-hint" id=${`${id}-photo-hint`}>Show the latest private photo on request.
      This is not live video and needs no camera IP.
    </p>`;
}

export function editFields(view: EditView) {
  const { draft, busy, patch } = view;
  return html`
    <label class="field printers-prusa-field">Name
      <input .value=${live(draft.name)} required maxlength="256" ?disabled=${busy}
        @input=${(event: Event) => patch({ name: input(event)?.value ?? "" })}>
    </label>
    <label class="field printers-prusa-field">Location
      <input .value=${live(draft.location)} maxlength=${locationMaxLength} ?disabled=${busy}
        @input=${(event: Event) => patch({ location: input(event)?.value ?? "" })}>
    </label>
    ${buddyField(view)}
    ${snapshotField(view)}
  `;
}
