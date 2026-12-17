import { useId } from "react";
import { LibraryReadError, type Project, projectDownload } from "../data/library-api";
import { useProject } from "../data/use-library";
import { webUrl } from "../data/web-url";
import { BackToLibrary, LibraryError, LibraryHeading, ProjectMissing } from "./parts";

export function ProjectDetail({ id, focus }: { id: string; focus: boolean }) {
  const project = useProject(id);
  if (project.isPending) return <p role="status">Loading project…</p>;
  if (!project.data && project.error instanceof LibraryReadError && project.error.status === 404) {
    return <ProjectMissing focus={focus} />;
  }
  return (
    <>
      <LibraryHeading title={project.data?.title ?? "Project"} focus={focus} action={<BackToLibrary />} />
      {project.isError ? (
        <LibraryError busy={project.isFetching} retry={() => void project.refetch()}>
          {project.data
            ? "Could not refresh this project. The details shown may be out of date."
            : "Could not load this project."}
        </LibraryError>
      ) : null}
      {project.data ? <ProjectRecord project={project.data} /> : null}
    </>
  );
}

function ProjectRecord({ project }: { project: Project }) {
  const attributionId = useId();
  const source = webUrl(project.source_url);
  return (
    <>
      <section className="card project-panel library-record">
        <h3 className="library-subtitle">Revision 1</h3>
        <p>{project.file_name}</p>
        <a className="project-open" href={projectDownload(project)} download>
          Download 3MF
        </a>
      </section>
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
    </>
  );
}
