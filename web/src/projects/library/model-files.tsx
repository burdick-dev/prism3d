import { useEffect, useId } from "react";
import { Banner, Select } from "../../ui";
import type { ProjectFile, ProjectModel } from "../data/file-api";
import type { Project } from "../data/library-api";
import { useAssignModel } from "../data/models";
import { FileHistory } from "./file-history";
import { LineageProvider } from "./lineage";
import { ModelName } from "./model-name";
import "./model-files.css";

type Props = { project: Project; models: ProjectModel[]; files: ProjectFile[] };
type Group = { model?: ProjectModel; files: ProjectFile[] };
type Assignment = ReturnType<typeof useAssignModel>;

function groupFiles({ project, files, models }: Props) {
  const groups = new Map<string | null, Group>(models.map((model) => [model.id, { model, files: [] }]));
  const unassigned: Group = { files: [] };
  let imported: Group | undefined;
  for (const file of files) {
    const group = groups.get(file.model_id) ?? unassigned;
    group.files.push(file);
    if (file.revisions[0]?.id === project.revision_id) imported = group;
  }
  return orderGroups(Array.from(groups.values()), unassigned, imported);
}

function orderGroups(ordered: Group[], unassigned: Group, imported?: Group) {
  if (unassigned.files.length) ordered.push(unassigned);
  // Keep the import first, even when it moves to another model or out of all models.
  return imported ? [imported, ...ordered.filter((group) => group !== imported)] : ordered;
}

export function ModelFiles({ project, files, models }: Props) {
  const assignment = useAssignModel(project.id);
  const moved = assignment.isSuccess ? assignment.variables.fileId : null;
  useEffect(() => {
    // The file's old selector is unmounted when the refreshed history places it in another group.
    if (moved) document.getElementById(`model-${moved}`)?.focus();
  }, [moved]);

  return (
    <LineageProvider files={files} models={models}>
      {groupFiles({ project, models, files }).map(({ model, files }) => (
        <FileGroup
          key={model?.id ?? "project"}
          project={project}
          models={models}
          model={model}
          files={files}
          assignment={assignment}
        />
      ))}
    </LineageProvider>
  );
}

type GroupProps = Props & { model?: ProjectModel; assignment: Assignment };

function FileGroup({ project, models, model, files, assignment }: GroupProps) {
  const title = useId();
  return (
    <section className="model-files" aria-labelledby={title}>
      <GroupTitle id={title} model={model} project={project} />
      {!files.length && <p className="library-file-meta">No files yet.</p>}
      {files.map((file) => (
        <FileHistory key={file.id} project={project} file={file}>
          {project.can_move && <FileModel file={file} models={models} assignment={assignment} />}
        </FileHistory>
      ))}
    </section>
  );
}

function GroupTitle({ id, model, project }: { id: string; model?: ProjectModel; project: Project }) {
  if (!model)
    return (
      <h4 className="library-subtitle" id={id}>
        Project files
      </h4>
    );
  return (
    <header className="project-chips">
      <span className="project-label">Model</span>
      <h4 className="library-subtitle" id={id}>
        {model.name}
      </h4>
      {project.can_move && <ModelName projectId={project.id} model={model} />}
    </header>
  );
}

type FileModelProps = { file: ProjectFile; models: ProjectModel[]; assignment: Assignment };

function FileModel({ file, models, assignment }: FileModelProps) {
  if (!models.length) return null;
  return (
    <div className="file-model">
      <Select
        id={`model-${file.id}`}
        label="Model"
        aria-label={`Model for ${file.file_name}`}
        value={file.model_id ?? ""}
        disabled={assignment.isPending}
        onChange={(event) => assignment.mutate({ fileId: file.id, modelId: event.currentTarget.value || null })}
      >
        <option value="">Project files</option>
        {models.map((model) => (
          <option key={model.id} value={model.id}>
            {model.name}
          </option>
        ))}
      </Select>
      {assignment.variables?.fileId === file.id && <AssignmentFeedback assignment={assignment} />}
    </div>
  );
}

function AssignmentFeedback({ assignment }: { assignment: Assignment }) {
  if (assignment.isPending) return <span role="status">Moving file…</span>;
  return assignment.error ? <Banner>{assignment.error.message}</Banner> : null;
}
