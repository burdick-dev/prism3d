import { useId } from "react";
import { LibraryReadError, type Project, projectDownload } from "../data/library-api";
import { useProject } from "../data/use-library";
import { webUrl } from "../data/web-url";
import { BackToLibrary, LibraryHeading, LibraryReadFeedback, ProjectMissing } from "./parts";

export function ProjectDetail({ id, focus }: { id: string; focus: boolean }) {
  const project = useProject(id);
  if (isMissingProject(project)) return <ProjectMissing focus={focus} />;
  return (
    <>
      {!project.isPending && (
        <LibraryHeading title={project.data?.title ?? "Project"} focus={focus} action={<BackToLibrary />} />
      )}
      <LibraryReadFeedback
        query={project}
        loading="Loading project…"
        failure="Could not load this project."
        stale="Could not refresh this project. The details shown may be out of date."
      />
      <ProjectRecord project={project.data} />
    </>
  );
}

function isMissingProject({ data, error }: ReturnType<typeof useProject>) {
  return !data && error instanceof LibraryReadError && error.status === 404;
}

function ProjectRecord({ project }: { project?: Project }) {
  if (!project) return null;
  return (
    <>
      <section className="card project-panel library-record">
        <h3 className="library-subtitle">Revision 1</h3>
        <p>{project.file_name}</p>
        <a className="project-open" href={projectDownload(project)} download>
          Download 3MF
        </a>
      </section>
      <ProjectAttribution project={project} />
    </>
  );
}

function ProjectAttribution({ project }: { project: Project }) {
  const attributionId = useId();
  const source = webUrl(project.source_url);
  return (
    <section className="card project-panel library-record" aria-labelledby={attributionId}>
      <h3 id={attributionId} className="library-subtitle">
        Attribution
      </h3>
      <dl className="library-attribution">
        {project.creator ? (
          <>
            <dt>Creator</dt>
            <dd>{project.creator}</dd>
          </>
        ) : null}
        {project.license ? (
          <>
            <dt>License</dt>
            <dd>{project.license}</dd>
          </>
        ) : null}
        <dt>Source</dt>
        <dd>
          {source ? (
            <a href={source.href} target="_blank" rel="noreferrer">
              Original listing
            </a>
          ) : (
            project.source_url
          )}
        </dd>
      </dl>
    </section>
  );
}
