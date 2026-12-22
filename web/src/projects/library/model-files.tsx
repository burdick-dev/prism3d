import { useEffect, useId, useRef } from "react";
import { Banner, Button, Select } from "../../ui";
import type { Catalog } from "../browser/catalog";
import { FileBrowser } from "../browser/file-browser";
import type { Fragment } from "../browser/fragment";
import { useBrowser } from "../browser/use-browser";
import type { ProjectFile, ProjectModel } from "../data/file-api";
import type { Project } from "../data/library-api";
import { useAssignModel } from "../data/models";
import { projectSize } from "../data/project-presentation";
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

function useHistoryPanel(selected?: string) {
  const panel = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (selected && !window.location.hash.startsWith("#revision-")) panel.current?.focus();
  }, [selected]);
  return panel;
}

function useAssignment(projectId: string) {
  const assignment = useAssignModel(projectId);
  const moved = assignment.isSuccess ? assignment.variables.fileId : null;
  useEffect(() => {
    // The file's old selector is unmounted when the refreshed history places it in another group.
    if (moved) document.getElementById(`file-model-${moved}`)?.focus();
  }, [moved]);
  return assignment;
}

export function ModelFiles(props: Catalog & { fragment: Fragment }) {
  const { project, files, models } = props;
  const browser = useBrowser(props, props.fragment);
  const panel = useHistoryPanel(browser.choice?.file.id);
  const assignment = useAssignment(project.id);
  const groups = groupFiles({ project, models, files: browser.visible });
  const showEmpty = browser.visible.length === files.length;
  return (
    <LineageProvider files={files} models={models}>
      <Summary files={files} models={models} />
      <div className="browser-layout">
        <FileBrowser browser={browser} />
        <div className="browser-history" ref={panel} tabIndex={-1}>
          <Selection browser={browser} />
          {groups
            .filter((group) => showEmpty || group.files.length)
            .map(({ model, files }) => (
              <FileGroup
                key={model?.id ?? "project"}
                project={project}
                models={models}
                model={model}
                files={files}
                latest={browser.latest}
                paths={browser.paths}
                assignment={assignment}
              />
            ))}
        </div>
      </div>
    </LineageProvider>
  );
}

function Selection({ browser }: { browser: ReturnType<typeof useBrowser> }) {
  const choice = browser.choice;
  if (!choice) return null;
  const count = choice.file.revisions.length;
  return (
    <div className="project-result-heading">
      <strong>{choice.name}</strong>
      <div className="project-chips">
        {count > 1 && browser.latest && (
          <Button type="button" className="project-chip" onClick={() => browser.expand(choice.file.id)}>
            Show all {count} revisions
          </Button>
        )}
        <Button type="button" className="project-chip" onClick={browser.reset}>
          Show all files
        </Button>
      </div>
    </div>
  );
}

function latestSize(files: ProjectFile[]) {
  const sizes = files.map((file) => file.revisions.at(-1)?.size);
  return sizes.every((size) => typeof size === "number") ? sizes.reduce((a, b) => a + b, 0) : null;
}

function Summary({ files, models }: Pick<Props, "files" | "models">) {
  const revisions = files.reduce((sum, file) => sum + file.revisions.length, 0);
  const total = latestSize(files);
  return (
    <div className="browser-summary">
      <span>
        {models.length} {models.length === 1 ? "model" : "models"}
      </span>
      <span>
        {revisions} {revisions === 1 ? "revision" : "revisions"}
      </span>
      {total !== null && (
        <span>
          Latest files: <strong>{projectSize(total)}</strong>
        </span>
      )}
    </div>
  );
}

type GroupProps = Props & {
  model?: ProjectModel | undefined;
  assignment: Assignment;
  paths?: Map<string, string> | undefined;
  latest?: boolean | undefined;
};

function FileGroup({ project, models, model, files, assignment, paths, latest }: GroupProps) {
  const title = useId();
  return (
    <section className="model-files" aria-labelledby={title} id={model && `model-${model.id}`} tabIndex={-1}>
      <GroupTitle id={title} model={model} project={project} />
      {!files.length && <p className="library-file-meta">No files yet.</p>}
      {files.map((file) => (
        <FileHistory key={file.id} project={project} file={file} path={paths?.get(file.id)} latest={latest}>
          {project.can_move && <FileModel file={file} models={models} assignment={assignment} />}
        </FileHistory>
      ))}
    </section>
  );
}

function GroupTitle({ id, model, project }: { id: string; model?: ProjectModel | undefined; project: Project }) {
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
        id={`file-model-${file.id}`}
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
  return assignment.error ? <Banner code="assign_failed">{assignment.error.message}</Banner> : null;
}
