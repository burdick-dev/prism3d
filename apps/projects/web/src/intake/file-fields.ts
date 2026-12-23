import { html, nothing } from "lit";
import { type FileRevision, type ProjectHistory, revisionChoices } from "../project-files/file-api";
import type { Project } from "../screen/library";
import { DownloadMatches } from "./download-matches";
import { listingProblem, missingSources, type Problem, revisionProblem } from "./file-problems";
import { InputPicker } from "./input-picker";
import { field, intakeClass, select } from "./ui";

export interface SavedParent {
  readonly revision: FileRevision;
  readonly number: number;
}

export class FileFields {
  private readonly inputs: InputPicker;
  private readonly matches: DownloadMatches;
  file: File | undefined;
  listing = "";
  model = "";

  constructor(private readonly changed: () => void) {
    this.inputs = new InputPicker(changed);
    this.matches = new DownloadMatches(changed);
  }

  get derivation() {
    return this.inputs.derivation;
  }

  clear() {
    this.file = undefined;
    this.listing = "";
    this.model = "";
    this.inputs.reset();
    this.matches.clear();
  }

  use(history?: ProjectHistory, parent?: SavedParent) {
    const canCompare = this.file && !revisionProblem(this.file, parent?.revision.file_name);
    this.matches.use(history, canCompare ? this.file : undefined);
  }

  problem(history?: ProjectHistory, parent?: SavedParent): Problem | undefined {
    const parentId = parent?.revision.id;
    const ids = parentId ? [parentId, ...this.inputs.ids] : this.inputs.ids;
    if (this.file) {
      const fileProblem = revisionProblem(this.file, parent?.revision.file_name);
      if (fileProblem) return fileProblem;
    }
    return (
      listingProblem(this.listing.trim()) ??
      this.inputs.problem ??
      (missingSources(history, ids)
        ? { code: "sources_missing", message: "Reload the project to check the selected revisions." }
        : undefined)
    );
  }

  render(project: Project, history: ProjectHistory | undefined, parent: SavedParent | undefined, locked: boolean) {
    return html`${this.description(project, history, parent)}
      ${this.download(history, parent, locked)}
      ${parent ? nothing : this.modelPicker(history, locked)}
      ${this.inputs.render(history, parent?.revision.id, { disabled: locked })}`;
  }

  private description(project: Project, history?: ProjectHistory, parent?: SavedParent) {
    if (!parent)
      return html`<p>Add a separate file to ${project.title}. To update a file, use Save revision on the earlier save.</p>`;
    const choice = history && revisionChoices(history).find(({ id }) => id === parent.revision.id);
    const label = choice?.label ?? `${parent.revision.file_name}, revision ${parent.number}`;
    return html`<p>From <strong>${label}</strong>. All earlier revisions stay available.</p>`;
  }

  private download(history?: ProjectHistory, parent?: SavedParent, locked = false) {
    const invalid = Boolean(this.file && revisionProblem(this.file, parent?.revision.file_name));
    const urlError = listingProblem(this.listing.trim());
    return html`<label class=${intakeClass("form-field")}>Project file
      <input type="file" class=${intakeClass("form-input")} aria-label="Project file" ?disabled=${locked} required
        aria-invalid=${invalid ? "true" : nothing} @change=${this.choose} />
      <small class=${intakeClass("hint")}>${parent ? "Keep the same extension." : "Choose one file."}</small>
    </label>
    ${field(
      "Listing URL (optional)",
      this.listing,
      (value) => {
        this.listing = value;
        this.changed();
      },
      {
        type: "url",
        disabled: locked,
        invalid: Boolean(urlError),
        hint: "Use a public link, not a private download URL. Project members can see it.",
      },
    )}
    ${this.matches.render(history, invalid ? undefined : this.file, urlError ? "" : this.listing.trim(), parent?.revision.id)}`;
  }

  private modelPicker(history?: ProjectHistory, disabled = false) {
    const models = history?.models;
    if (!models?.length) return nothing;
    const choices = models.map(({ id, name }) => ({ id, label: name }));
    if (this.model && !choices.some(({ id }) => id === this.model))
      choices.push({ id: this.model, label: "Selected model unavailable" });
    return select(
      "Model",
      this.model,
      (value) => {
        this.model = value;
        this.changed();
      },
      [{ id: "", label: "Project files" }, ...choices],
      disabled,
    );
  }

  private choose = (event: Event) => {
    const input = event.currentTarget;
    if (!(input instanceof HTMLInputElement)) return;
    if (this.file) this.listing = "";
    this.file = input.files?.[0];
    this.matches.clear();
    this.changed();
  };
}
