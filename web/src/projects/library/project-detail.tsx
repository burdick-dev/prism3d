import { useId, useState } from "react";
import { type Fragment, FragmentFeedback, projectFragment, useProjectFragment } from "../browser/fragment";
import type { ProjectHistory } from "../data/file-api";
import { LibraryReadError, type Project } from "../data/library-api";
import { fileCount, projectDescription, projectKind, projectSource } from "../data/project-presentation";
import { useProject, useProjectFiles } from "../data/use-library";
import { type Directory, useWorkingDirectory } from "../data/working-directory";
import { ADD_DESIGN, type ReturnPoint, useReturnFocus, WORKSPACE } from "../location";
import { ProjectLink } from "../project-link";
import { RevisionPolicies } from "../revision-policies";
import { SnapshotSection } from "../snapshots/section";
import { FileDialogs } from "./file-dialogs";
import { FileHistory, ImportedFile } from "./file-history";
import { ModelFiles } from "./model-files";
import { ModelName } from "./model-name";
import { MoveProject } from "./move-project";
import { BackToLibrary, LibraryHeading, LibraryReadFeedback, ProjectMissing } from "./parts";
import { ProjectCover } from "./project-cover";
import { InitialCredit } from "./revision-credit";
import { FileAction } from "./save-file";
import { WorkingDirectory } from "./working-directory";
import "./project-detail.css";

function handoffPoint(point?: ReturnPoint) {
  return point?.trigger === ADD_DESIGN ? point : undefined;
}

export function ProjectDetail({ id, focus, point }: { id: string; focus: boolean; point?: ReturnPoint }) {
  const project = useProject(id);
  useReturnFocus(handoffPoint(point), project.isSuccess);
  if (isMissingProject(project)) return <ProjectMissing focus={focus} />;
  return (
    <>
      <ProjectJumps project={project.data} />
      {project.isLoadingError ? <LibraryHeading title="Project" focus={focus} /> : null}
      <LibraryReadFeedback
        query={project}
        loading="Loading project…"
        failure="Could not load this project."
        stale="Could not refresh this project. The details shown may be out of date."
      />
      {project.data ? (
        <FileDialogs key={project.data.id}>
          <ProjectRecord key={project.data.location_revision} project={project.data} focus={focus} />
        </FileDialogs>
      ) : null}
    </>
  );
}

function ProjectJumps({ project }: { project?: Project }) {
  return (
    <nav className="project-jumps" aria-label="Project sections">
      <BackToLibrary />
      {project && (
        <a href="#files" className="library-text-link">
          Browse files
        </a>
      )}
      {project && projectDescription(project) && (
        <a href="#about" className="library-text-link">
          About
        </a>
      )}
    </nav>
  );
}

function isMissingProject({ isLoadingError, error }: ReturnType<typeof useProject>) {
  return isLoadingError && error instanceof LibraryReadError && error.status === 404;
}

function usePublication(project: Project) {
  const publication = useWorkingDirectory(project);
  const { status } = publication;
  const directory = status.isSuccess && status.isFetchedAfterMount ? status.data : null;
  return { publication, directory };
}

function ProjectRecord({ project, focus }: { project: Project; focus: boolean }) {
  const [focusHeading] = useState(() => focus && !projectFragment());
  const description = projectDescription(project);
  const aboutId = useId();
  const { publication, directory } = usePublication(project);
  const history = useProjectFiles(project);
  return (
    <>
      <div className="library-hero">
        <ProjectCover project={project} />
        <div className="library-attribution">
          <ProjectAttribution project={project} focus={focusHeading} />
          <ProjectStorage project={project} history={history.data} />
          <WorkingDirectory project={project} {...publication} />
        </div>
      </div>
      <ProjectFiles project={project} directory={directory} history={history} />
      {description ? (
        <section id="about" tabIndex={-1} className="library-about" aria-labelledby={aboutId}>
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
    <>
      <div className="library-tags">
        <span>{source.name}</span>
        <span>{projectKind(project)}</span>
      </div>
      <LibraryHeading
        title={project.title}
        focus={focus}
        detail={project.creator ? `by ${project.creator}` : undefined}
        action={
          <ProjectLink
            className="project-open"
            returnKey={ADD_DESIGN}
            href={`${WORKSPACE}?add=${encodeURIComponent(project.id)}`}
          >
            Add to My Designs
          </ProjectLink>
        }
      />
      {source.href ? (
        <a className="library-text-link" href={source.href} target="_blank" rel="noreferrer">
          View on {source.name} <span aria-hidden="true">↗</span>
        </a>
      ) : null}
      <InitialCredit project={project} />
    </>
  );
}

function ProjectStorage({ project, history }: { project: Project; history?: ProjectHistory }) {
  return (
    <div className="project-chips">
      <span className="project-label">Storage location</span>
      <strong>{project.location_name}</strong>
      {project.can_move && <MoveProject key={project.location_id} project={project} history={history} />}
    </div>
  );
}

type Workspace = { project: Project; directory: Directory | null };

function FilesHeading({ project, history, id }: { project: Project; history?: ProjectHistory; id: string }) {
  return (
    <header className="project-result-heading">
      <h3 id={id} className="library-section-title">
        Files
      </h3>
      <div className="project-chips">
        <p>{fileCount(history?.files.length ?? project.file_count)}</p>
        {history && <FileActions project={project} history={history} />}
      </div>
    </header>
  );
}

function FileTarget({
  project,
  history,
  fragment,
}: {
  project: Project;
  history?: ProjectHistory;
  fragment: Fragment;
}) {
  if (!history && project.file_count !== undefined) return null;
  return (
    <>
      <FragmentFeedback fragment={fragment} history={history} />
      <SnapshotSection
        project={project}
        history={history}
        requested={fragment?.kind === "snapshot" ? fragment.id : undefined}
      />
    </>
  );
}

function ProjectFiles({ project, directory, history }: Workspace & { history: ReturnType<typeof useProjectFiles> }) {
  const filesId = useId();
  const fragment = useProjectFragment();
  return (
    <section id="files" tabIndex={-1} className="library-files" aria-labelledby={filesId}>
      <FilesHeading project={project} history={history.data} id={filesId} />
      <FileTarget project={project} history={history.data} fragment={fragment} />
      {project.can_move && <RevisionPolicies projectId={project.id} />}
      {project.file_count !== undefined && (
        <LibraryReadFeedback
          query={history}
          loading="Loading project files…"
          failure="Could not load project files."
          stale="Could not refresh project files. The revision history may be out of date."
        />
      )}
      <FileList project={project} history={history.data} directory={directory} fragment={fragment} />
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

function matchingDirectory(history: ProjectHistory, directory: Directory | null) {
  if (!Number.isSafeInteger(history.generation)) return null;
  return history.generation === directory?.generation ? directory : null;
}

type ListProps = Workspace & { history?: ProjectHistory; fragment: Fragment };

function FileList({ project, history, directory, fragment }: ListProps) {
  const files = history?.files ?? [];
  const hasImport = files.some((file) => file.revisions[0]?.id === project.revision_id);
  return (
    <>
      {!hasImport && <ImportedFile project={project} />}
      {history?.models ? (
        <ModelFiles
          project={project}
          fragment={fragment}
          models={history.models}
          files={files}
          directory={matchingDirectory(history, directory)}
        />
      ) : (
        files.map((file) => <FileHistory key={file.id} project={project} file={file} />)
      )}
    </>
  );
}
