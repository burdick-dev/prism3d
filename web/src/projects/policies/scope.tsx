import { useState } from "react";
import { useAccess } from "../../access";
import { Banner, Button, Select } from "../../ui";
import type { Project, StorageLocation } from "../data/library-api";
import type { PolicyTarget } from "../data/revision-policies";
import { useLibrary } from "../data/use-library";

const projectScope = "project";

export function usePolicyScope() {
  const admin = useAccess().role === "admin";
  const [scope, setScope] = useState(admin ? "" : projectScope);
  const [id, setProject] = useState("");
  const projects = useLibrary({ enabled: scope === projectScope });
  const writable = projects.isSuccess ? projects.data.projects.filter(({ can_move }) => can_move) : [];
  const project = writable.find((project) => project.id === id);

  function selectScope(next: string) {
    setScope(next);
    setProject("");
  }

  return { scope, selectScope, setProject, projects, writable, project, target: policyTarget(scope, project) };
}

function policyTarget(scope: string, project?: Project): PolicyTarget | null {
  if (scope === projectScope) return project ? { scope, id: project.id } : null;
  return scope ? { scope: "location", id: scope } : { scope: "workshop" };
}

type Selection = ReturnType<typeof usePolicyScope>;
type Controls = { selection: Selection; disabled: boolean; clearDraft: () => void };

export function PolicyScope({
  selection,
  locations,
  disabled,
  clearDraft,
}: Controls & { locations: StorageLocation[] }) {
  if (useAccess().role !== "admin") {
    return <ProjectSelection selection={selection} disabled={disabled} clearDraft={clearDraft} />;
  }
  return (
    <>
      <Select
        label="Policy scope"
        value={selection.scope}
        disabled={disabled}
        onChange={(event) => {
          clearDraft();
          selection.selectScope(event.currentTarget.value);
        }}
      >
        <option value="">Workshop</option>
        {locations.map(({ id, name }) => (
          <option key={id} value={id}>
            {name}
          </option>
        ))}
        <option value={projectScope}>Project</option>
      </Select>
      {selection.scope === projectScope && (
        <ProjectSelection selection={selection} disabled={disabled} clearDraft={clearDraft} />
      )}
    </>
  );
}

function ProjectSelection({ selection, disabled, clearDraft }: Controls) {
  const { projects, writable, project, setProject } = selection;
  if (projects.isPending) return <p role="status">Loading projects…</p>;
  if (projects.isError) {
    return (
      <Banner>
        Could not load projects.{" "}
        <Button
          type="button"
          variant="secondary"
          disabled={projects.isFetching}
          onClick={() => void projects.refetch()}
        >
          Retry projects
        </Button>
      </Banner>
    );
  }
  if (!writable.length) return <p>No projects you can edit.</p>;
  return (
    <Select
      label="Project"
      value={project?.id ?? ""}
      disabled={disabled}
      onChange={(event) => {
        clearDraft();
        setProject(event.currentTarget.value);
      }}
    >
      <option value="">Choose a project</option>
      {writable.map(({ id, title }) => (
        <option key={id} value={id}>
          {title} · {id.slice(0, 8)}
        </option>
      ))}
    </Select>
  );
}
