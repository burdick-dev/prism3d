import { lazy, Suspense, useId, useState } from "react";
import type { ProjectHistory } from "../data/file-api";
import { LibraryReadError, type Project } from "../data/library-api";
import { fileCount, projectDescription, projectSource } from "../data/project-presentation";
import { useProject, useProjectFiles } from "../data/use-library";
import { type Directory, useWorkingDirectory } from "../data/working-directory";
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
import "./project-detail.css";

const Snapshots = lazy(() => import("../snapshots/panel"));

export function ProjectDetail({ id, focus }: { id: string; focus: boolean }) {
  const project = useProject(id);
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

function ProjectRecord({ project, focus }: { project: Project; focus: boolean }) {
  const description = projectDescription(project);
  const aboutId = useId();
  const publication = useWorkingDirectory(project);
  const { status } = publication;
  const directory = status.isSuccess && status.isFetchedAfterMount ? status.data : null;
  return (
    <>
      <div className="library-hero">
        <ProjectCover project={project} />
        <div className="library-attribution">
          <ProjectAttribution project={project} focus={focus} />
          <ProjectStorage project={project} />
          <WorkingDirectory project={project} {...publication} />
        </div>
      </div>
      <ProjectFiles project={project} directory={directory} />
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
    </>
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

type Workspace = { project: Project; directory: Directory | null };

function ProjectFiles({ project, directory }: Workspace) {
  const filesId = useId();
  const history = useProjectFiles(project);
  return (
    <section id="files" tabIndex={-1} className="library-files" aria-labelledby={filesId}>
      <header className="project-result-heading">
        <h3 id={filesId} className="library-section-title">
          Files
        </h3>
        <div className="project-chips">
          <p>{fileCount(history.data?.files.length ?? project.file_count)}</p>
          {history.data && <FileActions project={project} history={history.data} />}
        </div>
      </header>
      <SnapshotSection project={project} history={history.data} />
      {project.can_move && <RevisionPolicies projectId={project.id} />}
      {project.file_count !== undefined && (
        <LibraryReadFeedback
          query={history}
          loading="Loading project files…"
          failure="Could not load project files."
          stale="Could not refresh project files. The revision history may be out of date."
        />
      )}
      <FileList project={project} history={history.data} directory={directory} />
    </section>
  );
}

function SnapshotSection({ project, history }: { project: Project; history?: ProjectHistory }) {
  const [open, setOpen] = useState(false);
  const id = useId();
  if (!history || !Number.isSafeInteger(history.generation)) return null;
  return (
    <div>
      <button
        type="button"
        className="project-chip"
        aria-expanded={open}
        aria-controls={id}
        onClick={() => setOpen(!open)}
      >
        Snapshots
      </button>
      <section id={id} aria-label="Snapshots" hidden={!open}>
        {open && (
          <Suspense fallback={<p role="status">Loading snapshots…</p>}>
            <Snapshots project={project} history={history} />
          </Suspense>
        )}
      </section>
    </div>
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

function FileList({ project, history, directory }: Workspace & { history?: ProjectHistory }) {
  const files = history?.files ?? [];
  const hasImport = files.some((file) => file.revisions[0]?.id === project.revision_id);
  return (
    <>
      {!hasImport && <ImportedFile project={project} />}
      {history?.models ? (
        <ModelFiles
          project={project}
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
