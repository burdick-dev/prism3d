import { type BrowserRuntime, RuntimeError } from "@prism3d/shared/runtime";
import { html, nothing } from "lit";
import { automaticCheck, Draft, detectionArea, newReference } from "./calibration";
import { comparisonCamera, outcome, type PhotoView } from "./comparison";
import { type ActionOutcome, failure, type Problem, plateAction } from "./data";
import { type Calibration, type Command, hasCalibration, type PrinterId } from "./model";
import type { References } from "./references";

type ActionState =
  | Exclude<ActionOutcome, { status: "stopped" }>
  | { readonly status: "idle" }
  | { readonly status: "working"; readonly request: AbortController };

const saved = {
  add: "Empty reference and detection area saved.",
  area: "Detection area saved. Take a new photo to add a reference.",
  remove: "Empty reference removed.",
  automatic: "Automatic plate check setting saved.",
};

export function problem({ code, message }: Problem, reload?: () => void) {
  return html`<p class="printers-plate-check-banner" role="alert" data-error=${code}>
    ${message}
    ${reload ? html`<button type="button" class="printers-plate-check-button printers-plate-check-secondary" @click=${reload}>Reload</button>` : nothing}
  </p>`;
}

const advisory = html`<p class="printers-plate-check-advisory">
  No machine actions. This check cannot mark the plate cleared, start a job, or pause a printer.
</p>`;

export class PlateSession {
  private editing: boolean;
  private draft: Draft;
  private action: ActionState = { status: "idle" };
  private view: PhotoView = "Current";

  constructor(
    private data: Calibration,
    private readonly id: PrinterId,
    private readonly references: References,
    private readonly uid: string,
    private readonly changed: () => void,
  ) {
    this.editing = !hasCalibration(data);
    this.draft = new Draft(data.area);
  }

  get problem() {
    return this.action.status === "failed" ? this.action.problem : undefined;
  }

  sync(data: Calibration) {
    if (data.revision !== this.data.revision) {
      this.references.close();
      this.draft = new Draft(data.area);
      if (this.action.status === "preview" || this.action.status === "comparison") this.action = { status: "idle" };
    }
    this.data = data;
    if (!hasCalibration(data)) this.editing = true;
  }

  dispose() {
    if (this.action.status === "working") this.action.request.abort();
    this.references.close("none");
    this.action = { status: "idle" };
    this.draft.clearInspection();
  }

  async submit(runtime: BrowserRuntime, command: Command, current: () => boolean) {
    if (!current() || this.action.status === "working" || this.problem?.blocksEdits) return;
    const request = new AbortController();
    const revision = this.data.revision;
    this.draft.clearInspection();
    this.action = { status: "working", request };
    this.changed();
    try {
      const result = await runtime.mutate(plateAction, { id: this.id, revision, command, signal: request.signal });
      if (!current() || request.signal.aborted || result.status === "stopped") return;
      this.apply(result, revision);
    } catch (error) {
      if (!current() || request.signal.aborted || error instanceof RuntimeError) return;
      this.action = { status: "failed", problem: failure(error) };
    }
    this.changed();
  }

  private apply(result: Exclude<ActionOutcome, { status: "stopped" }>, revision: Calibration["revision"]) {
    if (revision !== this.data.revision && (result.status === "preview" || result.status === "comparison")) {
      this.action = { status: "idle" };
      return;
    }
    this.action = result;
    this.view = result.status === "comparison" && result.result.verdict === "change" ? "Changes" : "Current";
  }

  private switchMode(next: boolean) {
    if (next === this.editing) return;
    this.action = { status: "idle" };
    this.draft = new Draft(this.data.area);
    this.editing = next;
    this.changed();
  }

  render(submit: (command: Command) => void) {
    const busy = this.action.status === "working";
    return html`
      <fieldset class="printers-plate-check-buttons" aria-label="Plate check mode">
        ${this.modeButton("Check plate", false, busy || !hasCalibration(this.data))}
        ${this.modeButton("Calibration", true, busy)}
      </fieldset>
      ${this.status()}
      <div class="printers-plate-check-layout">
        ${this.editing ? this.calibration(submit, busy) : this.comparison(submit, busy)}
      </div>`;
  }

  private modeButton(label: string, editing: boolean, disabled: boolean) {
    const pressed = editing === this.editing;
    return html`<button type="button" class="printers-plate-check-button printers-plate-check-mode"
      data-tone=${pressed ? "primary" : "secondary"}
      aria-pressed=${pressed} ?disabled=${disabled} @click=${() => this.switchMode(editing)}>${label}</button>`;
  }

  private status() {
    if (this.action.status === "failed") return problem(this.action.problem);
    if (this.action.status === "working") {
      return html`<p class="printers-plate-check-copy" role="status" data-action="working">Working…</p>`;
    }
    if (this.action.status === "saved") {
      return html`<p class="printers-plate-check-copy" role="status" data-action=${this.action.action}>${saved[this.action.action]}</p>`;
    }
    return nothing;
  }

  private calibration(submit: (command: Command) => void, busy: boolean) {
    const edit = {
      data: this.data,
      draft: this.draft,
      uid: this.uid,
      busy,
      failed: this.action.status === "failed",
      preview: this.action.status === "preview" ? this.action.preview : undefined,
      submit,
      change: () => {
        if (this.action.status === "saved") this.action = { status: "idle" };
        this.changed();
      },
    };
    return html`${detectionArea(edit)}
      <div class="printers-plate-check-side">
        ${newReference(edit)}
        ${this.references.render(this.data, true, busy, (id) => submit({ action: "remove", id }))}
        ${automaticCheck(edit, `${this.uid}-automatic`)}
        ${advisory}
      </div>`;
  }

  private comparison(submit: (command: Command) => void, busy: boolean) {
    const result = this.action.status === "comparison" ? this.action.result : undefined;
    const closest = this.data.references.find(({ id }) => id === result?.reference_id);
    return html`${comparisonCamera({
      result,
      closest,
      area: this.data.area,
      busy,
      view: this.view,
      select: (view) => {
        this.view = view;
        this.changed();
      },
      check: () => submit({ action: "check" }),
    })}
      <div class="printers-plate-check-side">
        <div aria-live="polite" ?hidden=${!result && !this.problem}>
          ${
            result
              ? outcome(result, closest)
              : this.problem
                ? html`<h2 class="printers-plate-check-heading">Unable to compare</h2>`
                : nothing
          }
        </div>
        ${this.references.render(this.data, false, busy, () => {})}
        ${advisory}
      </div>`;
  }
}
