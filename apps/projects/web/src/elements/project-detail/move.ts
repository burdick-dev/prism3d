import { type BrowserRuntime, type Resource, ResourceController } from "@prism3d/shared/runtime";
import { html, type LitElement, nothing } from "lit";
import { object, projectWrite, refreshFilesKeys } from "../../project-files/file-api";
import {
  decodeProject,
  destinationsResource,
  errorMessage,
  type Project,
  projectApi,
  projectResource,
  type StorageLocation,
} from "../../screen/library";
import { projectsOwner } from "../../screen/owner";
import { projectSource } from "../../screen/project-presentation";
import { banner, fieldValue, readFeedback } from "./ui";

type Outcome = { kind: "moved"; project: Project } | { kind: "unconfirmed" | "failed"; message: string };

export class MoveForm {
  private readonly locations: ResourceController<StorageLocation[]>;
  private selected = "";
  private visit = 0;
  busy = false;
  private failure: Extract<Outcome, { message: string }> | undefined;

  constructor(private readonly host: LitElement) {
    this.locations = new ResourceController(host);
  }

  open(runtime: BrowserRuntime) {
    this.close();
    this.locations.use(runtime, destinationsResource());
  }

  close() {
    ++this.visit;
    this.locations.use(undefined, undefined);
    this.selected = "";
    this.busy = false;
    this.failure = undefined;
  }

  render(project: Project, cover: unknown, runtime: BrowserRuntime, resource: Resource<Project>, dismiss: () => void) {
    const locations = this.locations.value;
    const choices = locations?.status === "ready" ? locations.data.filter(({ id }) => id !== project.location_id) : [];
    const valid = choices.find((location) => location.id === this.selected && location.available);
    return html`
      <div class="projects-project-detail-move-summary">${cover}<div><strong>${project.title}</strong>
        <p>${projectSource(project.source_url).name} · ${project.file_name}</p></div></div>
      <div class="project-destination">From <strong>${project.location_name}</strong></div>
      ${this.destination(choices)}
      <p>All revisions move together. The original stays available until every file is verified.</p>
      ${this.feedback()}
      <div class="projects-project-detail-chips">
        <button type="button" class="projects-project-detail-action" ?disabled=${this.busy || !valid}
          @click=${() => valid && void this.move(runtime, resource, project, valid, dismiss)}>
          ${this.busy ? "Moving…" : this.failure ? "Retry move" : "Move project"}
        </button>
        <button type="button" class="projects-project-detail-chip" ?disabled=${this.busy} @click=${dismiss}>Cancel</button>
      </div>`;
  }

  private feedback() {
    const failure = this.failure;
    return failure
      ? banner(failure.kind === "unconfirmed" ? "move_unconfirmed" : "move_request_failed", failure.message)
      : nothing;
  }

  private destination(choices: StorageLocation[]) {
    const retry = () => {
      this.selected = "";
      this.locations.retry();
      this.host.requestUpdate();
    };
    if (this.locations.value?.status !== "ready") {
      return readFeedback(
        this.locations.value,
        retry,
        "Loading storage locations…",
        "Could not load storage locations.",
      );
    }
    const available = choices.some((choice) => choice.available);
    return html`
      ${
        choices.length
          ? html`<label class="projects-project-detail-field">To
        <select class="projects-project-detail-input" .value=${this.selected} ?disabled=${this.busy}
          @change=${(event: Event) => {
            this.selected = fieldValue(event);
            this.host.requestUpdate();
          }}>
          <option value="" disabled>Choose a location</option>
          ${choices.map(
            ({ id, name, available, is_default }) => html`<option value=${id} ?disabled=${!available}>
            ${name}${is_default ? " · Default" : ""}${available ? "" : " · Unavailable"}</option>`,
          )}
        </select></label>`
          : nothing
      }
      ${
        !available
          ? html`${banner(
              choices.length ? "none_available" : "no_location",
              choices.length
                ? "No available storage locations."
                : "Add another location in Settings → Library, then try again.",
            )}
        <button type="button" class="projects-project-detail-chip" @click=${retry}>Try again</button>`
          : nothing
      }`;
  }

  private async move(
    runtime: BrowserRuntime,
    resource: Resource<Project>,
    project: Project,
    location: StorageLocation,
    dismiss: () => void,
  ) {
    if (this.busy) return;
    this.busy = true;
    const visit = this.visit;
    this.host.requestUpdate();
    const id = project.id;
    const outcome = await runtime
      .mutate<void, Outcome>(
        {
          owner: projectsOwner,
          record: () => projectResource(id).key,
          async write(_, context) {
            const fallback = "Could not move the project. Try again.";
            const body = {
              source_id: project.location_id,
              location_id: location.id,
              location_revision: project.location_revision,
            };
            const reply = await projectWrite(context, `${projectApi(id)}/move`, "POST", body).catch(() => undefined);
            if (!reply) return { kind: "unconfirmed", message: fallback };
            if (reply.status >= 400)
              return {
                kind: "failed",
                message: errorMessage(object(reply.data) ? reply.data["error"] : undefined, fallback),
              };
            const next = decodeProject(reply.data);
            if (reply.status === 200 && next?.id === id && next.location_id === location.id)
              return { kind: "moved", project: next };
            return { kind: "unconfirmed", message: fallback };
          },
          effects(outcome, _, cache) {
            if (outcome.kind === "moved") {
              cache.replace(resource, outcome.project);
              cache.replace(projectResource(id), outcome.project);
              cache.invalidate(...refreshFilesKeys(id));
            }
          },
        },
        undefined,
      )
      .catch(() => undefined);
    if (visit !== this.visit) return;
    this.busy = false;
    if (outcome?.kind === "moved") dismiss();
    else this.failure = outcome ?? { kind: "unconfirmed", message: "Could not move the project. Try again." };
    this.host.requestUpdate();
  }
}
