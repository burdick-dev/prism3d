import type { BrowserRuntime } from "@prism3d/shared/runtime";
import { html, nothing } from "lit";
import { type Rotation, rotated } from "../../../fleet-data/camera";
import type { Printer } from "../../../fleet-data/printers";
import { banner } from "../view";

type Camera = NonNullable<Printer["camera"]>;

export type { Rotation } from "../../../fleet-data/camera";

type PreviewState = { kind: "loading" } | { kind: "failed" } | { kind: "ready"; element: HTMLElement };

export class SavedPreview {
  private current: PreviewState | undefined;

  constructor(
    private readonly runtime: BrowserRuntime,
    private readonly update: () => void,
  ) {}

  reset() {
    this.current = undefined;
  }

  private async show() {
    const loading = { kind: "loading" } as const;
    this.current = loading;
    this.update();
    try {
      const element = await this.runtime.place("printers", "printers-camera");
      if (this.current !== loading) return;
      this.current = { kind: "ready", element };
    } catch {
      if (this.current !== loading) return;
      this.current = { kind: "failed" };
    }
    this.update();
  }

  render(id: Printer["id"], camera: Camera, rotation?: Rotation) {
    const current = this.current;
    const open = current?.kind === "ready" || current?.kind === "loading";
    if (current?.kind === "ready") {
      // Use only the published element's contract.
      current.element.setAttribute("printer-id", id);
      current.element.setAttribute("presentation", "preview");
      Reflect.set(current.element, "camera", rotated(camera, rotation));
    }
    return html`<div>
      <button type="button" class="printers-editor-button pe-link" aria-expanded=${open ? "true" : "false"} @click=${() => {
        if (open) {
          this.reset();
          this.update();
        } else void this.show();
      }}>${open ? "Hide preview" : "Show preview"}</button>
      ${previewBody(current)}
    </div>`;
  }
}

function previewBody(current: PreviewState | undefined) {
  if (current?.kind === "ready") return current.element;
  if (current?.kind === "loading") return html`<p class="printers-editor-hint" role="status">Loading preview…</p>`;
  if (current?.kind === "failed")
    return banner({ code: "camera_preview", message: "Could not open the camera preview." });
  return html`<p class="printers-editor-hint">Nothing loads here until you ask.</p>`;
}

export function rotationField(
  initial: Rotation | undefined,
  angle: Rotation | undefined,
  change: (angle?: Rotation) => void,
) {
  return html`<label class="printers-editor-field">Camera rotation
    <select class="printers-editor-input" name=${angle === initial ? nothing : "camera_rotation"} @change=${(
      event: Event,
    ) => {
      if (!(event.currentTarget instanceof HTMLSelectElement)) return;
      const value = event.currentTarget.value;
      if (value === "") change();
      else {
        const degrees = Number(value);
        if (degrees === 0 || degrees === 90 || degrees === 180 || degrees === 270) change(degrees);
      }
    }}>
      <option value="" ?selected=${angle === undefined}>Camera default</option>
      ${[0, 90, 180, 270].map((degrees) => html`<option value=${degrees} ?selected=${angle === degrees}>${degrees}°</option>`)}
    </select>
  </label><p class="printers-editor-hint">Rotates the workshop view clockwise. Camera default allows the camera’s own orientation.</p>`;
}
