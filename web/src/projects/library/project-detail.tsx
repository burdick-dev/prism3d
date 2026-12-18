import { useId } from "react";
import { LibraryReadError, type Project, projectDownload } from "../data/library-api";
import { projectDescription, projectPlates, projectSize, projectSource } from "../data/project-presentation";
import { useProject } from "../data/use-library";
import { MoveProject } from "./move-project";
import { BackToLibrary, LibraryHeading, LibraryReadFeedback, ProjectMissing } from "./parts";
import { ProjectCover } from "./project-cover";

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
      <ProjectFiles project={project} />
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
  const profile = project.details?.profile_title?.trim();
  const facts = [
    profile && project.file_name,
    "Revision 1",
    projectSize(project.details?.file_size),
    projectPlates(project.details?.plate_count),
  ];
  return (
    <section className="library-files" aria-labelledby={filesId}>
      <header className="project-result-heading">
        <h3 id={filesId} className="library-section-title">
          Files
        </h3>
        <p>1 file</p>
      </header>
      <div className="card library-file-row">
        <div>
          <h4 className="library-subtitle">{profile || project.file_name}</h4>
          <p className="library-file-meta">{facts.filter(Boolean).join(" · ")}</p>
        </div>
        <a className="project-open" href={projectDownload(project)} download>
          Download 3MF
        </a>
      </div>
    </section>
  );
}
