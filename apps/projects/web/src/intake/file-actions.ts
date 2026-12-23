import { type BrowserRuntime, ResourceController } from "@prism3d/shared/runtime";
import { html, nothing, type ReactiveController, type ReactiveControllerHost } from "lit";
import { filesResource, type ProjectHistory } from "../project-files/file-api";
import { newId } from "../screen/id";
import { type Library, libraryResource, type Project } from "../screen/library";
import { navigateProjects, projectAddress } from "../screen/navigation";
import { IntakeDialog } from "./dialog";
import { FileFields, type SavedParent } from "./file-fields";
import type { Problem } from "./file-problems";
import { type FileSave, saveFile } from "./file-save";
import { RevisionCopy, retained } from "./revision-start";
import { alert, button, intakeClass, readFeedback } from "./ui";

type Upload = { kind: "upload"; project: Project; parent: SavedParent | undefined };
type Fork = { kind: "fork"; project: Project; parent: SavedParent };
type Active = Upload | Fork;
type Attempt =
  | { status: "editing"; problem?: Problem }
  | { status: "pending"; save: FileSave }
  | { status: "uncertain"; save: FileSave; problem: Problem };

function label(parent: SavedParent) {
  return `${parent.revision.file_name}, revision ${parent.number}`;
}

/** Place once outside history: regrouping a revision cannot drop its active upload or retry. */
export class FileActions implements ReactiveController {
  private readonly modal: IntakeDialog;
  private readonly history: ResourceController<ProjectHistory>;
  private readonly library: ResourceController<Library>;
  private readonly fields: FileFields;
  private readonly copy: RevisionCopy;
  private runtime: BrowserRuntime | undefined;
  private session: BrowserRuntime["session"] | undefined;
  private projectId: string | undefined;
  private active: Active | undefined;
  private state: Attempt = { status: "editing" };
  private boundUpload: string | undefined;
  private watchingLibrary = false;
  private openedCopy = false;

  constructor(private readonly host: ReactiveControllerHost & HTMLElement) {
    host.addController(this);
    this.modal = new IntakeDialog(host);
    this.history = new ResourceController(host);
    this.library = new ResourceController(host);
    this.fields = new FileFields(this.change);
    this.copy = new RevisionCopy(host);
  }

  use(runtime?: BrowserRuntime, projectId?: string) {
    if (this.runtime !== runtime || this.session !== runtime?.session || this.projectId !== projectId) {
      this.dismiss(false);
      this.boundUpload = undefined;
      this.watchingLibrary = false;
      this.history.use(undefined, undefined);
      this.library.use(undefined, undefined);
    }
    this.runtime = runtime;
    this.session = runtime?.session;
    this.projectId = projectId;
    this.bindUpload(this.active?.kind === "upload" ? this.active : undefined);
    this.bindFork(this.active?.kind === "fork" ? this.active : undefined);
  }

  action(project: Project, parent?: SavedParent) {
    if (!project.can_move) return nothing;
    const title = parent ? "Save revision" : "Add file";
    return html`<button type="button" class=${parent ? "projects-project-detail-file-chip" : "projects-project-detail-button"}
      aria-haspopup="dialog" aria-label=${parent ? `Save revision from ${label(parent)}` : title}
      @click=${(event: MouseEvent) => this.open(event, { project, parent, kind: "upload" })}>${title}</button>`;
  }

  forkAction(project: Project, parent: SavedParent) {
    if (!project.can_move || !retained(parent.revision)) return nothing;
    return html`<button type="button" class="projects-project-detail-file-chip" aria-haspopup="dialog"
      aria-label=${`Start from ${label(parent)}`}
      @click=${(event: MouseEvent) => this.open(event, { project, parent, kind: "fork" })}>From a saved revision</button>`;
  }

  render() {
    const active = this.active;
    if (!active) return nothing;
    if (active.kind === "fork")
      return this.modal.render("From a saved revision", this.fork(), this.cancel, this.copy.save.pending, true);
    const title = active.parent ? "Save revision" : "Add file";
    return this.modal.render(title, this.upload(active, title), this.cancel, this.state.status === "pending");
  }

  hostDisconnected() {
    this.dismiss(false);
    this.runtime = undefined;
    this.session = undefined;
  }

  hostUpdated() {
    if (this.active) this.modal.show();
  }

  private bindUpload(active?: Upload) {
    const upload = active?.project.id;
    if (upload !== this.boundUpload) {
      this.boundUpload = upload;
      this.history.use(this.runtime, upload ? filesResource(upload) : undefined);
    }
    if (active) this.fields.use(this.currentHistory, active.parent);
  }

  private bindFork(active?: Fork) {
    if (Boolean(active) !== this.watchingLibrary) {
      this.watchingLibrary = Boolean(active);
      this.library.use(this.runtime, active ? libraryResource() : undefined);
    }
    if (active && !this.openedCopy && this.library.value?.status === "ready") {
      this.copy.begin(this.library.value.data.importScope, { ...active.parent, project: active.project });
      this.openedCopy = true;
    }
    this.copy.use(active && this.openedCopy ? this.runtime : undefined);
  }

  private open(event: MouseEvent, active: Active) {
    if (this.active || !this.runtime || active.project.id !== this.projectId) return;
    this.active = active;
    this.modal.remember(event.currentTarget);
    this.host.requestUpdate();
  }

  private cancel = () => {
    if (this.state.status !== "pending" && !this.copy.save.pending) this.dismiss(true);
  };

  private dismiss(restore: boolean) {
    const revision = this.active?.parent?.revision.id;
    const fallback = revision
      ? Array.from(this.host.querySelectorAll("[id]")).find((node) => node.id === `revision-${revision}`)
      : undefined;
    this.modal.release(restore, fallback instanceof HTMLElement ? fallback : undefined);
    this.active = undefined;
    this.state = { status: "editing" };
    this.openedCopy = false;
    this.fields.clear();
    this.copy.clear();
    this.host.requestUpdate();
  }

  private get currentHistory() {
    const read = this.history.value;
    return read?.status === "ready" ? read.data : read?.status === "failed" ? read.data : undefined;
  }

  private fork() {
    const read = this.library.value;
    const runtime = this.runtime;
    if (runtime && read?.status === "ready")
      return this.copy.render({
        library: read.data,
        runtime,
        saved: (id) => {
          this.dismiss(true);
          navigateProjects(projectAddress(id), false, undefined, undefined, this.host.ownerDocument);
        },
        cancel: this.cancel,
      });
    return html`${readFeedback(read, "Checking Library…", "Could not check your Library profile.", () => this.library.retry())}
      ${button("Cancel", this.cancel, { secondary: true })}`;
  }

  private upload(active: Upload, title: string) {
    const { project, parent } = active;
    const locked = this.state.status !== "editing";
    const pending = this.state.status === "pending";
    const history = this.currentHistory;
    const problem = this.fields.problem(history, parent) ?? ("problem" in this.state ? this.state.problem : undefined);
    const submit = (event: SubmitEvent) => {
      event.preventDefault();
      void this.submit(active);
    };
    return html`<form aria-label=${title} class=${intakeClass("content")} @submit=${submit} novalidate>
      ${this.fields.render(project, history, parent, locked)}
      <p>Saving uploads this file to <strong>${project.location_name}</strong>. Project members can access it.</p>
      ${pending ? html`<p role="status">Saving to ${project.location_name}…</p>` : nothing}
      ${problem ? alert(problem.code, problem.message) : nothing}
      ${this.confirmUpload(title, Boolean(this.fields.file && !this.fields.problem(history, parent)))}
    </form>`;
  }

  private confirmUpload(title: string, ready: boolean) {
    const state = this.state;
    const pending = state.status === "pending";
    const label = "problem" in state && state.problem ? "Retry save" : title;
    return html`<div class=${intakeClass("actions")}>
      ${button("Cancel", this.cancel, { secondary: true, disabled: pending })}
      ${button(label, undefined, { type: "submit", disabled: pending || (state.status === "editing" && !ready) })}
    </div>`;
  }

  private change = () => {
    if (this.state.status === "editing") this.state = { status: "editing" };
    this.host.requestUpdate();
  };

  private async submit(active: Upload) {
    const runtime = this.runtime;
    const state = this.state;
    const replay = state.status === "uncertain";
    const draft = replay ? state.save : this.fileDraft(active);
    if (!runtime || state.status === "pending" || !draft) return;
    const pending: Attempt = { status: "pending", save: draft };
    this.state = pending;
    this.host.requestUpdate();
    const session = runtime.session;
    const result = await saveFile(runtime, draft, replay);
    if (this.state !== pending || runtime.session !== session) return;
    if (result.status === "saved") this.dismiss(true);
    else this.failed(result.status, draft, result.problem);
  }

  private fileDraft({ project, parent }: Upload): FileSave | undefined {
    const { file, listing, model, derivation } = this.fields;
    if (!file || this.fields.problem(this.currentHistory, parent)) return;
    return {
      id: project.id,
      saveId: newId(),
      file,
      listing: listing.trim(),
      modelId: model,
      parentId: parent?.revision.id,
      derivation,
    };
  }

  private failed(status: "uncertain" | "rejected", save: FileSave, problem: Problem) {
    this.state = status === "uncertain" ? { status, save, problem } : { status: "editing", problem };
    this.host.requestUpdate();
  }
}
