import type { BrowserRuntime } from "@prism3d/shared/runtime";
import { html, nothing, type ReactiveControllerHost } from "lit";
import { type FileRevision, revisionChoices } from "../project-files/file-api";
import type { Library, Project } from "../screen/library";
import { projectSize } from "../screen/project-presentation";
import { storedWebUrl } from "../screen/web-url";
import { saveActions, saveFeedback } from "./grouped-intake";
import { type RevisionStart, revisionAttempt } from "./import-attempts";
import { IntakeTransfer } from "./intake-transfer";
import type { BoundProject } from "./review-plan";
import { LocationChoice, ProjectReview } from "./review-resources";
import { alert, field, intakeClass, preventSubmit, select } from "./ui";

interface RenderOptions {
  readonly library: Library;
  readonly runtime: BrowserRuntime;
  readonly saved: (project: string) => void;
  readonly cancel: () => void;
}

interface PinnedOrigin {
  readonly project: Project;
  readonly revision: FileRevision;
  readonly number: number;
}

export function retained(revision?: FileRevision) {
  return Boolean(revision?.sha256 && revision.size);
}

export class RevisionCopy {
  readonly save: IntakeTransfer;
  private readonly source: ProjectReview;
  private readonly other: ProjectReview;
  private readonly location: LocationChoice;
  private scope: string | undefined;
  private fixed: PinnedOrigin | undefined;
  private sourceId = "";
  private revisionId = "";
  private projectId = "";
  private name = "";
  private newModel = false;

  constructor(private readonly host: ReactiveControllerHost) {
    this.source = new ProjectReview(host);
    this.other = new ProjectReview(host);
    this.location = new LocationChoice(host);
    this.save = new IntakeTransfer(host);
  }

  begin(scope?: string, fixed?: PinnedOrigin) {
    this.clear();
    this.scope = scope;
    this.fixed = fixed;
    this.sourceId = fixed?.project.id ?? "";
    this.revisionId = fixed?.revision.id ?? "";
  }

  clear() {
    this.save.reset();
    this.location.reset();
    this.scope = undefined;
    this.fixed = undefined;
    this.sourceId = "";
    this.revisionId = "";
    this.projectId = "";
    this.name = "";
    this.newModel = false;
  }

  use(runtime?: BrowserRuntime) {
    this.source.use(runtime, this.sourceId);
    this.other.use(runtime, this.newModel && this.sourceId !== this.projectId ? this.projectId : undefined);
    this.location.use(this.newModel ? undefined : runtime);
  }

  private get destination() {
    return this.sourceId === this.projectId ? this.source : this.other;
  }

  render(options: RenderOptions) {
    const { library, runtime, saved } = options;
    const changed = !this.scope || this.scope !== library.importScope;
    const plan = this.plan();
    const projects = library.projects.filter(({ can_move }) => can_move);
    const destination = this.newModel
      ? this.destination.current?.project.location_name
      : this.location.destination?.name;
    return html`<form class=${intakeClass("grid")} aria-label="Start from a saved revision" @submit=${preventSubmit}>
      <fieldset class=${`card ${intakeClass("panel")}`} ?disabled=${Boolean(this.save.pinned) || changed}>
        <h3>Choose a starting point</h3>
        ${this.origin(projects)}
        ${this.target(projects)}
      </fieldset>
      <aside class=${`card ${intakeClass("panel")}`}>
        <h3>An independent history</h3>
        <p>Library copies the exact original and its credit on the server. The source stays unchanged. No files leave your device.</p>
        <p>Use private projects you can edit. A new project is private to you.</p>
        ${changed ? alert("profile_changed", "Your profile changed. Return to Library and start again.") : nothing}
        ${saveFeedback(this.save, "Copying the saved revision…", this.refresh, "Refresh selection")}
        ${saveActions(this.save, {
          ...options,
          changed,
          ready: Boolean(plan && destination && !changed && !this.save.pinned),
          submit: () => {
            if (plan && destination && this.scope && !changed) {
              const scope = this.scope;
              this.save.start(runtime, () => revisionAttempt(plan, scope, destination), saved);
            }
          },
        })}
      </aside>
    </form>`;
  }

  private plan(): RevisionStart | undefined {
    const current = this.source.current;
    const name = this.name.trim();
    const revision = current?.history.files
      .flatMap(({ revisions }) => revisions)
      .find(({ id }) => id === this.revisionId);
    if (!current || !retained(revision) || !name) return;
    const source = { ...current.binding, revision_id: this.revisionId };
    if (this.newModel) {
      const destination = this.destination.current;
      if (!destination || name.length > 80) return;
      return {
        source,
        location_id: destination.project.location_id,
        destination: { ...destination.binding, type: "new_model", name },
      };
    }
    const location = this.location.destination;
    return location && name.length <= 160
      ? { source, location_id: location.id, destination: { type: "new", title: name } }
      : undefined;
  }

  private origin(projects: Project[]) {
    const current = this.source.current;
    return html`${
      this.fixed
        ? html`<p>From <strong>${this.fixed.revision.file_name}, revision ${this.fixed.number}</strong> in ${this.fixed.project.title}</p>`
        : projectPicker("Source project", projects, this.sourceId, (id) => {
            this.sourceId = id;
            this.revisionId = "";
            this.save.reset();
          })
    }
      ${this.source.feedback("Loading revisions…", "Could not load the source project.")}
      ${current ? this.revision(current) : nothing}`;
  }

  private revision(current: BoundProject) {
    const byId = new Map(
      current.history.files.flatMap(({ revisions }) => revisions.map((revision) => [revision.id, revision])),
    );
    const selected = byId.get(this.revisionId);
    const options = revisionChoices(current.history).map(({ id, label }) => {
      const available = retained(byId.get(id));
      return { id, label: available ? label : `${label} · No retained original`, disabled: !available };
    });
    return html`${
      this.fixed
        ? nothing
        : select(
            "Saved revision",
            this.revisionId,
            (id) => {
              this.revisionId = id;
              this.save.reset();
            },
            [{ id: "", label: "Choose an exact save" }, ...options],
          )
    }
    ${selected ? html`<p>${selected.file_name} · ${projectSize(selected.size)}</p>${credit(selected)}` : nothing}
    ${this.revisionId && !retained(selected) ? alert("original_unavailable", "No retained original is available for this revision.") : nothing}`;
  }

  private target(projects: Project[]) {
    const locked = this.save.pinned?.location;
    return html`${select(
      "Start as",
      this.newModel ? "model" : "project",
      (kind) => {
        this.newModel = kind === "model";
        this.save.reset();
      },
      [
        { id: "project", label: "New project" },
        { id: "model", label: "New model" },
      ],
    )}
    ${this.newModel ? this.modelDestination(projects) : nothing}
    ${field(
      this.newModel ? "Model name" : "Project name",
      this.name,
      (name) => {
        this.name = name;
        this.host.requestUpdate();
      },
      { required: true, max: this.newModel ? 80 : 160 },
    )}
    ${this.newModel ? modelLocation(locked ?? this.destination.current?.project.location_name) : this.location.render(Boolean(locked), locked)}`;
  }

  private modelDestination(projects: Project[]) {
    return html`${projectPicker("Destination project", projects, this.projectId, (id) => {
      this.projectId = id;
      this.save.reset();
    })}
    ${this.projectId ? this.destination.feedback("Checking destination…", "Could not load the destination.") : nothing}
    ${this.name.length > 80 ? alert("name_too_long", "Use a model name of up to 80 characters.") : nothing}`;
  }

  private refresh = () => {
    this.source.refresh();
    if (this.destination === this.other) this.other.refresh();
    if (!this.newModel) this.location.refresh();
    this.save.reset();
  };
}

function modelLocation(name?: string) {
  return name ? html`<p>Save to <strong>${name}</strong></p>` : nothing;
}

function projectPicker(label: string, projects: Project[], value: string, change: (id: string) => void) {
  const options = projects.map(({ id, title, location_name, file_name }) => ({
    id,
    label: `${title} · ${location_name} · ${file_name}`,
  }));
  if (value && !options.some(({ id }) => id === value))
    options.push({ id: value, label: "Selected project unavailable" });
  return select(label, value, change, [{ id: "", label: "Choose a project" }, ...options]);
}

const fields = [
  ["creator", "Creator"],
  ["profile_author", "Profile author"],
  ["license", "License"],
  ["license_url", "License URL"],
  ["source_url", "Source"],
] as const;

function credit({ attribution, file_name }: FileRevision) {
  if (!attribution) return html`<p>Attribution unknown</p>`;
  return html`<details class=${intakeClass("credit")} aria-label=${`Credit for ${file_name}`}>
    <summary aria-label=${`Attribution for ${file_name}`}>Attribution</summary>
    ${creditRecord(attribution)}
    ${attribution.source_credits?.map(creditRecord)}
  </details>`;
}

function creditRecord({
  user,
  embedded,
  method,
  acquired_at,
}: Omit<NonNullable<FileRevision["attribution"]>, "source_credits">) {
  const href = user.source_url && storedWebUrl(user.source_url)?.href;
  return html`<p>Acquired: ${method} · <time datetime=${acquired_at}>${acquired_at}</time></p>
    ${embedded.profile_title ? html`<p>Embedded profile: ${embedded.profile_title}</p>` : nothing}
    <table class=${intakeClass("credit-table")}>
      <thead><tr><th scope="col">Attribution</th><th scope="col">User supplied</th><th scope="col">Embedded</th></tr></thead>
      <tbody>${fields.map(
        ([key, label]) => html`<tr><th scope="row">${label}</th>
        <td><bdi>${user[key]?.trim() || "Unknown"}</bdi></td><td><bdi>${embedded[key]?.trim() || "Unknown"}</bdi></td></tr>`,
      )}</tbody>
    </table>
    ${href ? html`<a href=${href} target="_blank" rel="noreferrer">Open listing</a>` : nothing}`;
}
