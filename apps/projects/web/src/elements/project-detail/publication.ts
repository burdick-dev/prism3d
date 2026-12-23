import { type BrowserRuntime, ResourceController } from "@prism3d/shared/runtime";
import { html, type LitElement, nothing } from "lit";
import {
  type Directory,
  type DirectoryReading,
  directoryResource,
  isCurrentDirectory,
  publicationCheck,
  publishDirectory,
  readyForReview,
} from "../../project-files/directory-api";
import type { ProjectModel } from "../../project-files/file-api";
import { LibraryReadError, type Project, projectApi } from "../../screen/library";
import { ExternalChanges } from "./external";
import { banner, readData } from "./ui";

export class Publication {
  private readonly status: ResourceController<DirectoryReading>;
  private readonly external: ExternalChanges;
  private binding: string | undefined;
  private visit = 0;
  private after = 0;
  private writing = false;
  private error: unknown;

  constructor(private readonly host: LitElement) {
    this.status = new ResourceController(host);
    this.external = new ExternalChanges(host);
  }

  reset() {
    ++this.visit;
    this.binding = undefined;
    this.writing = false;
    this.error = undefined;
    this.status.use(undefined, undefined);
    this.external.reset();
  }

  sync(project: Project, runtime: BrowserRuntime) {
    const key = JSON.stringify([project.id, project.location_id, project.location_revision]);
    if (key !== this.binding) {
      this.reset();
      this.binding = key;
      this.after = publicationCheck();
      this.status.use(runtime, directoryResource(project));
    }
    const current = this.directory(project);
    const check = this.status.value?.status === "ready" ? this.status.value.data.check : this.after;
    const canScan = project.can_move && current && readyForReview(current, project.location_id);
    this.external.sync(canScan ? { runtime, project, check, generation: current.generation } : undefined);
  }

  directory(project: Project) {
    const value = this.status.value;
    if (value?.status !== "ready" || value.data.check <= this.after) return null;
    const current = value.data.directory;
    return isCurrentDirectory(current, project) ? current : null;
  }

  readonly visibilityChanged = () => {
    this.external.visibilityChanged();
  };

  updated() {
    this.external.updated();
  }

  render(
    project: Project,
    runtime: BrowserRuntime,
    models: ProjectModel[],
    asset: (path: string) => string,
    recheck: () => void,
  ) {
    const status = this.status.value;
    const reading = readData(status);
    if (!status || status.status === "loading" || reading?.directory === null) return nothing;
    const shown = this.visibleDirectory(reading);
    if (shown && !isCurrentDirectory(shown, project))
      return html`<section aria-label="Working directory">
      ${banner("location_changed", "The storage location has changed. Reload this project to see its working directory.")}</section>`;
    const state = directoryState(this.writing, status.status === "failed", shown);
    const actions = this.actions(project, runtime, shown, asset, status.status === "failed");
    return html`<section class="projects-project-detail-publication" aria-label="Working directory">
      <header class="projects-project-detail-chips"><h3 class="projects-project-detail-subtitle">Working directory</h3>
        <span class="projects-project-detail-publication-state" role="status" data-state=${state}>${statusText[state]}</span></header>
      ${shown ? html`<dl><dt>Relative path</dt><dd class="projects-project-detail-relative">${shown.directory}</dd></dl>` : nothing}
      <p class="projects-project-detail-meta">
        project.json lists the current files at the last publish. Revision policies can automatically save settled edits
        to tracked copies during scans while a writer has this project in view. Writers review other changes to editable
        copies. Browser uploads use revision suffixes so they don’t overwrite edits. Your history is safe.
      </p>
      ${actions}
    </section>${this.external.render(models, recheck)}`;
  }

  private visibleDirectory(reading: DirectoryReading | undefined) {
    return reading && reading.check > this.after ? reading.directory : undefined;
  }

  private actions(
    project: Project,
    runtime: BrowserRuntime,
    shown: Directory | null | undefined,
    asset: (path: string) => string,
    failed: boolean,
  ) {
    const publish = project.can_move && (!shown?.ready || failed);
    return html`<div class="projects-project-detail-chips">
      ${shown?.published ? html`<a class="projects-project-detail-link" href=${asset(`${projectApi(project.id)}/project.json`)} download>Download project.json</a>` : nothing}
      ${
        publish
          ? html`<button type="button" class="projects-project-detail-chip" ?disabled=${this.writing}
        @click=${() => void this.publish(project, runtime)}>${shown?.published ? "Retry update" : "Prepare working directory"}</button>`
          : nothing
      }
      ${this.error ? publicationFailure(this.error) : nothing}
    </div>`;
  }

  private async publish(project: Project, runtime: BrowserRuntime) {
    if (!project.can_move || this.writing) return;
    this.writing = true;
    this.error = undefined;
    const visit = this.visit;
    this.host.requestUpdate();
    try {
      await runtime.mutate(publishDirectory(project), undefined);
    } catch (error) {
      if (visit === this.visit) this.error = error;
    } finally {
      if (visit === this.visit) {
        this.writing = false;
        this.host.requestUpdate();
      }
    }
  }
}

const statusText = {
  publishing: "Publishing…",
  unavailable: "Status unavailable",
  ready: "Up to date at last publish",
  pending: "Update pending",
};

function directoryState(
  writing: boolean,
  failed: boolean,
  shown: Directory | null | undefined,
): keyof typeof statusText {
  if (writing) return "publishing";
  if (failed) return "unavailable";
  return shown?.ready ? "ready" : "pending";
}

function publicationFailure(error: unknown) {
  return error instanceof LibraryReadError && error.status === 409
    ? banner("file_blocks", "An existing file blocks publication. Move it aside and try again.")
    : banner("unavailable", "The working directory is unavailable. Try again later.");
}
