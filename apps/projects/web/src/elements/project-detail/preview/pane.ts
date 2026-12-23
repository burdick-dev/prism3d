import { type BrowserRuntime, ResourceController } from "@prism3d/shared/runtime";
import { html, type LitElement, nothing } from "lit";
import type { FileRevision } from "../../../project-files/file-api";
import { type Project, projectDownload } from "../../../screen/library";
import { isPrintProject } from "../../../screen/project-presentation";
import { banner, detailId, readData } from "../ui";
import type { Pose } from "./frame";
import { PreviewProblem } from "./limits";

const initial = { turn: 30, tilt: 30 };
const steps = [
  { name: "Rotate left", key: "ArrowLeft", turn: -15, tilt: 0 },
  { name: "Rotate right", key: "ArrowRight", turn: 15, tilt: 0 },
  { name: "Rotate up", key: "ArrowUp", turn: 0, tilt: 15 },
  { name: "Rotate down", key: "ArrowDown", turn: 0, tilt: -15 },
];

type Decoder = typeof import("./load");

export class PreviewPane {
  private readonly source: ResourceController<string | Blob | Float32Array>;
  private readonly hint = detailId("preview");
  private visit = 0;
  private module: Decoder | undefined;
  private unavailable = false;
  private pose = initial;
  private drag: { pointer: number; x: number; y: number } | undefined;
  private image: Blob | undefined;
  private url: string | undefined;
  private imageFailed = false;
  private error = "";
  private canvas: HTMLCanvasElement | undefined;
  private painted: { mesh: Float32Array; pose: Pose } | undefined;
  private frame: number | undefined;

  constructor(private readonly host: LitElement) {
    this.source = new ResourceController(host);
  }

  open(runtime: BrowserRuntime, project: Project, revision: FileRevision) {
    this.close();
    const visit = this.visit;
    void import("./load").then(
      (module) => {
        if (visit !== this.visit) return;
        this.module = module;
        this.source.use(runtime, module.previewResource(project.id, revision));
        this.host.requestUpdate();
      },
      () => {
        if (visit !== this.visit) return;
        this.unavailable = true;
        this.host.requestUpdate();
      },
    );
  }

  close() {
    ++this.visit;
    this.source.use(undefined, undefined);
    this.releaseImage();
    const view = this.host.ownerDocument.defaultView;
    if (this.frame !== undefined) view?.cancelAnimationFrame(this.frame);
    this.frame = undefined;
    this.canvas = undefined;
    this.painted = undefined;
    this.unavailable = false;
    this.pose = initial;
    this.drag = undefined;
    this.error = "";
  }

  render(project: Project, revision: FileRevision, asset: (path: string) => string) {
    const legacy = revision.id === project.revision_id && isPrintProject(project) && !project.original;
    const href = asset(projectDownload({ id: project.id, revision_id: revision.id }, legacy ? "rebuilt" : "original"));
    return html`<div class="revision-preview">${this.content(revision.file_name)}</div>
      <a class="project-chip preview-download" href=${href} download>${legacy ? "Download 3MF" : "Download original"}</a>`;
  }

  private content(name: string) {
    if (this.unavailable) return banner("load_failed", "Could not load the preview. Reload the page.");
    const value = this.source.value;
    if (value?.status === "failed") {
      return banner(value.error instanceof PreviewProblem ? value.error.code : "load_failed", value.error.message);
    }
    const data = readData(value);
    if (data === undefined) return html`<p role="status">Loading preview…</p>`;
    if (typeof data === "string")
      return html`<section aria-label="Text preview">
      <textarea aria-label="Revision text" class="projects-project-detail-preview-text" rows="16" readonly .value=${data}></textarea>
    </section>`;
    return data instanceof Blob ? this.picture(data, name) : this.meshView(data, name);
  }

  private picture(image: Blob, name: string) {
    if (image !== this.image) {
      this.releaseImage();
      this.image = image;
      this.url = URL.createObjectURL(image);
    }
    return this.imageFailed
      ? banner("decode_failed", "Could not decode this image.")
      : html`<img class="projects-project-detail-preview-image" src=${this.url ?? ""} alt=${name} @error=${() => {
          this.imageFailed = true;
          this.host.requestUpdate();
        }}>`;
  }

  private releaseImage() {
    if (this.url) URL.revokeObjectURL(this.url);
    this.image = undefined;
    this.url = undefined;
    this.imageFailed = false;
  }

  private meshView(mesh: Float32Array, name: string) {
    const { turn, tilt } = this.pose;
    return html`
      <div class="projects-project-detail-chips"><strong>${mesh.length / 9} ${mesh.length === 9 ? "triangle" : "triangles"}</strong>
        <span>Turn ${Math.round(turn)}° · Tilt ${Math.round(tilt)}°</span></div>
      <canvas class="projects-project-detail-preview-canvas" width="640" height="480" role="img" tabindex="0" aria-label=${`3D preview of ${name}`}
        aria-describedby=${this.hint} @keydown=${(event: KeyboardEvent) => this.key(event)}
        @pointerdown=${(event: PointerEvent) => this.startDrag(event)} @pointermove=${(event: PointerEvent) => this.moveDrag(event)}
        @pointerup=${this.stopDrag} @pointercancel=${this.stopDrag} @lostpointercapture=${this.stopDrag}></canvas>
      ${this.error ? banner("draw_failed", this.error) : nothing}
      <p id=${this.hint}>Drag the model or use the arrow keys to rotate.</p>
      <div class="project-chips">${steps.map((step) => html`<button type="button" class="project-chip" @click=${() => this.rotate(step)}>${step.name}</button>`)}
        <button type="button" class="project-chip" @click=${() => {
          this.pose = initial;
          this.host.requestUpdate();
        }}>Reset view</button>
      </div>`;
  }

  updated() {
    const mesh = readData(this.source.value);
    const canvas =
      this.host.querySelector<HTMLCanvasElement>("canvas.projects-project-detail-preview-canvas") ?? undefined;
    this.canvas = canvas;
    const view = this.host.ownerDocument.defaultView;
    const { pose, module } = this;
    if (!canvas || !(mesh instanceof Float32Array) || !module || !view) return;
    if (this.painted?.mesh === mesh && this.painted.pose === pose) return;
    this.painted = { mesh, pose };
    if (this.frame !== undefined) view.cancelAnimationFrame(this.frame);
    this.frame = view.requestAnimationFrame(() => {
      this.frame = undefined;
      this.error = module.draw(canvas, mesh, pose);
      this.host.requestUpdate();
    });
  }

  private rotate(step: Pose) {
    this.pose = { turn: (this.pose.turn + step.turn) % 360, tilt: (this.pose.tilt + step.tilt) % 360 };
    this.host.requestUpdate();
  }

  private key(event: KeyboardEvent) {
    const step = steps.find(({ key }) => event.key === key);
    if (!step) return;
    event.preventDefault();
    this.rotate(step);
  }

  private startDrag(event: PointerEvent) {
    if (this.drag || event.button !== 0) return;
    this.canvas?.setPointerCapture(event.pointerId);
    this.drag = { pointer: event.pointerId, x: event.clientX, y: event.clientY };
  }

  private moveDrag(event: PointerEvent) {
    const drag = this.drag;
    if (!drag || drag.pointer !== event.pointerId) return;
    this.rotate({ turn: (event.clientX - drag.x) / 2, tilt: (drag.y - event.clientY) / 2 });
    drag.x = event.clientX;
    drag.y = event.clientY;
  }

  private readonly stopDrag = (event: PointerEvent) => {
    if (this.drag?.pointer === event.pointerId) this.drag = undefined;
  };
}
