import { html, nothing, type ReactiveControllerHost } from "lit";
import { type Problem, SelectionProblem } from "./file-problems";
import type { InboxSource } from "./intake-api";
import type { ListingResult } from "./listing";
import { appendReview, type Review, startReview } from "./review-plan";
import { designAccept, inspectSelection } from "./selection";
import { alert, intakeClass, intakeId } from "./ui";

export class DevicePicker {
  private readonly id = intakeId("device");
  private inspection: AbortController | undefined;
  private over = false;
  private error: Problem | undefined;
  review: Review | undefined;

  constructor(private readonly host: ReactiveControllerHost & HTMLElement) {}

  get reading() {
    return Boolean(this.inspection);
  }

  clear() {
    this.inspection?.abort();
    this.inspection = undefined;
    this.over = false;
    this.error = undefined;
    this.update();
  }

  update = (next?: Review) => {
    this.review = next;
    this.host.requestUpdate();
  };

  inbox(source: InboxSource, listing?: ListingResult) {
    this.error = undefined;
    this.update(startReview([source], listing));
  }

  render(listing?: ListingResult) {
    const more = Boolean(this.review);
    const label = more ? "Add more files" : "Choose files";
    return html`
      <fieldset class=${intakeClass("drop-zone")} aria-label="Design files" data-over=${String(this.over)} ?disabled=${this.reading}
        @click=${this.chooseFromZone}
        @dragenter=${() => this.drag(true)} @dragover=${(event: DragEvent) => event.preventDefault()}
        @dragleave=${this.leave} @drop=${(event: DragEvent) => this.drop(event, listing)}>
        <strong>${this.over ? "Release to review" : more ? "Drop more files here" : "Drop files here"}</strong>
        <small>${this.over ? "Nothing will be uploaded yet." : "One file, several files or a ZIP"}</small>
        <input id=${this.id} type="file" hidden multiple accept=${designAccept} aria-label=${label}
          @change=${(event: Event) => this.choose(event, listing)} />
        <button type="button" data-action="primary" ?disabled=${this.reading} @click=${this.chooseFile}>${label}</button>
      </fieldset>
      ${this.reading ? html`<p role="status">Checking files on this device…</p>` : nothing}
      ${this.error ? alert(this.error.code, this.error.message) : nothing}`;
  }

  private chooseFile = () => {
    this.host.querySelector<HTMLInputElement>(`#${this.id}`)?.click();
  };

  private chooseFromZone = ({ target }: MouseEvent) => {
    // The real button handles keyboard activation; do not open the picker twice.
    if (!this.reading && target instanceof Element && !target.closest("button, input")) this.chooseFile();
  };

  private drag(over: boolean) {
    this.over = over && !this.reading;
    this.host.requestUpdate();
  }

  private leave = ({ relatedTarget, currentTarget }: DragEvent) => {
    if (currentTarget instanceof Node && relatedTarget instanceof Node && currentTarget.contains(relatedTarget)) return;
    this.drag(false);
  };

  private choose(event: Event, listing?: ListingResult) {
    const input = event.currentTarget;
    if (!(input instanceof HTMLInputElement) || !input.files?.length) return;
    const files = Array.from(input.files);
    input.value = "";
    void this.inspect(files, listing);
  }

  private drop(event: DragEvent, listing?: ListingResult) {
    event.preventDefault();
    this.drag(false);
    if (this.reading || !event.dataTransfer) return;
    const { files, items } = event.dataTransfer;
    const folder = Array.from(items ?? []).some((item) => item.webkitGetAsEntry?.()?.isDirectory);
    if (folder) {
      this.error = { code: "folder", message: "Choose the files inside the folder or add a ZIP." };
    } else if (!files.length) {
      this.error = { code: "no_files", message: "Drop files from your device, not a link." };
    } else {
      void this.inspect(Array.from(files), listing);
    }
  }

  private async inspect(files: File[], listing?: ListingResult) {
    if (this.inspection) return;
    const inspection = new AbortController();
    this.inspection = inspection;
    this.error = undefined;
    this.host.requestUpdate();
    try {
      const selected = await inspectSelection(files, inspection.signal);
      if (inspection.signal.aborted) return;
      this.update(this.review ? appendReview(this.review, selected) : startReview(selected, listing));
    } catch (error) {
      if (!inspection.signal.aborted) this.error = selectionError(error);
    } finally {
      if (this.inspection === inspection) {
        this.inspection = undefined;
        this.host.requestUpdate();
      }
    }
  }
}

function selectionError(error: unknown): Problem {
  if (error instanceof SelectionProblem) return error;
  return {
    code: "invalid_selection",
    message: error instanceof Error ? error.message : "Could not read the selected files.",
  };
}
