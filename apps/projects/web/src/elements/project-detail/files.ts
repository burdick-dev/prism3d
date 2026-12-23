import { html, type LitElement, nothing } from "lit";
import { FileActions } from "../../intake/file-actions";
import type { Directory } from "../../project-files/directory-api";
import type { ProjectFile, ProjectHistory, ProjectModel } from "../../project-files/file-api";
import type { Project } from "../../screen/library";
import { fileCount } from "../../screen/project-presentation";
import { FileBrowser, groupSection } from "./browser";
import type { DetailContext, DetailDialogs } from "./dialogs";
import { OriginalDigest } from "./digest";
import { FileMetadata } from "./file-metadata";
import { type Fragment, fragmentAvailable, projectFragment } from "./fragments";
import {
  fileHistory,
  type HistoryView,
  importedFile,
  indexLineage,
  type RevisionTarget,
  revisionLabel,
} from "./history";
import { formatOf } from "./preview/format";
import { Snapshots } from "./snapshots";
import { banner, denied, detailId, focusId, readFeedback } from "./ui";
import type { DetailVisit } from "./visit";

export class DetailFiles {
  readonly metadata: FileMetadata;
  private readonly digest: OriginalDigest;
  private readonly snapshots: Snapshots;
  private readonly intake: FileActions;
  private readonly browser: FileBrowser;
  private readonly title = detailId("files");
  private readonly unavailable = detailId("missing");
  fragment: Fragment | undefined;
  private followed: Fragment | undefined;
  private pendingFocus: string | undefined;
  private focusHistory = false;

  constructor(
    private readonly host: LitElement,
    private readonly visit: DetailVisit,
    private readonly dialogs: DetailDialogs,
  ) {
    this.metadata = new FileMetadata(host, visit);
    this.digest = new OriginalDigest(host, () => visit.generation);
    this.snapshots = new Snapshots(host);
    this.intake = new FileActions(host);
    this.browser = new FileBrowser(host, () => {
      this.focusHistory = true;
    });
  }

  reset() {
    this.metadata.reset();
    this.digest.reset();
    this.snapshots.reset();
    this.intake.use(undefined, undefined);
    this.browser.reset();
    this.fragment = projectFragment(this.host.ownerDocument);
    this.followed = undefined;
    this.pendingFocus = undefined;
    this.focusHistory = false;
  }

  restrictWrites() {
    this.snapshots.restrictWrites();
    this.metadata.reset();
  }

  readonly hashChanged = (event: Event) => {
    const next = projectFragment(this.host.ownerDocument);
    // A native hashchange can arrive after the destination has already mounted.
    if (event instanceof HashChangeEvent && next?.anchor === this.fragment?.anchor) return;
    this.fragment = next;
    this.followed = undefined;
    this.pendingFocus = undefined;
    if (next?.kind === "snapshot") this.snapshots.revisit();
    this.host.requestUpdate();
  };

  sync(project: Project) {
    const { history, runtime } = this.visit;
    if (!runtime) return;
    this.intake.use(runtime, project.can_move ? project.id : undefined);
    this.snapshots.sync(project, runtime, history, this.fragment?.kind === "snapshot" ? this.fragment.id : undefined);
    this.reveal(project, history);
  }

  private reveal(project: Project, history: ProjectHistory | undefined) {
    const fragment = this.fragment;
    if (!fragment || fragment === this.followed || !this.historyChecked(project)) return;
    this.followed = fragment;
    const available = fragmentAvailable(fragment, history);
    if (fragment.kind === "snapshot" && available) return;
    this.revealHistory(fragment, history);
    this.pendingFocus = available ? fragment.anchor : this.unavailable;
  }

  private historyChecked(project: Project) {
    return project.file_count === undefined || !!this.visit.history || this.visit.files.value?.status === "failed";
  }

  private revealHistory(fragment: Fragment, history: ProjectHistory | undefined) {
    if (fragment.kind === "snapshot" || !history?.models) return;
    const target = this.host.ownerDocument.getElementById(fragment.anchor);
    if (fragment.kind === "model" || !target || !this.host.contains(target))
      this.browser.reveal(fragment, history.files);
  }

  updated() {
    this.metadata.updated();
    this.snapshots.updated();
    if (this.pendingFocus && focusId(this.host, this.pendingFocus)) this.pendingFocus = undefined;
    if (this.focusHistory) {
      this.host.querySelector<HTMLElement>("[data-detail-history]")?.focus();
      this.focusHistory = false;
    }
  }

  render(context: DetailContext, directory: Directory | null) {
    const { project, runtime, asset } = context;
    const { history, files } = this.visit;
    const historyEnabled = project.file_count !== undefined;
    return html`<section id="files" tabindex="-1" class="projects-project-detail-files" aria-labelledby=${this.title}>
      ${this.heading(project, history)}
      ${this.fragmentNotice(project, history)}
      ${
        history
          ? this.snapshots.render({
              project,
              history,
              runtime,
              asset,
              reloadFiles: () => this.visit.reloadFiles(),
              reloadProject: () => this.visit.reloadProject(),
            })
          : nothing
      }
      ${
        historyEnabled
          ? readFeedback(
              files.value,
              () => files.retry(),
              "Loading project files…",
              "Could not load project files.",
              "Could not refresh project files. The revision history may be out of date.",
            )
          : nothing
      }
      ${denied(files.value) ? nothing : this.list(context, history, history?.generation === directory?.generation ? directory : null)}
    </section>${this.intake.render()}`;
  }

  private fragmentNotice(project: Project, history: ProjectHistory | undefined) {
    const fragment = this.fragment;
    if (!fragment || !this.historyChecked(project) || fragmentAvailable(fragment, history)) return nothing;
    return html`<div id=${this.unavailable} tabindex="-1">
      ${banner(`${fragment.kind}_unavailable`, `This ${fragment.kind} is unavailable.`)}</div>`;
  }

  private heading(project: Project, history: ProjectHistory | undefined) {
    return html`<header class="projects-project-detail-heading"><h3 id=${this.title} class="projects-project-detail-section-title">Files</h3>
      <div class="projects-project-detail-chips"><p>${fileCount(history?.files.length ?? project.file_count)}</p>
        ${history && project.can_move ? html`${history.models ? this.modelButton() : nothing}${this.intake.action(project)}` : nothing}
      </div></header>`;
  }

  private list(context: DetailContext, history: ProjectHistory | undefined, directory: Directory | null) {
    const { project } = context;
    const files = history?.files ?? [];
    const view: HistoryView = {
      project,
      lineage: history?.models ? indexLineage(history) : undefined,
      asset: context.asset,
      actions: (target) => this.actions(context, target, history?.models !== undefined),
      digest: (hash) => this.digest.render(hash),
    };
    const hasImport = files.some((file) => file.revisions[0]?.id === project.revision_id);
    const models = history?.models;
    return html`${!hasImport ? importedFile(view) : nothing}
      ${
        models
          ? this.browser.render({ project, files, models, directory }, (model, group, paths, latest) =>
              groupSection(
                model,
                project.can_move && model ? this.modelButton(model) : nothing,
                group,
                this.group(view, models, group, paths, latest),
              ),
            )
          : files.map((file) => fileHistory(view, file, undefined, false, nothing))
      }`;
  }

  private group(
    view: HistoryView,
    models: ProjectModel[],
    files: ProjectFile[],
    paths: Map<string, string> | undefined,
    latest: boolean,
  ) {
    return files.map((file) =>
      fileHistory(
        view,
        file,
        paths?.get(file.id),
        latest,
        view.project.can_move && models.length ? this.metadata.assignment(view.project, file, models) : nothing,
      ),
    );
  }

  private modelButton(model?: ProjectModel) {
    return html`<button type="button" class="projects-project-detail-chip" aria-haspopup="dialog"
      aria-label=${model ? `Rename ${model.name}` : nothing} @click=${(event: Event) => this.dialogs.name(event, model)}>${model ? "Rename" : "New model"}</button>`;
  }

  private actions(context: DetailContext, target: RevisionTarget, lineage: boolean) {
    const { project } = context;
    const { revision } = target;
    const label = revisionLabel(target);
    const open = (kind: "preview" | "trace" | "inputs", event: Event) =>
      this.dialogs.action(kind, target, event, context);
    return html`
      ${
        formatOf(revision.file_name)
          ? dialogButton("Preview", `Preview ${label}`, (event) => open("preview", event))
          : html`<span class="projects-project-detail-meta">Preview not supported</span>`
      }
      ${lineage ? dialogButton("Trace", `Trace ${label}`, (event) => open("trace", event)) : nothing}
      ${
        lineage && project.can_move && revision.derivation === null
          ? dialogButton("Record inputs", `Record inputs for ${label}`, (event) => open("inputs", event))
          : nothing
      }
      ${this.writes(project, target)}`;
  }

  private writes(project: Project, target: RevisionTarget) {
    if (!project.can_move) return nothing;
    return html`${this.intake.action(project, target)}${this.intake.forkAction(project, target)}
      ${typeof target.revision.pinned === "boolean" ? this.metadata.pin(project, target) : nothing}`;
  }
}

function dialogButton(text: string, label: string, open: (event: Event) => void) {
  return html`<button type="button" class="projects-project-detail-chip" aria-haspopup="dialog" aria-label=${label} @click=${open}>${text}</button>`;
}
