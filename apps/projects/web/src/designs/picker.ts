import { html, nothing } from "lit";
import type { Project } from "../screen/library";
import { projectAddress } from "../screen/navigation";
import { projectsHref } from "../screen/owner";
import { readFailure, selection } from "./detail";
import type { Editor } from "./editor";
import { createReference } from "./form";
import { type Design, type DesignQueue, type LibraryTarget, linkedTarget } from "./model";
import type { DesignReads } from "./reads";
import { denied, kinds, type ReferenceKind } from "./references";
import { type Actions, button, guidance, header, notice, panels } from "./view";

interface PickerView {
  readonly editor: Editor;
  readonly actions: Actions;
  readonly reads: DesignReads;
  readonly queue: DesignQueue;
  readonly page: Document;
  readonly item?: Design;
}

export function picker(view: PickerView) {
  const {
    editor: { picker: current, screen },
    actions,
    item,
  } = view;
  function cancel() {
    if (item) return actions.show({ kind: "detail", id: item.id }, "link-design");
    if (screen.kind === "pick" && screen.projectId) return actions.show({ kind: "list" });
    actions.show({ kind: "choose" }, "pick-design");
  }
  return html`${header("Choose a reference")}${panels(
    html`<section class="projects-my-designs-panel">
      <p class="projects-my-designs-label">Library · Private reference</p>
      ${current.kind === "preview" ? preview(view, current.target) : projects(view, current.projectId, current.choice)}
      ${button("Cancel", cancel, { tone: "secondary" })}
    </section>`,
    guidance(
      "A link, not a copy",
      "Use the same project for separate experiments. Choose a revision or snapshot to keep an exact version.",
    ),
  )}`;
}

function projects(view: PickerView, selected: string, kind?: ReferenceKind) {
  const { editor, actions, reads } = view;
  const library = reads.library.value;
  const choices = reads.choices.value;
  if (library?.status === "failed") return readFailure(() => reads.library.retry());
  if (library?.status !== "ready") return html`<p role="status">Loading Library…</p>`;
  const { projects } = library.data;
  if (!projects.length)
    return html`<p class="projects-my-designs-copy">No projects available. Save a project in Library first.</p>`;
  function select(projectId: string) {
    editor.picker = { kind: "projects", projectId };
    actions.render();
  }
  if (choices?.status === "failed" && denied(choices.error)) {
    return html`${notice("Reference unavailable", "reference-unavailable")}
      ${button(
        "Choose another project",
        () => {
          select("");
          reads.library.retry();
        },
        { tone: "secondary" },
      )}`;
  }
  return html`<label class="projects-my-designs-field">Library project
    <select class="projects-my-designs-control" @change=${(event: Event) => {
      if (event.currentTarget instanceof HTMLSelectElement) select(event.currentTarget.value);
    }}>
      <option value="" .selected=${selected === ""}>Choose a project</option>
      ${projects.map((row) => html`<option value=${row.id} .selected=${row.id === selected}>${row.title} · ${row.id.slice(0, 8)}</option>`)}
    </select></label>
    ${
      selected
        ? projectPicker(
            view,
            projects.find(({ id }) => id === selected),
            kind,
          )
        : nothing
    }`;
}

function projectPicker(view: PickerView, project: Project | undefined, kind: ReferenceKind | undefined) {
  const { editor, actions, page, queue } = view;
  if (!project) return notice("This project is no longer available.", "reference-unavailable");
  const { id: projectId } = project;
  function pick(target: LibraryTarget) {
    editor.draft = undefined;
    editor.picker = { kind: "preview", target };
    actions.render();
  }
  function choose(choice: keyof typeof kinds) {
    if (choice === "project") return pick({ project_id: projectId });
    editor.picker = { kind: "projects", projectId, choice };
    actions.render();
  }
  const count = queue.items.filter((item) => linkedTarget(item)?.project_id === project.id).length;
  return html`<h2 class="projects-my-designs-heading">${project.title}</h2>
    <p class="projects-my-designs-copy">${[project.creator, project.license].filter(Boolean).join(" · ")}</p>
    ${count ? html`<p class="projects-my-designs-copy">${count === 1 ? "1 design already links" : `${count} designs already link`} to this project.</p>` : nothing}
    <p class="projects-my-designs-copy">Choose how specifically to link this work.</p>
    ${(["project", "model", "revision", "snapshot"] as const).map(
      (key) => html`<button
      class="projects-my-designs-choice" type="button" aria-label=${kinds[key]} aria-pressed=${kind === key}
      @click=${() => choose(key)}>${kinds[key]}</button>`,
    )}
    ${kind ? choices(view.reads, project.id, kind, pick) : nothing}
    <a class="link-chip" target="_blank" rel="noreferrer"
      href=${projectsHref(page, projectAddress(project.id))}>View project <span aria-hidden="true">↗</span></a>`;
}

function choices(reads: DesignReads, project_id: string, kind: ReferenceKind, onPick: (target: LibraryTarget) => void) {
  const result = reads.choices.value;
  if (result?.status === "failed") return readFailure(() => reads.choices.retry());
  if (result?.status !== "ready") return html`<p role="status">Loading choices…</p>`;
  if (!result.data.length) return html`<p role="status">No saved choices of this kind.</p>`;
  function choose(event: Event) {
    if (!(event.currentTarget instanceof HTMLSelectElement) || !event.currentTarget.value) return;
    const id = event.currentTarget.value;
    if (kind === "model") onPick({ project_id, model_id: id });
    if (kind === "revision") onPick({ project_id, revision_id: id });
    if (kind === "snapshot") onPick({ project_id, snapshot_id: id });
  }
  return html`<label class="projects-my-designs-field">${kinds[kind]}
    <select class="projects-my-designs-control" @change=${choose}>
      <option value="" disabled selected>Choose ${kinds[kind].toLowerCase()}</option>
      ${result.data.map(({ id, label }) => html`<option value=${id}>${label}</option>`)}
    </select></label>`;
}

function hint(target: LibraryTarget) {
  if (target.snapshot_id) return "This snapshot keeps the files and revisions selected when it was saved.";
  if (target.revision_id) return "A later save won’t change this file revision.";
  if (target.model_id) return "This model opens with its current files.";
  return "This opens the project as it is now, not a frozen version.";
}

function preview({ actions, editor, reads, item }: PickerView, target: LibraryTarget) {
  const result = reads.reference.value;
  function reset() {
    editor.picker = { kind: "projects", projectId: target.project_id };
    actions.render();
  }
  if (result?.status === "failed")
    return html`
    ${denied(result.error) ? notice("Reference unavailable", "reference-unavailable") : readFailure(() => reads.reference.retry())}
    ${button("Change", reset, { tone: "secondary", disabled: !!editor.pendingCreation })}`;
  if (result?.status !== "ready") return html`<p role="status">Checking reference…</p>`;
  const save = () => {
    if (item) actions.save({ action: "link", id: item.id, target }, (id) => ({ kind: "detail", id }), "link-design");
  };
  return html`<div class="projects-my-designs-preview">
    <h2 class="projects-my-designs-heading">${result.data.title}</h2>${selection(result.data)}
    <p class="projects-my-designs-copy">${hint(target)}</p>
    ${
      item
        ? html`<div class="projects-my-designs-actions">
      ${button("Save reference", save)}${button("Change", reset, { tone: "secondary" })}
    </div>`
        : createReference(editor, actions, target, reset)
    }
  </div>`;
}
