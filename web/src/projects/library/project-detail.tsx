import { useId } from "react";
import type { ProjectHistory } from "../data/file-api";
import { LibraryReadError, type Project } from "../data/library-api";
import { fileCount, projectDescription, projectSource } from "../data/project-presentation";
import { useProject, useProjectFiles } from "../data/use-library";
import { RevisionPolicies } from "../revision-policies";
import { FileDialogs } from "./file-dialogs";
import { FileHistory, ImportedFile } from "./file-history";
import { ModelFiles } from "./model-files";
import { ModelName } from "./model-name";
import { MoveProject } from "./move-project";
import { BackToLibrary, LibraryHeading, LibraryReadFeedback, ProjectMissing } from "./parts";
import { ProjectCover } from "./project-cover";
import { FileAction } from "./save-file";
import { WorkingDirectory } from "./working-directory";

export function ProjectDetail({ id, focus }: { id: string; focus: boolean }) {
  const project = useProject(id);
  if (isMissingProject(project)) return <ProjectMissing focus={focus} />;
  return (
    <>
      <div>
        <BackToLibrary />
      </div>
      {project.isLoadingError ? <LibraryHeading title="Project" focus={focus} /> : null}
      <LibraryReadFeedback
        query={project}
        loading="Loading project…"
        failure="Could not load this project."
        stale="Could not refresh this project. The details shown may be out of date."
      />
      {project.data ? <ProjectRecord project={project.data} focus={focus} /> : null}
    </>
  );
}

function isMissingProject({ isLoadingError, error }: ReturnType<typeof useProject>) {
  return isLoadingError && error instanceof LibraryReadError && error.status === 404;
}

function ProjectRecord({ project, focus }: { project: Project; focus: boolean }) {
  const description = projectDescription(project);
  const aboutId = useId();
  return (
    <>
      <div className="library-hero">
        <ProjectCover project={project} />
        <ProjectAttribution project={project} focus={focus} />
      </div>
      <FileDialogs key={project.id}>
        <ProjectFiles project={project} />
      </FileDialogs>
      {description ? (
        <section className="library-about" aria-labelledby={aboutId}>
          <h3 id={aboutId} className="library-section-title">
            About this project
          </h3>
          <p>{description}</p>
        </section>
      ) : null}
    </>
  );
}

function ProjectAttribution({ project, focus }: { project: Project; focus: boolean }) {
  const source = projectSource(project.source_url);
  return (
    <div className="library-attribution">
      <div className="library-tags">
        <span>{source.name}</span>
        <span>3MF</span>
      </div>
      <LibraryHeading
        title={project.title}
        focus={focus}
        detail={project.creator ? `by ${project.creator}` : undefined}
      />
      {source.href ? (
        <a className="library-text-link" href={source.href} target="_blank" rel="noreferrer">
          View on {source.name} <span aria-hidden="true">↗</span>
        </a>
      ) : null}
      {project.license ? (
        <dl className="library-license">
          <dt className="project-label">License</dt>
          <dd>{project.license}</dd>
        </dl>
      ) : null}
      <ProjectStorage project={project} />
      <WorkingDirectory key={project.location_revision} project={project} />
    </div>
  );
}

function ProjectStorage({ project }: { project: Project }) {
  return (
    <div className="project-chips">
      <span className="project-label">Storage location</span>
      <strong>{project.location_name}</strong>
      {project.can_move ? <MoveProject key={project.location_id} project={project} /> : null}
    </div>
  );
}

function ProjectFiles({ project }: { project: Project }) {
  const filesId = useId();
  const history = useProjectFiles(project);
  return (
    <section className="library-files" aria-labelledby={filesId}>
      <header className="project-result-heading">
        <h3 id={filesId} className="library-section-title">
          Files
        </h3>
        <div className="project-chips">
          <p>{fileCount(history.data?.files.length ?? project.file_count)}</p>
          {history.data && <FileActions project={project} history={history.data} />}
        </div>
      </header>
      {project.can_move && <RevisionPolicies key={project.location_revision} projectId={project.id} />}
      {project.file_count !== undefined && (
        <LibraryReadFeedback
          query={history}
          loading="Loading project files…"
          failure="Could not load project files."
          stale="Could not refresh project files. The revision history may be out of date."
        />
      )}
      <FileList project={project} history={history.data} />
    </section>
  );
}

function FileActions({ project, history }: { project: Project; history: ProjectHistory }) {
  if (!project.can_move) return null;
  return (
    <>
      {history.models && <ModelName projectId={project.id} />}
      <FileAction project={project} />
    </>
  );
}

function FileList({ project, history }: { project: Project; history?: ProjectHistory }) {
  const files = history?.files ?? [];
  const hasImport = files.some((file) => file.revisions[0]?.id === project.revision_id);
  return (
    <>
      {!hasImport && <ImportedFile project={project} />}
      {history?.models ? (
        <ModelFiles project={project} models={history.models} files={files} />
      ) : (
        files.map((file) => <FileHistory key={file.id} project={project} file={file} />)
      )}
    </>
  );
}
