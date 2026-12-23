import { type BrowserRuntime, ResourceController } from "@prism3d/shared/runtime";
import { html, type LitElement, nothing } from "lit";
import type { ProjectHistory } from "../../project-files/file-api";
import { changes, current } from "../../project-files/snapshot-changes";
import { type Detail, type Summary, snapshotResource, snapshotsResource } from "../../project-files/snapshots-api";
import type { Project } from "../../screen/library";
import { fileCount } from "../../screen/project-presentation";
import { clearFragment } from "./fragments";
import { capturedFiles } from "./snapshot-files";
import { SnapshotActions, SnapshotCapture } from "./snapshot-forms";
import { banner, detailId, fieldValue, focusId, readData, readFeedback, savedDate } from "./ui";

type Context = {
  project: Project;
  history: ProjectHistory;
  runtime: BrowserRuntime;
  asset: (path: string) => string;
  reloadFiles: () => Promise<boolean>;
  reloadProject: () => Promise<boolean>;
};

export class Snapshots {
  private readonly id = detailId("snapshots");
  private readonly list: ResourceController<{ snapshots: Summary[] }>;
  private readonly detail: ResourceController<Detail>;
  private readonly compare: ResourceController<Detail>;
  private readonly changed = () => this.host.requestUpdate();
  private listBound = false;
  private boundId = "";
  private compared = "";
  private manual: string | null = null;
  private selected: string | null = null;
  private pendingFocus = false;
  private visit = 0;
  private capture = new SnapshotCapture(this.changed);
  private readonly forms = new Map<string, SnapshotActions>();

  constructor(private readonly host: LitElement) {
    this.list = new ResourceController(host);
    this.detail = new ResourceController(host);
    this.compare = new ResourceController(host);
  }

  reset() {
    ++this.visit;
    this.manual = null;
    this.selected = null;
    this.clearForms();
    this.closeReaders();
  }

  restrictWrites() {
    ++this.visit;
    this.clearForms();
  }

  private clearForms() {
    this.capture.disconnect();
    for (const form of this.forms.values()) form.disconnect();
    this.capture = new SnapshotCapture(this.changed);
    this.forms.clear();
  }

  private closeReaders() {
    this.listBound = false;
    this.boundId = "";
    this.compared = "";
    this.pendingFocus = false;
    this.list.use(undefined, undefined);
    this.detail.use(undefined, undefined);
    this.compare.use(undefined, undefined);
  }

  sync(
    project: Project | undefined,
    runtime: BrowserRuntime,
    history: ProjectHistory | undefined,
    requested: string | undefined,
  ) {
    const selected = requested ?? this.manual;
    if (!project || !Number.isSafeInteger(history?.generation) || selected === null) {
      if (this.listBound) this.closeReaders();
      this.selected = selected;
      return;
    }
    this.ensureList(project.id, runtime);
    this.syncSelection(selected, project.id, runtime);
  }

  private ensureList(id: string, runtime: BrowserRuntime) {
    if (this.listBound) return;
    this.listBound = true;
    this.list.use(runtime, snapshotsResource(id));
    this.pendingFocus = true;
  }

  private syncSelection(selected: string, project: string, runtime: BrowserRuntime) {
    if (selected !== this.selected) this.clearComparison();
    this.selected = selected;
    const found = selected && this.summaries().some(({ id }) => id === selected) ? selected : "";
    if (found !== this.boundId) {
      this.boundId = found;
      this.detail.use(runtime, found ? snapshotResource(project, found) : undefined);
    }
  }

  private clearComparison() {
    this.compared = "";
    this.compare.use(undefined, undefined);
    this.pendingFocus = true;
  }

  updated() {
    if (!this.pendingFocus || !this.selected) return;
    this.pendingFocus = !(focusId(this.host, `snapshot-${this.selected}`) || focusId(this.host, `${this.id}-missing`));
  }

  revisit() {
    this.pendingFocus = true;
  }

  private readonly summaries = () => readData(this.list.value)?.snapshots ?? [];

  private select(id: string | null) {
    clearFragment(this.host.ownerDocument, "snapshot");
    this.manual = id;
    this.changed();
  }

  render(context: Context) {
    const generation = context.history.generation;
    if (generation === undefined || !Number.isSafeInteger(generation)) return nothing;
    const open = this.selected !== null;
    return html`<div>
      <button type="button" class="project-chip" aria-expanded=${open} aria-controls=${this.id}
        @click=${() => this.select(open ? null : "")}>Snapshots</button>
      <section id=${this.id} aria-label="Snapshots" ?hidden=${!open}>${open ? this.panel(context, generation) : nothing}</section>
    </div>`;
  }

  private panel(context: Context, generation: number) {
    const value = this.list.value;
    const data = readData(value);
    const scope = this.visit;
    const selected = this.selected;
    const form = this.formContext(context);
    return html`
      ${readFeedback(
        value,
        () => this.list.retry(),
        "Loading snapshots…",
        "Snapshots are unavailable.",
        "Could not refresh snapshots. The list may be out of date.",
      )}
      ${
        data
          ? html`<div class="snapshots">
        ${
          context.project.can_move
            ? this.capture.render(context.project, generation, form, (id) => {
                if (this.visit === scope && this.selected !== null) this.select(id);
              })
            : nothing
        }
        ${
          data.snapshots.length || selected
            ? html`<div class="projects-project-detail-snapshot-layout">
          <div class="projects-project-detail-snapshot-list">${data.snapshots.map((item) => this.row(item))}</div>
          ${selected ? this.selection(selected, context) : nothing}
        </div>`
            : html`<p>No snapshots yet.</p>`
        }
      </div>`
          : nothing
      }`;
  }

  private row(item: Summary) {
    return html`<div class="projects-project-detail-snapshot-row">
      <div class="projects-project-detail-chips"><button type="button" class="projects-project-detail-chip" aria-pressed=${item.id === this.selected}
        aria-label=${`View snapshot ${item.name}`} @click=${() => this.select(item.id)}>${item.name}</button>
        ${item.release ? html`<span class="projects-project-detail-snapshot-release">Release</span>` : nothing}
      </div>
      <p class="library-file-meta">${fileCount(item.file_count)} · <time datetime=${item.created_at}>${savedDate.format(new Date(item.created_at))}</time></p>
      <p class="library-file-meta">Saved by profile: ${item.created_by}</p>
    </div>`;
  }

  private selection(id: string, context: Context) {
    if (id !== this.boundId)
      return html`<div id=${`${this.id}-missing`} tabindex="-1">${banner("snapshot_unavailable", "This snapshot is unavailable.")}</div>`;
    const value = this.detail.value;
    const snapshot = readData(value);
    return html`
      ${readFeedback(value, () => this.detail.retry(), "Loading snapshot…", "This snapshot is unavailable.", "This snapshot may be out of date.")}
      ${snapshot?.id === id ? this.record(snapshot, context) : nothing}`;
  }

  private record(snapshot: Detail, context: Context) {
    const form = this.forms.get(snapshot.id) ?? new SnapshotActions(this.changed, this.host.ownerDocument);
    if (context.project.can_move) this.forms.set(snapshot.id, form);
    return html`<div class="card projects-project-detail-file">
      <h4 class="projects-project-detail-subtitle" id=${`snapshot-${snapshot.id}`} tabindex="-1">${snapshot.name}</h4>
      ${snapshot.description ? html`<p class="projects-project-detail-snapshot-notes">${snapshot.description}</p>` : nothing}
      ${context.project.can_move ? form.render(context.project, snapshot, this.formContext(context)) : nothing}
      ${this.comparison(snapshot, context)}
      ${capturedFiles(snapshot, context.asset)}
    </div>`;
  }

  private formContext(context: Context) {
    return {
      runtime: context.runtime,
      current: this.summaries,
      reloadFiles: context.reloadFiles,
      reloadProject: context.reloadProject,
    };
  }

  private comparison(snapshot: Detail, context: Context) {
    const summaries = this.summaries().filter(({ id }) => id !== snapshot.id);
    return html`<div class="projects-project-detail-compare"><label>Compare with
      <select class="projects-project-detail-input" .value=${this.compared} @change=${(event: Event) => this.compareWith(fieldValue(event), context)}>
        <option value="">Choose a comparison</option><option value="current">Current project</option>
        ${summaries.map(({ id, name }) => html`<option value=${id}>${name}</option>`)}
      </select></label>
      ${
        this.compared
          ? html`<section aria-label="Changes" aria-live="polite">
        <p>Changes from ${snapshot.name} to the selected version:</p>
        ${this.compareChanges(snapshot, context.history)}
      </section>`
          : nothing
      }</div>`;
  }

  private compareWith(id: string, { project, runtime }: Context) {
    this.compared = id;
    this.compare.use(runtime, id && id !== "current" ? snapshotResource(project.id, id) : undefined);
    this.changed();
  }

  private compareChanges(snapshot: Detail, history: ProjectHistory) {
    const value = this.compare.value;
    const other = this.compared === "current" ? current(history) : readData(value);
    const items = other && changes(snapshot, other);
    return html`${this.compared !== "current" ? readFeedback(value, () => this.compare.retry(), "Comparing…", "This comparison is unavailable.") : nothing}
      ${items ? (items.length ? html`<ul>${items.map(({ text }) => html`<li>${text}</li>`)}</ul>` : html`<p>No changes to files or models.</p>`) : nothing}`;
  }
}
