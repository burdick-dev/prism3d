import { html, type LitElement, nothing } from "lit";
import type { ProjectFile, ProjectModel } from "../../project-files/file-api";
import { type MetadataAction, metadataMutation } from "../../project-files/metadata";
import type { Project } from "../../screen/library";
import { type RevisionTarget, revisionLabel } from "./history";
import { banner, focusId } from "./ui";
import type { DetailVisit } from "./visit";

type Save = { action: MetadataAction; status: "saving" | "failed"; message?: string };

export class FileMetadata {
  private change: Save | undefined;

  constructor(
    private readonly host: LitElement,
    private readonly visit: DetailVisit,
  ) {}

  reset() {
    this.change = undefined;
  }

  assignment(project: Project, file: ProjectFile, models: ProjectModel[]) {
    const { change } = this;
    const result = change?.action.kind === "assign" && change.action.fileId === file.id ? change : undefined;
    return html`<div class="projects-project-detail-row"><label>Model
      <select class="projects-project-detail-input" id=${`file-model-${file.id}`} aria-label=${`Model for ${file.file_name}`}
        data-detail-model=${file.model_id ?? ""} ?disabled=${change?.status === "saving"}
        @change=${(event: Event) => {
          if (event.currentTarget instanceof HTMLSelectElement) void this.assign(project, file, event.currentTarget);
        }}>
        <option value="">Project files</option>
        ${models.map(({ id, name }) => html`<option value=${id}>${name}</option>`)}
      </select></label>
      ${result?.status === "saving" ? html`<span role="status">Moving file…</span>` : nothing}
      ${result?.status === "failed" && result.message ? banner("assign_failed", result.message) : nothing}</div>`;
  }

  updated() {
    // Apply after Lit has committed the options, including those in a destination
    // group newly mounted after reassigning the file.
    for (const select of this.host.querySelectorAll<HTMLSelectElement>("select[data-detail-model]")) {
      const saved = select.dataset["detailModel"] ?? "";
      if (select.value !== saved) select.value = saved;
    }
  }

  private async assign(project: Project, file: ProjectFile, source: HTMLSelectElement) {
    const generation = this.visit.generation;
    const error = await this.save(project, { kind: "assign", fileId: file.id, modelId: source.value || null });
    if (this.visit.generation !== generation) return;
    if (error) {
      if (source.isConnected) source.value = file.model_id ?? "";
      return;
    }
    await this.host.updateComplete;
    if (this.visit.generation === generation) focusId(this.host, `file-model-${file.id}`);
  }

  pin(project: Project, target: RevisionTarget) {
    const { revision } = target;
    const action = revision.pinned ? "Unpin" : "Pin";
    const { change } = this;
    const error =
      change?.status === "failed" && change.action.kind === "pin" && change.action.revisionId === revision.id;
    return html`<button type="button" class="projects-project-detail-chip" aria-label=${`${action} ${revisionLabel(target)}`}
      ?disabled=${change?.status === "saving"}
      @click=${() => void this.save(project, { kind: "pin", revisionId: revision.id, pinned: !revision.pinned })}>${action}</button>
      ${error ? banner("pin_unconfirmed", "Could not confirm the pin change. Try again.") : nothing}`;
  }

  async save(project: Project, action: MetadataAction) {
    const runtime = this.writer(project);
    if (!runtime) return "This project cannot be changed right now.";
    const pending: Save = { action, status: "saving" };
    this.change = pending;
    this.host.requestUpdate();
    const getHistory = () => (this.change === pending ? this.visit.history : undefined);
    const result = await runtime.mutate(metadataMutation(project.id, getHistory), action).catch(() => undefined);
    const failure =
      result?.kind === "saved" ? undefined : (result?.message ?? "Could not confirm this change. Try again.");
    if (this.change === pending) {
      this.change = failure ? { action, status: "failed", message: failure } : undefined;
      this.host.requestUpdate();
    }
    return failure;
  }

  private writer(project: Project) {
    const { runtime, session, record } = this.visit;
    if (this.change?.status === "saving" || runtime?.session !== session) return undefined;
    return record?.can_move && record.id === project.id ? runtime : undefined;
  }
}
