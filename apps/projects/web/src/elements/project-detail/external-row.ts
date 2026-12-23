import { html, nothing } from "lit";
import type { ExternalChange, Review } from "../../project-files/external-api";
import type { ProjectModel } from "../../project-files/file-api";
import { projectSize } from "../../screen/project-presentation";
import { fieldValue, isChecked } from "./ui";

type Decision = {
  disabled: boolean;
  models: ProjectModel[];
  chosen: string;
  choose: (id: string) => void;
  confirmed: boolean;
  confirm: (value: boolean) => void;
  save: (review: Review) => void;
};

export class ExternalDecisions {
  private readonly models = new Map<string, string>();
  private readonly branches = new Set<string>();

  constructor(private readonly changed: () => void) {}

  clearBranches() {
    this.branches.clear();
  }

  reset() {
    this.models.clear();
    this.clearBranches();
  }

  render(change: ExternalChange, disabled: boolean, models: ProjectModel[], save: Decision["save"]) {
    const key = JSON.stringify(change);
    return externalRow(change, {
      disabled,
      models,
      save,
      chosen: this.models.get(key) ?? change.model_id ?? "",
      choose: (id) => {
        this.models.set(key, id);
        this.changed();
      },
      confirmed: this.branches.has(change.path),
      confirm: (value) => {
        if (value) this.branches.add(change.path);
        else this.branches.delete(change.path);
        this.changed();
      },
    });
  }
}

function externalRow(change: ExternalChange, decision: Decision) {
  return html`<fieldset class="projects-project-detail-change" aria-label=${change.path}>
    <div class="projects-project-detail-heading"><strong>${change.path}</strong>
      <span class="projects-project-detail-meta">${projectSize(change.size)}</span></div>
    <p>${describe(change)}</p>
    ${change.kind === "new" ? newFile(change, decision) : existing(change, decision)}
  </fieldset>`;
}

function existing(change: ExternalChange, { disabled, confirmed, confirm, save }: Decision) {
  const { kind } = change;
  if (kind === "new" || kind === "pending") return nothing;
  const conflict = kind === "conflict";
  return html`${
    conflict
      ? html`<label class="projects-project-detail-chips">
    <input type="checkbox" .checked=${confirmed} ?disabled=${disabled}
      @change=${(event: Event) => confirm(isChecked(event))}>Keep the newer revision and save a branch</label>`
      : nothing
  }
    <button type="button" class="projects-project-detail-action" ?disabled=${disabled || (conflict && !confirmed)}
      @click=${() => save({ change })}>${actions[kind]}</button>`;
}

function newFile(change: ExternalChange, { chosen, choose, disabled, models, save }: Decision) {
  const unavailable = !!chosen && !models.some(({ id }) => id === chosen);
  return html`<div class="projects-project-detail-row"><label>Model
    <select class="projects-project-detail-input" .value=${chosen} ?disabled=${disabled} @change=${(event: Event) => choose(fieldValue(event))}>
      <option value="">Unassigned</option>
      ${unavailable ? html`<option value=${chosen} disabled>Suggested model unavailable</option>` : nothing}
      ${models.map(({ id, name }) => html`<option value=${id} .selected=${id === chosen}>${name}</option>`)}
    </select></label>
    <button type="button" class="projects-project-detail-action" ?disabled=${disabled || unavailable}
      @click=${() => save({ change, model_id: chosen || null })}>Add file</button>
  </div>`;
}

const actions = {
  modified: "Save revision",
  renamed: "Confirm move",
  missing: "Restore copy",
  conflict: "Save branch",
};

function describe({ kind, previous_path, revision_number }: ExternalChange) {
  const revision = `revision ${revision_number}`;
  return {
    modified: `Modified since ${revision}. Save as a new revision.`,
    new: "New file. Adding it will not run it or assign inputs.",
    renamed: `Moved from ${previous_path}. Keep the same file and ${revision}.`,
    missing: `Missing copy. Nothing was deleted from history. Restore ${revision} only if the path is still empty.`,
    conflict: `Conflict: this edit started from older ${revision}. Saving a branch keeps the newer revision.`,
    pending: "Pending: the file may be busy, too new or empty. Scan again later.",
  }[kind];
}
