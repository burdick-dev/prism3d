import { useState } from "react";
import { navigateProjects, projectAddress } from "../location";
import type { FileRevision } from "./file-api";
import { type RevisionStart, useGroupImport } from "./group-import";
import type { Library } from "./library-api";
import { useDestination } from "./use-destination";
import { useImportHistory } from "./use-import-review";

export type Snapshot = NonNullable<ReturnType<typeof useImportHistory>["current"]>;

export function retained(revision?: FileRevision) {
  return !!revision?.sha256 && !!revision.size;
}

function origin(source: Snapshot | undefined, revision: string) {
  const original = source?.history.files.flatMap((file) => file.revisions).find(({ id }) => id === revision);
  if (!source || !retained(original)) return null;
  return { ...source.binding, revision_id: revision };
}

function newModel(project: Snapshot | undefined, name: string) {
  if (!project || !name || name.length > 80) return null;
  return {
    location_id: project.project.location_id,
    destination: { type: "new_model" as const, ...project.binding, name },
  };
}

function newProject(location: string | undefined, title: string) {
  if (!location || !title) return null;
  return { location_id: location, destination: { type: "new" as const, title } };
}

// When the project is both source and destination, review one generation, not
// two independent reads that could disagree during a concurrent edit.
function useProjects() {
  const [sourceId, setSource] = useState("");
  const [revision, select] = useState("");
  const [model, setModel] = useState(false);
  const [destinationId, choose] = useState("");
  const source = useImportHistory(sourceId);
  const distinct = sourceId !== destinationId;
  const other = useImportHistory(model && distinct ? destinationId : undefined);
  const destination = distinct ? other : source;
  function changeSource(id: string) {
    setSource(id);
    select("");
  }
  return {
    sourceId,
    changeSource,
    revision,
    select,
    model,
    setModel,
    destinationId,
    choose,
    source,
    other,
    destination,
  };
}

function selection(projects: ReturnType<typeof useProjects>, name: string, location?: string): RevisionStart | null {
  const source = origin(projects.source.current, projects.revision);
  const target = projects.model ? newModel(projects.destination.current, name) : newProject(location, name);
  if (!source || !target) return null;
  return { source, ...target };
}

export function useRevisionImport(library: Library, scope?: string) {
  const [name, rename] = useState("");
  const save = useGroupImport((id) => navigateProjects(projectAddress(id), true));
  const projects = useProjects();
  const choice = useDestination({ locked: save.locked || projects.model });
  const plan = selection(projects, name.trim(), choice.destination?.id);
  const changed = !scope || scope !== library.importScope;
  function refresh() {
    void projects.source.query.refetch();
    if (projects.other.current) void projects.other.query.refetch();
    if (!projects.model) choice.refresh();
  }
  function submit() {
    if (plan && scope && !changed) save.copy(plan, scope);
  }
  return { ...projects, name, rename, save, choice, plan, changed, refresh, submit };
}
