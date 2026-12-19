import { PageHeader } from "../ui";
import type { Project } from "./data/library-api";
import { useLibrary } from "./data/use-library";
import { LibraryReadFeedback } from "./library/parts";
import { ProjectCover } from "./library/project-cover";
import { LIBRARY, projectAddress, type ReturnPoint, useReturnFocus, WORKSPACE } from "./location";
import { ProjectLink } from "./project-link";
import "./workspace.css";

export function Workspace({ point }: { point?: ReturnPoint }) {
  const library = useLibrary();
  useReturnFocus(point, point?.trigger === LIBRARY || library.isFetchedAfterMount);
  return (
    <>
      <PageHeader title="Workspace" />
      <nav aria-label="Workspace" className="project-chips">
        <ProjectLink className="project-chip" href={WORKSPACE} aria-current="page">
          My Designs
        </ProjectLink>
      </nav>
      <div className="workspace-panels">
        <section className="card project-panel">
          <p className="project-label">Only you</p>
          <h2>What would you like to make?</h2>
          <p>Browse your saved projects or find a new model in Discover.</p>
          <ProjectLink className="project-open" href={LIBRARY}>
            Browse Library
          </ProjectLink>
        </section>
        <LibrarySummary library={library} />
      </div>
    </>
  );
}

function LibrarySummary({ library }: { library: ReturnType<typeof useLibrary> }) {
  return (
    <section className="card project-panel" aria-label="In your Library">
      <p className="project-label">In your Library</p>
      <LibraryReadFeedback query={library} loading="Loading Library…" failure="Could not load the Library." />
      {library.isSuccess && library.isFetchedAfterMount && <RecentProject projects={library.data.projects} />}
    </section>
  );
}

function RecentProject({ projects }: { projects: Project[] }) {
  const latest = projects[0];
  return (
    <>
      <h2>{projects.length === 1 ? "1 project" : `${projects.length} projects`}</h2>
      {latest && (
        <>
          <ProjectCover project={latest} thumbnail />
          <ProjectLink className="workspace-recent" href={projectAddress(latest.id)}>
            {latest.title}
            <span aria-hidden="true">›</span>
          </ProjectLink>
        </>
      )}
    </>
  );
}
