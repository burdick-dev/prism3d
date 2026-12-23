import type { ReadValue } from "@prism3d/shared/runtime";
import { html, nothing } from "lit";
import { alert, option, picker, status } from "./controls";
import type { Target } from "./policy";
import { type Library, writableProjects } from "./resources";

export interface StorageLocation {
  readonly id: string;
  readonly name: string;
}

type ProjectList = ReadValue<Library> | undefined;
type ProjectReader = { readonly value: ProjectList; readonly retry: () => void };

export function policyTarget(scope: string, projectId: string, list: ProjectList): Target | undefined {
  if (scope === "project") {
    return writableProjects(list).some(({ id }) => id === projectId) ? { scope, id: projectId } : undefined;
  }
  return scope ? { scope: "location", id: scope } : { scope: "workshop" };
}

interface ScopeControls {
  readonly admin: boolean;
  readonly scope: string;
  readonly projectId: string;
  readonly reader: ProjectReader;
  readonly disabled: boolean;
  readonly selectScope: (scope: string) => void;
  readonly selectProject: (id: string) => void;
}

export function scopeControls(controls: ScopeControls, locations: readonly StorageLocation[]) {
  const { admin, scope, disabled, selectScope } = controls;
  return html`
    ${
      admin
        ? picker(
            "Policy scope",
            [
              option("", "Workshop"),
              ...locations.map(({ id, name }) => option(id, name)),
              option("project", "Project"),
            ],
            scope,
            disabled,
            selectScope,
          )
        : nothing
    }
    ${scope === "project" ? projectPicker(controls) : nothing}
  `;
}

function projectPicker({ reader, projectId, disabled, selectProject }: ScopeControls) {
  const { value } = reader;
  if (!value || value.status === "loading") return status("loading_projects", "Loading projects…");
  const writable = writableProjects(value);
  return html`
    ${value.status === "failed" ? projectFailure(reader, writable.length > 0) : nothing}
    ${
      writable.length
        ? picker(
            "Project",
            [
              option("", "Choose a project"),
              ...writable.map(({ id, title }) => option(id, `${title} · ${id.slice(0, 8)}`)),
            ],
            projectId,
            disabled || value.status !== "ready",
            selectProject,
          )
        : value.status === "ready"
          ? status("no_writable_projects", "No projects you can edit.")
          : nothing
    }
  `;
}

function projectFailure(reader: ProjectReader, hasProjects: boolean) {
  return alert(
    "projects_load_failed",
    html`${hasProjects ? "Projects may be out of date." : "Could not load projects."}
      <button class="projects-settings-revision-button projects-settings-revision-secondary" type="button" @click=${() => reader.retry()}>
        Retry projects
      </button>`,
  );
}
