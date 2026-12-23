import type { BrowserRuntime } from "@prism3d/shared/runtime";
import { html, nothing } from "lit";
import {
  type Capture,
  captureSnapshot,
  type Detail,
  type Restore,
  releaseSnapshot,
  restoreSnapshot,
  type Summary,
} from "../../project-files/snapshots-api";
import { newId } from "../../screen/id";
import type { Project } from "../../screen/library";
import { projectAddress, projectLink } from "../../screen/navigation";
import { captureState, restoreState, SnapshotAttempt } from "./snapshot-attempt";
import { banner, fieldValue, isChecked } from "./ui";

const releaseNote = "A release is a permanent label. It does not publish anything.";

type Context = {
  runtime: BrowserRuntime;
  current: () => readonly Summary[];
  reloadFiles: () => Promise<boolean>;
  reloadProject: () => Promise<boolean>;
};

export class SnapshotCapture {
  private name = "";
  private notes = "";
  private release = false;
  private readonly attempt: SnapshotAttempt<Capture, Summary>;

  constructor(private readonly changed: () => void) {
    this.attempt = new SnapshotAttempt(changed);
  }

  disconnect() {
    this.attempt.use();
  }

  render(project: Project, generation: number, context: Context, select: (id: string) => void) {
    this.attempt.use(captureState(context.runtime.session, project.id));
    const submitted = this.attempt.submitted;
    const name = submitted?.name ?? this.name.trim();
    const notes = submitted?.description ?? this.notes.trim();
    const hint = snapshotNameHint(name, this.attempt.pinned ? [] : context.current());
    const longNotes = [...notes].length > 2000;
    const disabled = !name || !!hint || longNotes || this.attempt.blocked;
    return html`<form class="card projects-project-detail-form" @submit=${(event: SubmitEvent) => {
      event.preventDefault();
      if (!disabled)
        void this.submit(project.id, context, select, {
          generation,
          name,
          description: notes || null,
          release: this.release,
          request_id: newId(),
        });
    }}>
      <p>Capture the latest saved revision of every file. Unsaved changes are not included or scanned.</p>
      <div class="library-optional">
        <label class="projects-project-detail-field">Snapshot name<input class="projects-project-detail-input" required .value=${submitted?.name ?? this.name} ?disabled=${this.attempt.pinned}
          aria-invalid=${!!hint} @input=${(event: Event) => {
            this.name = fieldValue(event);
            this.changed();
          }}></label><span class="hint">${hint ?? "Up to 100 characters."}</span>
        <label class="projects-project-detail-field">Snapshot notes<textarea class="projects-project-detail-input" .value=${submitted?.description ?? this.notes} placeholder="Optional, up to 2,000 characters"
          aria-invalid=${longNotes} ?disabled=${this.attempt.pinned}
          @input=${(event: Event) => {
            this.notes = fieldValue(event);
            this.changed();
          }}></textarea></label>
      </div>
      <label class="projects-project-detail-chips"><input type="checkbox" .checked=${submitted?.release ?? this.release} ?disabled=${this.attempt.pinned}
        @change=${(event: Event) => {
          this.release = isChecked(event);
          this.changed();
        }}>Mark as release</label>
      <p class="library-file-meta">${releaseNote}</p>
      ${this.attempt.feedback("Reload files", context.reloadFiles)}
      <button type="submit" class="projects-project-detail-action" ?disabled=${disabled}>${this.attempt.retrying ? "Retry snapshot" : "Create snapshot"}</button>
    </form>`;
  }

  private async submit(id: string, context: Context, select: (id: string) => void, body: Capture) {
    const result = await this.attempt.submit(body, (request) =>
      context.runtime.mutate(captureSnapshot(id, context.current), request),
    );
    if (!result) return;
    this.name = "";
    this.notes = "";
    this.release = false;
    select(result.id);
  }
}

function snapshotNameHint(name: string, snapshots: readonly Summary[]) {
  if (snapshots.some((item) => item.name.toLowerCase() === name.toLowerCase()))
    return "This name is already in use. Choose another.";
  if ([...name].length > 100) return "Shorten the name to 100 characters.";
  return undefined;
}

export class SnapshotActions {
  private title = "";
  private open = false;
  private publishing = false;
  private releaseError = false;
  private readonly attempt: SnapshotAttempt<Restore, string>;

  constructor(
    private readonly changed: () => void,
    private readonly page: Document,
  ) {
    this.attempt = new SnapshotAttempt(changed);
  }

  disconnect() {
    this.attempt.use();
  }

  render(project: Project, snapshot: Detail, context: Context) {
    this.attempt.use(restoreState(context.runtime.session, project.id, snapshot.id));
    return html`${
      snapshot.release
        ? nothing
        : html`<div class="project-chips">
      <button type="button" class="project-chip" ?disabled=${this.publishing}
        @click=${() => void this.release(snapshot, context)}>Mark as release</button>
      <p class="library-file-meta">${releaseNote}</p>
      ${this.releaseError ? banner("release_unconfirmed", "Could not confirm the release label. Try again.") : nothing}
    </div>`
    }${this.restoreForm(project, snapshot, context)}`;
  }

  private restoreForm(project: Project, snapshot: Detail, context: Context) {
    const receipt = this.attempt.receipt;
    if (receipt)
      return html`<div class="project-chips">
      <p role="status">Created ${receipt.body.title}. ${projectLink(
        projectAddress(receipt.result),
        "Open restored project",
        { className: "library-text-link", page: this.page },
      )}</p>
      <button type="button" class="project-chip" @click=${() => this.start()}>Restore another copy</button>
    </div>`;
    if (!this.open && !this.attempt.pinned && !this.attempt.stale)
      return html`<button type="button" class="project-chip" @click=${() => this.start()}>Restore as new project</button>`;
    const submitted = this.attempt.submitted;
    const title = submitted?.title ?? this.title.trim();
    const long = [...title].length > 160;
    const disabled = !title || long || this.attempt.blocked;
    return html`<form class="projects-project-detail-form" @submit=${(event: SubmitEvent) => {
      event.preventDefault();
      if (!disabled) void this.restore(project, snapshot, context, title);
    }}>
      <p>Restore ${snapshot.name} and its dependencies into a new private project at <strong>${project.location_name}</strong>.
        This keeps edit history and never overwrites the source.</p>
      <label class="projects-project-detail-field">New project title<input class="projects-project-detail-input" required .value=${submitted?.title ?? this.title} aria-invalid=${long} ?disabled=${this.attempt.pinned}
        @input=${(event: Event) => {
          this.title = fieldValue(event);
          this.changed();
        }}>
      </label>
      <span class="hint">Up to 160 characters.</span>
      ${this.attempt.feedback("Reload project", context.reloadProject)}
      <div class="project-chips">
        <button type="submit" class="projects-project-detail-action" ?disabled=${disabled}>${this.attempt.retrying ? "Retry restore" : "Confirm restore"}</button>
        <button type="button" class="project-chip" ?disabled=${this.attempt.pinned}
          @click=${() => {
            this.open = false;
            this.changed();
          }}>Cancel</button>
      </div>
    </form>`;
  }

  private start() {
    this.title = "";
    this.attempt.clearReceipt();
    this.open = true;
    this.changed();
  }

  private async release(snapshot: Detail, context: Context) {
    if (this.publishing) return;
    this.publishing = true;
    this.releaseError = false;
    this.changed();
    const result = await context.runtime
      .mutate(releaseSnapshot(snapshot, context.current), undefined)
      .catch(() => undefined);
    this.publishing = false;
    this.releaseError = result?.kind !== "saved";
    this.changed();
  }

  private async restore(project: Project, snapshot: Detail, context: Context, title: string) {
    const body = { title, location_revision: project.location_revision, request_id: newId() };
    await this.attempt.submit(
      body,
      (request) => context.runtime.mutate(restoreSnapshot(project.id, snapshot.id), request),
      true,
    );
    this.changed();
  }
}
